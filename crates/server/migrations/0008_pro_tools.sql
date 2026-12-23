-- The professional panel's tools: short codes and mailed client
-- invitations, reports whose sections each need their category's grant,
-- when an alert first showed (with the time a professional took to resolve
-- it) and the rule behind an imbalance, eight weeks of adherence, and the
-- dashboard over a chosen period.

-- Client invitations also open with a short code (stored as a keyed hash,
-- like mailed sign-in codes) and may carry the name the professional gave
-- the client when inviting by mail.
ALTER TABLE client_invite ADD COLUMN code_hash bytea UNIQUE
  CHECK (code_hash IS NULL OR octet_length(code_hash) = 32);
ALTER TABLE client_invite ADD COLUMN suggested_name text
  CHECK (suggested_name IS NULL OR length(suggested_name) BETWEEN 1 AND 80);
ALTER TABLE client_invite ADD COLUMN emailed boolean NOT NULL DEFAULT false;
CREATE INDEX client_invite_emailed ON client_invite (professional_id, created_at)
  WHERE emailed;

DROP FUNCTION client_invite_preview(bytea);
CREATE FUNCTION client_invite_preview(p_hash bytea)
  RETURNS TABLE (professional_id uuid, display_name text, kind smallint, org_name text,
                 categories smallint[], cycle_access smallint, expires_at timestamptz,
                 suggested_name text)
  LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_column
BEGIN
  PERFORM public.consent_caller();
  RETURN QUERY
    SELECT i.professional_id, p.display_name, p.kind, o.name, i.categories, i.cycle_access,
           i.expires_at, i.suggested_name
    FROM public.client_invite i
    JOIN public.professional p ON p.user_id = i.professional_id
    LEFT JOIN public.organization o ON o.id = i.org_id
    WHERE (i.token_hash = p_hash OR i.code_hash = p_hash)
      AND i.used_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now();
  IF NOT FOUND THEN
    RAISE EXCEPTION 'invitation not valid' USING ERRCODE = 'MYIV0';
  END IF;
END $$;

CREATE OR REPLACE FUNCTION client_invite_accept(p_hash bytea) RETURNS uuid
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_invite public.client_invite;
  v_org public.organization;
  v_link uuid := gen_random_uuid();
BEGIN
  SELECT * INTO v_invite FROM public.client_invite i
  WHERE i.token_hash = p_hash OR i.code_hash = p_hash FOR UPDATE;
  IF NOT FOUND OR v_invite.used_at IS NOT NULL OR v_invite.revoked_at IS NOT NULL
     OR v_invite.expires_at <= now() THEN
    RAISE EXCEPTION 'invitation not valid' USING ERRCODE = 'MYIV0';
  END IF;
  IF v_invite.professional_id = v_caller THEN
    RAISE EXCEPTION 'own invitation' USING ERRCODE = 'MYFB0';
  END IF;
  PERFORM 1 FROM public.client_link l
  WHERE l.client_id = v_caller AND l.professional_id = v_invite.professional_id
    AND l.ended_at IS NULL;
  IF FOUND THEN
    RAISE EXCEPTION 'already linked' USING ERRCODE = 'MYCF0';
  END IF;
  IF v_invite.org_id IS NOT NULL THEN
    SELECT * INTO v_org FROM public.organization o WHERE o.id = v_invite.org_id FOR UPDATE;
    PERFORM 1 FROM public.org_member m
    WHERE m.org_id = v_invite.org_id AND m.user_id = v_invite.professional_id
      AND m.removed_at IS NULL;
    IF NOT FOUND THEN
      RAISE EXCEPTION 'professional left the organization' USING ERRCODE = 'MYIV0';
    END IF;
    IF (SELECT clients FROM public.org_usage(v_org.id)) >= v_org.client_limit THEN
      RAISE EXCEPTION 'no room for another client' USING ERRCODE = 'MYCL0';
    END IF;
  END IF;
  INSERT INTO public.client_link (id, client_id, professional_id, org_id)
  VALUES (v_link, v_caller, v_invite.professional_id, v_invite.org_id);
  UPDATE public.client_invite SET used_at = now(), link_id = v_link WHERE id = v_invite.id;
  RETURN v_link;
END $$;

-- Summaries: eight weeks of adherence, the rule behind each alert and when
-- the server first saw it (kept while the alert stays in later summaries).
ALTER TABLE client_summary DROP CONSTRAINT client_summary_adherence_weeks_check;
ALTER TABLE client_summary ADD CONSTRAINT client_summary_adherence_weeks_check
  CHECK (cardinality(adherence_weeks) <= 8);
