-- The professional panel: how a client is named on a link, requests for
-- more categories, ended links put away, the richer summary (goal, four
-- weeks of adherence, the week's body map, kinds trained), deliveries that
-- follow a routine or arrive later, reports, site addresses, the team of
-- colleagues around a client and the organization's dashboard.

ALTER TABLE client_link ADD COLUMN client_name text
  CHECK (client_name IS NULL OR length(client_name) BETWEEN 1 AND 80);
ALTER TABLE client_link ADD COLUMN pro_archived_at timestamptz;

-- The client names themselves on a link (at acceptance or later).
CREATE FUNCTION client_link_set_name(p_link uuid, p_name text) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
BEGIN
  UPDATE public.client_link SET client_name = p_name
  WHERE id = p_link AND client_id = v_caller AND ended_at IS NULL;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no such link' USING ERRCODE = 'MYNF0';
  END IF;
END $$;

-- The professional puts an ended link away.
CREATE FUNCTION client_link_archive(p_client uuid) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
BEGIN
  UPDATE public.client_link SET pro_archived_at = coalesce(pro_archived_at, now())
  WHERE client_id = p_client AND professional_id = v_caller AND ended_at IS NOT NULL;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no ended link' USING ERRCODE = 'MYNF0';
  END IF;
END $$;

-- A professional asks a client for one more category. Answered once: a
-- declined category is not asked again on the same link.
CREATE TABLE access_request (
  id           uuid        PRIMARY KEY,
  link_id      uuid        NOT NULL REFERENCES client_link (id),
  category     smallint    NOT NULL CHECK (category BETWEEN 1 AND 5),
  cycle_access smallint    CHECK (cycle_access BETWEEN 1 AND 2),
  created_at   timestamptz NOT NULL DEFAULT now(),
  answered_at  timestamptz,
  accepted     boolean,
  UNIQUE (link_id, category),
  CHECK ((category = 5) = (cycle_access IS NOT NULL)),
  CHECK ((answered_at IS NULL) = (accepted IS NULL))
);

ALTER TABLE access_request ENABLE ROW LEVEL SECURITY;
ALTER TABLE access_request FORCE ROW LEVEL SECURITY;
CREATE POLICY party_read ON access_request FOR SELECT TO myos_runtime
  USING (EXISTS (SELECT 1 FROM client_link l WHERE l.id = link_id));
CREATE POLICY definer ON access_request TO CURRENT_USER USING (true) WITH CHECK (true);
GRANT SELECT ON access_request TO myos_runtime;

CREATE FUNCTION access_request_create(p_client uuid, p_category smallint, p_cycle smallint)
  RETURNS uuid
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_link uuid;
  v_id uuid := gen_random_uuid();
BEGIN
  SELECT l.id INTO v_link FROM public.client_link l
  WHERE l.client_id = p_client AND l.professional_id = v_caller AND l.ended_at IS NULL;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no live link' USING ERRCODE = 'MYNF0';
  END IF;
  PERFORM 1 FROM public.consent_grant g
  WHERE g.link_id = v_link AND g.category = p_category AND public.grant_live(g);
  IF FOUND THEN
    RAISE EXCEPTION 'already shared' USING ERRCODE = 'MYCF0';
  END IF;
  PERFORM 1 FROM public.access_request r
  WHERE r.link_id = v_link AND r.category = p_category;
  IF FOUND THEN
    -- Asked before: once is enough, whatever the answer.
    RAISE EXCEPTION 'asked before' USING ERRCODE = 'MYCF0';
  END IF;
  INSERT INTO public.access_request (id, link_id, category, cycle_access)
  -- A cycle request without a level asks for the day's state only.
  VALUES (v_id, v_link, p_category,
          CASE WHEN p_category = 5 THEN coalesce(p_cycle, 1) END);
  RETURN v_id;
END $$;

-- The client answers a request (sharing is a grant of its own). For the
-- cycle, the level shared may not be wider than the one asked for (a
-- request without a level asks for the day's state only).
CREATE FUNCTION access_request_answer(p_request uuid, p_accepted boolean, p_cycle smallint)
  RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_request public.access_request;
BEGIN
  SELECT r.* INTO v_request FROM public.access_request r
  JOIN public.client_link l ON l.id = r.link_id
  WHERE r.id = p_request AND l.client_id = v_caller AND r.answered_at IS NULL
  FOR UPDATE OF r;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no open request' USING ERRCODE = 'MYNF0';
  END IF;
  IF p_accepted AND v_request.category = 5
     AND coalesce(p_cycle, 1) > coalesce(v_request.cycle_access, 1) THEN
    RAISE EXCEPTION 'wider than asked' USING ERRCODE = 'MYIR0';
  END IF;
  IF v_request.category <> 5 AND p_cycle IS NOT NULL THEN
    RAISE EXCEPTION 'a level only for the cycle' USING ERRCODE = 'MYIR0';
  END IF;
  UPDATE public.access_request SET answered_at = now(), accepted = p_accepted
  WHERE id = p_request;
END $$;

-- The summary grows: goal, four weeks of adherence, the week's map, kinds.
ALTER TABLE client_summary ADD COLUMN goal smallint;
ALTER TABLE client_summary ADD COLUMN adherence_weeks integer[] NOT NULL DEFAULT '{}'
  CHECK (cardinality(adherence_weeks) <= 4);
ALTER TABLE client_summary ADD COLUMN map_muscles smallint[] NOT NULL DEFAULT '{}';
ALTER TABLE client_summary ADD COLUMN map_levels smallint[] NOT NULL DEFAULT '{}'
  CHECK (cardinality(map_levels) <= 32);
ALTER TABLE client_summary ADD COLUMN kinds smallint[] NOT NULL DEFAULT '{}'
  CHECK (cardinality(kinds) <= 8);
ALTER TABLE client_summary ADD CONSTRAINT client_summary_map
  CHECK (cardinality(map_muscles) = cardinality(map_levels));

-- Training-granted parts now include the goal, the weeks, the map and the
-- kinds (a week without a followed routine is NULL in `adherence_weeks`).
DROP FUNCTION pro_client_summaries(uuid);
CREATE FUNCTION pro_client_summaries(p_client uuid)
  RETURNS TABLE (client_id uuid, last_session_day integer, week_adherence_bp integer,
                 alert_kinds smallint[], alert_values bigint[], updated_at timestamptz,
                 goal smallint, adherence_weeks integer[], map_muscles smallint[],
                 map_levels smallint[], kinds smallint[])
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_column
DECLARE
  v_caller uuid := public.consent_caller();
  v_row record;
  v_categories smallint[];
BEGIN
  FOR v_row IN
    SELECT s.* FROM public.client_summary s
    WHERE (p_client IS NULL OR s.client_id = p_client)
      AND EXISTS (SELECT 1 FROM public.consent_grant g
                  WHERE g.client_id = s.client_id AND g.professional_id = v_caller
                    AND public.grant_live(g))
  LOOP
    v_categories := public.professional_categories(v_row.client_id);
    client_id := v_row.client_id;
    updated_at := v_row.updated_at;
    IF 1 = ANY (v_categories) THEN
      last_session_day := v_row.last_session_day;
      week_adherence_bp := v_row.week_adherence_bp;
      goal := v_row.goal;
      adherence_weeks := v_row.adherence_weeks;
      map_muscles := v_row.map_muscles;
      map_levels := v_row.map_levels;
      kinds := v_row.kinds;
    ELSE
      last_session_day := NULL;
      week_adherence_bp := NULL;
      goal := NULL;
      adherence_weeks := '{}';
      map_muscles := '{}';
      map_levels := '{}';
      kinds := '{}';
    END IF;
    SELECT coalesce(array_agg(k ORDER BY n), '{}'), coalesce(array_agg(v ORDER BY n), '{}')
    INTO alert_kinds, alert_values
    FROM unnest(v_row.alert_kinds, v_row.alert_values) WITH ORDINALITY AS a (k, v, n)
    WHERE public.alert_category(k) = ANY (v_categories);
    INSERT INTO public.access_audit (actor_id, client_id, categories, action, rows)
    VALUES (v_caller, v_row.client_id, v_categories, 2, 1);
    RETURN NEXT;
  END LOOP;
END $$;

-- Colleagues (members of an organization the caller belongs to) with a
-- live link to the same client: names and kinds only.
CREATE FUNCTION client_team(p_client uuid)
  RETURNS TABLE (user_id uuid, display_name text, kind smallint)
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    SELECT DISTINCT p.user_id, p.display_name, p.kind
    FROM public.client_link l
    JOIN public.professional p ON p.user_id = l.professional_id
    JOIN public.org_member colleague
      ON colleague.user_id = l.professional_id AND colleague.removed_at IS NULL
    JOIN public.org_member me
      ON me.org_id = colleague.org_id AND me.removed_at IS NULL
     AND me.user_id = nullif(current_setting('app.user_id', true), '')::uuid
    WHERE l.client_id = p_client AND l.ended_at IS NULL
      AND l.professional_id <> me.user_id
      AND EXISTS (SELECT 1 FROM public.client_link mine
                  WHERE mine.client_id = p_client AND mine.professional_id = me.user_id
                    AND mine.ended_at IS NULL)
    ORDER BY p.display_name
  $$;

-- Deliveries: reports (kind 5), routines that follow their source, and a
-- time from which the client sees them.
ALTER TABLE delivery DROP CONSTRAINT delivery_kind_check;
ALTER TABLE delivery ADD CONSTRAINT delivery_kind_check CHECK (kind BETWEEN 1 AND 5);
ALTER TABLE delivery DROP CONSTRAINT delivery_check;
ALTER TABLE delivery ADD CONSTRAINT delivery_about
  CHECK ((about_entity IS NULL) = (about_id IS NULL) OR (kind = 1 AND about_entity IS NULL));
ALTER TABLE delivery ADD COLUMN follow boolean NOT NULL DEFAULT false;
ALTER TABLE delivery ADD COLUMN deliver_at timestamptz;
ALTER TABLE delivery ADD CONSTRAINT delivery_follow
  CHECK (NOT follow OR (kind = 1 AND about_id IS NOT NULL));

CREATE OR REPLACE FUNCTION delivery_category(kind smallint) RETURNS smallint
  LANGUAGE sql IMMUTABLE SET search_path = pg_catalog AS $$
    SELECT CASE kind WHEN 2 THEN 3::smallint ELSE 1::smallint END
  $$;

CREATE OR REPLACE FUNCTION delivery_guard() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  IF OLD.state <> 1 OR NEW.state = 1 OR NEW.id <> OLD.id
     OR NEW.professional_id <> OLD.professional_id OR NEW.client_id <> OLD.client_id
     OR NEW.kind <> OLD.kind OR NEW.title <> OLD.title OR NEW.content <> OLD.content
     OR NEW.about_entity IS DISTINCT FROM OLD.about_entity
     OR NEW.about_id IS DISTINCT FROM OLD.about_id OR NEW.created_at <> OLD.created_at
     OR NEW.follow <> OLD.follow OR NEW.deliver_at IS DISTINCT FROM OLD.deliver_at THEN
    RAISE EXCEPTION 'a delivery is answered once' USING ERRCODE = 'MYCF0';
  END IF;
  IF NEW.state = 4 AND OLD.professional_id <> nullif(current_setting('app.user_id', true), '')::uuid
     OR NEW.state IN (2, 3) AND OLD.client_id <> nullif(current_setting('app.user_id', true), '')::uuid THEN
    RAISE EXCEPTION 'not the party who answers this way' USING ERRCODE = 'MYFB0';
  END IF;
  RETURN NEW;
END $$;

ALTER TABLE org_site ADD COLUMN address text
  CHECK (address IS NULL OR length(address) BETWEEN 1 AND 120);

-- DP5: counts and rates of an organization (or one site: clients of its
-- members) for owners and admins. Every part of a summary counts only
-- where a member holds a live grant of its category: adherence, the last
-- session and kinds need training; each alert needs its own category.
CREATE FUNCTION org_dashboard(p_org uuid, p_site uuid) RETURNS jsonb
  LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_today integer := (current_date - date '1970-01-01');
  v_result jsonb;
BEGIN
  IF public.org_caller_role(p_org) > 2 THEN
    RAISE EXCEPTION 'owners and admins only' USING ERRCODE = 'MYFB0';
  END IF;
  WITH members AS (
    SELECT m.user_id, m.site_id FROM public.org_member m
    WHERE m.org_id = p_org AND m.removed_at IS NULL
      AND (p_site IS NULL OR m.site_id = p_site)
  ), links AS (
    SELECT l.* FROM public.client_link l JOIN members ON members.user_id = l.professional_id
    WHERE l.org_id = p_org
  ), live AS (
    SELECT * FROM links WHERE ended_at IS NULL
  ), seen AS (
    SELECT DISTINCT ON (live.client_id) live.client_id, live.professional_id,
           s.last_session_day, s.week_adherence_bp, s.adherence_weeks, s.kinds
    FROM live
    JOIN public.client_summary s ON s.client_id = live.client_id
    JOIN public.consent_grant g
      ON g.client_id = live.client_id AND g.professional_id = live.professional_id
     AND g.category = 1 AND public.grant_live(g)
  ), months AS (
    SELECT generate_series(date_trunc('month', now()) - interval '4 months',
                           date_trunc('month', now()), interval '1 month') AS start
  )
  SELECT jsonb_build_object(
    'active_clients', (SELECT count(DISTINCT client_id) FROM live),
    'active_clients_before', (SELECT count(DISTINCT client_id) FROM links
                              WHERE created_at <= now() - interval '30 days'
                                AND (ended_at IS NULL OR ended_at > now() - interval '30 days')),
    'retention_bp', (SELECT CASE WHEN count(*) = 0 THEN NULL ELSE
                       (10000 * count(*) FILTER (WHERE ended_at IS NULL
                          OR ended_at > created_at + interval '90 days') / count(*))::integer END
                     FROM links WHERE created_at BETWEEN now() - interval '180 days'
                                                     AND now() - interval '90 days'),
    'retention_before_bp', (SELECT CASE WHEN count(*) = 0 THEN NULL ELSE
                       (10000 * count(*) FILTER (WHERE ended_at IS NULL
                          OR ended_at > created_at + interval '90 days') / count(*))::integer END
                     FROM links WHERE created_at BETWEEN now() - interval '210 days'
                                                     AND now() - interval '120 days'),
    'adherence_bp', (SELECT avg(week_adherence_bp)::integer FROM seen),
    'adherence_before_bp', (SELECT avg(adherence_weeks[cardinality(adherence_weeks) - 1])::integer
                            FROM seen WHERE cardinality(adherence_weeks) >= 2),
    'at_risk', (SELECT count(*) FROM seen
                WHERE last_session_day IS NULL OR last_session_day < v_today - 7),
    'cohorts', (SELECT coalesce(jsonb_agg(c ORDER BY c.month_day), '[]') FROM (
       SELECT (months.start::date - date '1970-01-01') AS month_day,
              count(links.id) AS size,
              (SELECT coalesce(jsonb_agg(kept ORDER BY k), '[]') FROM (
                 SELECT k, CASE WHEN count(links2.id) = 0 THEN 0 ELSE
                   (10000 * count(links2.id) FILTER (WHERE links2.ended_at IS NULL
                      OR links2.ended_at > months.start + make_interval(months => k + 1))
                    / count(links2.id))::integer END AS kept
                 FROM generate_series(0, 3) AS k
                 LEFT JOIN links links2
                   ON date_trunc('month', links2.created_at) = months.start
                 WHERE months.start + make_interval(months => k) <= now()
                 GROUP BY k) kk) AS kept_bp
       FROM months
       LEFT JOIN links ON date_trunc('month', links.created_at) = months.start
       GROUP BY months.start) c),
    'kinds', (SELECT coalesce(jsonb_agg(jsonb_build_object('kind', kind, 'clients', n)
                                        ORDER BY n DESC, kind), '[]')
              FROM (SELECT unnest(kinds) AS kind, count(*) AS n FROM seen GROUP BY 1) k),
    'trainers', (SELECT coalesce(jsonb_agg(jsonb_build_object(
                    'user_id', m.user_id, 'display_name', p.display_name, 'kind', p.kind,
                    'site_id', m.site_id,
                    'clients', (SELECT count(*) FROM live WHERE live.professional_id = m.user_id),
                    -- Only the member's own clients whose training they may read.
                    'adherence_bp', (SELECT avg(s.week_adherence_bp)::integer
                                     FROM live
                                     JOIN public.client_summary s ON s.client_id = live.client_id
                                     WHERE live.professional_id = m.user_id
                                       AND EXISTS (SELECT 1 FROM public.consent_grant g
                                                   WHERE g.client_id = live.client_id
                                                     AND g.professional_id = m.user_id
                                                     AND g.category = 1
                                                     AND public.grant_live(g))),
                    -- Each alert only where the member holds a live grant of
                    -- its category for that client.
                    'alerts', (SELECT count(*)
                               FROM live
                               JOIN public.client_summary s ON s.client_id = live.client_id
                               CROSS JOIN LATERAL unnest(s.alert_kinds) AS a (k)
                               WHERE live.professional_id = m.user_id
                                 AND EXISTS (SELECT 1 FROM public.consent_grant g
                                             WHERE g.client_id = live.client_id
                                               AND g.professional_id = m.user_id
                                               AND g.category = public.alert_category(a.k)
                                               AND public.grant_live(g))),
                    'deliveries_30d', (SELECT count(*) FROM public.delivery d
                                       WHERE d.professional_id = m.user_id
                                         AND d.created_at > now() - interval '30 days'))
                    ORDER BY p.display_name), '[]')
                 FROM members m LEFT JOIN public.professional p ON p.user_id = m.user_id),
    'sites', (SELECT coalesce(jsonb_agg(jsonb_build_object('site_id', s.id,
                 'clients', (SELECT count(DISTINCT live.client_id) FROM live
                             JOIN members mm ON mm.user_id = live.professional_id
                             WHERE mm.site_id = s.id))), '[]')
              FROM public.org_site s WHERE s.org_id = p_org AND s.deleted_at IS NULL)
  ) INTO v_result;
  RETURN v_result;
END $$;

-- A professional marks a client's alert resolved; it stays resolved until
-- the client's device publishes a summary without that alert.
-- Whether the caller (a professional) may see alerts of `p_kind` for
-- `p_client`: a live grant of the alert's category on a live link.
CREATE FUNCTION alert_resolution_allowed(p_client uuid, p_kind smallint) RETURNS boolean
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    SELECT EXISTS (
      SELECT 1 FROM public.consent_grant g
      JOIN public.client_link l ON l.id = g.link_id AND l.ended_at IS NULL
      WHERE g.client_id = p_client
        AND g.professional_id = nullif(current_setting('app.user_id', true), '')::uuid
        AND g.category = public.alert_category(p_kind)
        AND public.grant_live(g))
  $$;

CREATE TABLE alert_resolution (
  professional_id uuid        NOT NULL,
  client_id       uuid        NOT NULL,
  kind            smallint    NOT NULL CHECK (kind BETWEEN 1 AND 32767),
  resolved_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (professional_id, client_id, kind)
);
ALTER TABLE alert_resolution ENABLE ROW LEVEL SECURITY;
ALTER TABLE alert_resolution FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON alert_resolution TO myos_runtime
  USING (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
         AND alert_resolution_allowed(client_id, kind))
  WITH CHECK (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
              AND alert_resolution_allowed(client_id, kind));
CREATE POLICY definer ON alert_resolution TO CURRENT_USER USING (true) WITH CHECK (true);
GRANT SELECT, INSERT, DELETE ON alert_resolution TO myos_runtime;

-- The caller (a client) published a summary with `p_kinds`: resolutions of
-- alerts that cleared go.
CREATE FUNCTION alert_resolution_clear(p_kinds smallint[]) RETURNS void
  LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    DELETE FROM public.alert_resolution
    WHERE client_id = public.consent_caller() AND NOT (kind = ANY (p_kinds))
  $$;

REVOKE ALL ON FUNCTION alert_resolution_clear(smallint[]),
  alert_resolution_allowed(uuid, smallint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION alert_resolution_clear(smallint[]),
  alert_resolution_allowed(uuid, smallint), alert_category(smallint) TO myos_runtime;

REVOKE ALL ON FUNCTION client_link_set_name(uuid, text), client_link_archive(uuid),
  access_request_create(uuid, smallint, smallint), access_request_answer(uuid, boolean, smallint),
  pro_client_summaries(uuid), client_team(uuid), org_dashboard(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION client_link_set_name(uuid, text), client_link_archive(uuid),
  access_request_create(uuid, smallint, smallint), access_request_answer(uuid, boolean, smallint),
  pro_client_summaries(uuid), client_team(uuid), org_dashboard(uuid, uuid) TO myos_runtime;