ALTER TABLE client_summary ADD COLUMN alert_details smallint[] NOT NULL DEFAULT '{}';
ALTER TABLE client_summary ADD COLUMN alert_since timestamptz[] NOT NULL DEFAULT '{}';
-- Row-level security is lifted for the backfill only (FORCE applies the
-- policies to the owner, and none lets it write); one transaction, so no
-- other session sees the table without it.
ALTER TABLE client_summary NO FORCE ROW LEVEL SECURITY;
UPDATE client_summary
SET alert_details = array_fill(NULL::smallint, ARRAY[cardinality(alert_kinds)]),
    alert_since = array_fill(updated_at, ARRAY[cardinality(alert_kinds)]);
ALTER TABLE client_summary FORCE ROW LEVEL SECURITY;
ALTER TABLE client_summary ADD CONSTRAINT client_summary_alert_parts
  CHECK (cardinality(alert_details) = cardinality(alert_kinds)
         AND cardinality(alert_since) = cardinality(alert_kinds));

DROP FUNCTION pro_client_summaries(uuid);
CREATE FUNCTION pro_client_summaries(p_client uuid)
  RETURNS TABLE (client_id uuid, last_session_day integer, week_adherence_bp integer,
                 alert_kinds smallint[], alert_values bigint[], updated_at timestamptz,
                 goal smallint, adherence_weeks integer[], map_muscles smallint[],
                 map_levels smallint[], kinds smallint[], alert_details smallint[],
                 alert_since bigint[])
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
    SELECT coalesce(array_agg(k ORDER BY n), '{}'), coalesce(array_agg(v ORDER BY n), '{}'),
           coalesce(array_agg(d ORDER BY n), '{}'),
           coalesce(array_agg(public.epoch_ms(t) ORDER BY n), '{}')
    INTO alert_kinds, alert_values, alert_details, alert_since
    FROM unnest(v_row.alert_kinds, v_row.alert_values, v_row.alert_details, v_row.alert_since)
         WITH ORDINALITY AS a (k, v, d, t, n)
    WHERE public.alert_category(k) = ANY (v_categories);
    INSERT INTO public.access_audit (actor_id, client_id, categories, action, rows)
    VALUES (v_caller, v_row.client_id, v_categories, 2, 1);
    RETURN NEXT;
  END LOOP;
END $$;

-- How long each resolved alert had been showing: one row per resolution,
-- for the response time of DP5. Written by the trigger below only.
CREATE TABLE alert_response (
  id              bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  professional_id uuid        NOT NULL,
  client_id       uuid        NOT NULL,
  kind            smallint    NOT NULL,
  raised_at       timestamptz NOT NULL,
  resolved_at     timestamptz NOT NULL DEFAULT now(),
  CHECK (resolved_at >= raised_at)
);
CREATE INDEX alert_response_professional ON alert_response (professional_id, resolved_at);
ALTER TABLE alert_response ENABLE ROW LEVEL SECURITY;
ALTER TABLE alert_response FORCE ROW LEVEL SECURITY;
CREATE POLICY own_read ON alert_response FOR SELECT TO myos_runtime
  USING (professional_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer ON alert_response TO CURRENT_USER USING (true) WITH CHECK (true);
GRANT SELECT ON alert_response TO myos_runtime;

CREATE FUNCTION alert_response_record() RETURNS trigger
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_since timestamptz;
BEGIN
  SELECT a.t INTO v_since
  FROM public.client_summary s,
       unnest(s.alert_kinds, s.alert_since) AS a (k, t)
  WHERE s.client_id = NEW.client_id AND a.k = NEW.kind;
  IF v_since IS NOT NULL AND v_since <= NEW.resolved_at THEN
    INSERT INTO public.alert_response (professional_id, client_id, kind, raised_at, resolved_at)
    VALUES (NEW.professional_id, NEW.client_id, NEW.kind, v_since, NEW.resolved_at);
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER alert_response_record AFTER INSERT ON alert_resolution
  FOR EACH ROW EXECUTE FUNCTION alert_response_record();

-- Reports: the categories their sections need. A report is sent only when
-- the professional holds a live grant of every one of them (and of
-- training, the report's own category).
ALTER TABLE delivery ADD COLUMN report_categories smallint[]
  CHECK (report_categories IS NULL
         OR report_categories <@ ARRAY[1, 2, 3, 4, 5]::smallint[]);
ALTER TABLE delivery ADD CONSTRAINT delivery_report_categories
  CHECK (report_categories IS NULL OR kind = 5);

DROP POLICY professional_send ON delivery;
CREATE POLICY professional_send ON delivery FOR INSERT TO myos_runtime
  WITH CHECK (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
              AND state = 1
              AND EXISTS (SELECT 1 FROM consent_grant g
                          WHERE g.client_id = delivery.client_id
                            AND g.professional_id = delivery.professional_id
                            AND g.category = delivery_category(delivery.kind)
                            AND grant_live(g))
              AND (delivery.kind <> 5 OR (
                     delivery.report_categories IS NOT NULL
                     AND NOT EXISTS (
                       SELECT 1 FROM unnest(delivery.report_categories) AS c (category)
                       WHERE NOT EXISTS (
                         SELECT 1 FROM consent_grant g
                         WHERE g.client_id = delivery.client_id
                           AND g.professional_id = delivery.professional_id
                           AND g.category = c.category
                           AND grant_live(g))))));

CREATE OR REPLACE FUNCTION delivery_guard() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  IF OLD.state <> 1 OR NEW.state = 1 OR NEW.id <> OLD.id
     OR NEW.professional_id <> OLD.professional_id OR NEW.client_id <> OLD.client_id
     OR NEW.kind <> OLD.kind OR NEW.title <> OLD.title OR NEW.content <> OLD.content
     OR NEW.about_entity IS DISTINCT FROM OLD.about_entity
     OR NEW.about_id IS DISTINCT FROM OLD.about_id OR NEW.created_at <> OLD.created_at
     OR NEW.follow <> OLD.follow OR NEW.deliver_at IS DISTINCT FROM OLD.deliver_at
     OR NEW.report_categories IS DISTINCT FROM OLD.report_categories THEN
    RAISE EXCEPTION 'a delivery is answered once' USING ERRCODE = 'MYCF0';
  END IF;
  IF NEW.state = 4 AND OLD.professional_id <> nullif(current_setting('app.user_id', true), '')::uuid
     OR NEW.state IN (2, 3) AND OLD.client_id <> nullif(current_setting('app.user_id', true), '')::uuid THEN
    RAISE EXCEPTION 'not the party who answers this way' USING ERRCODE = 'MYFB0';
  END IF;
  RETURN NEW;
END $$;

-- DP5 over a chosen period (`p_days`): active clients then, deliveries and
-- response times within it; the rest as before. Imbalances count by the
-- rule behind them, only where the member holds a live training grant.
DROP FUNCTION org_dashboard(uuid, uuid);
CREATE FUNCTION org_dashboard(p_org uuid, p_site uuid, p_days integer) RETURNS jsonb
  LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_today integer := (current_date - date '1970-01-01');
  v_range interval := make_interval(days => p_days);
  v_result jsonb;
BEGIN
  IF public.org_caller_role(p_org) > 2 THEN
    RAISE EXCEPTION 'owners and admins only' USING ERRCODE = 'MYFB0';
  END IF;
  IF p_days NOT IN (30, 90, 180, 365) THEN
    RAISE EXCEPTION 'unknown period' USING ERRCODE = 'MYIR0';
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
           s.last_session_day, s.week_adherence_bp, s.adherence_weeks, s.kinds,
           s.alert_kinds, s.alert_details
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
    'range_days', p_days,
    'active_clients', (SELECT count(DISTINCT client_id) FROM live),
    'active_clients_before', (SELECT count(DISTINCT client_id) FROM links
                              WHERE created_at <= now() - v_range
                                AND (ended_at IS NULL OR ended_at > now() - v_range)),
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
    'clients_seen', (SELECT count(*) FROM seen),
    'imbalances', (SELECT coalesce(jsonb_agg(jsonb_build_object('rule', rule, 'clients', n)
                                             ORDER BY n DESC, rule), '[]')
                   FROM (SELECT a.d AS rule, count(DISTINCT seen.client_id) AS n
                         FROM seen CROSS JOIN LATERAL unnest(seen.alert_kinds, seen.alert_details)
                              AS a (k, d)
                         WHERE a.k = 2 AND a.d IS NOT NULL
                         GROUP BY a.d) r),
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
                                         AND d.created_at > now() - interval '30 days'),
                    -- Resolutions of alerts of clients still linked through
                    -- the organization, within the period.
                    'response_ms', (SELECT (avg(public.epoch_ms(r.resolved_at)
                                               - public.epoch_ms(r.raised_at)))::bigint
                                    FROM public.alert_response r
                                    WHERE r.professional_id = m.user_id
                                      AND r.resolved_at > now() - v_range
                                      AND EXISTS (SELECT 1 FROM links
                                                  WHERE links.client_id = r.client_id
                                                    AND links.professional_id = m.user_id)))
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

REVOKE ALL ON FUNCTION client_invite_preview(bytea), pro_client_summaries(uuid),
  org_dashboard(uuid, uuid, integer), alert_response_record() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION client_invite_preview(bytea), pro_client_summaries(uuid),
  org_dashboard(uuid, uuid, integer) TO myos_runtime;
