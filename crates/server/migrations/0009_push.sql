-- Remote push. Each signed-in session may register one push target (a
-- UnifiedPush or Web Push endpoint with its keys, the topics turned on and
-- the language of the texts). Events (a delivery, a request for more data,
-- a new alert on a client's card, a deletion reminder) are queued for an
-- account; when due, the server fans each event out to that account's
-- live targets that want its topic and sends one job per target, retrying
-- what the push service asks to retry. Every event is checked again when
-- it fans out and before each send: a delivery answered or withdrawn, a
-- grant revoked, an alert resolved or a deletion cancelled sends nothing.
-- Ending a session removes its target; deleting the account removes all.

-- The definer functions below read these tables as their owner.
CREATE POLICY definer_read ON delivery FOR SELECT TO CURRENT_USER USING (true);
CREATE POLICY definer_read ON account FOR SELECT TO CURRENT_USER USING (true);
CREATE POLICY definer_read ON auth_session FOR SELECT TO CURRENT_USER USING (true);

CREATE TABLE push_target (
  session_id uuid        PRIMARY KEY REFERENCES auth_session (id) ON DELETE CASCADE,
  user_id    uuid        NOT NULL REFERENCES account (user_id),
  -- 1 UnifiedPush, 2 Web Push
  provider   smallint    NOT NULL CHECK (provider BETWEEN 1 AND 2),
  endpoint   text        NOT NULL UNIQUE CHECK (length(endpoint) BETWEEN 1 AND 2048),
  p256dh     bytea       NOT NULL CHECK (octet_length(p256dh) = 65),
  auth       bytea       NOT NULL CHECK (octet_length(auth) = 16),
  -- 1 professionals, 2 client alerts
  topics     smallint[]  NOT NULL CHECK (topics <@ ARRAY[1, 2]::smallint[]),
  -- 1 English, 2 Spanish
  language   smallint    NOT NULL CHECK (language BETWEEN 1 AND 2),
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX push_target_user ON push_target (user_id);

ALTER TABLE push_target ENABLE ROW LEVEL SECURITY;
ALTER TABLE push_target FORCE ROW LEVEL SECURITY;
CREATE POLICY own_read ON push_target FOR SELECT TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY own_delete ON push_target FOR DELETE TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY maintenance ON push_target TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');
CREATE POLICY definer ON push_target TO CURRENT_USER USING (true) WITH CHECK (true);
GRANT SELECT, DELETE ON push_target TO myos_runtime;

CREATE TABLE push_event (
  id         bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  recipient  uuid        NOT NULL,
  -- 1 delivery (ref: delivery), 2 request for more data (ref: request),
  -- 3 client alert (ref: client, detail: alert kind), 4 deletion
  -- reminder (ref: account, detail: days left)
  kind       smallint    NOT NULL CHECK (kind BETWEEN 1 AND 4),
  ref        uuid        NOT NULL,
  detail     smallint,
  due_at     timestamptz NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  fanned_at  timestamptz,
  CHECK ((kind IN (3, 4)) = (detail IS NOT NULL))
);
CREATE INDEX push_event_due ON push_event (due_at) WHERE fanned_at IS NULL;
CREATE INDEX push_event_recipient ON push_event (recipient, kind);

ALTER TABLE push_event ENABLE ROW LEVEL SECURITY;
ALTER TABLE push_event FORCE ROW LEVEL SECURITY;
CREATE POLICY own_read ON push_event FOR SELECT TO myos_runtime
  USING (recipient = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY own_delete ON push_event FOR DELETE TO myos_runtime
  USING (recipient = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY maintenance ON push_event TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');
CREATE POLICY definer ON push_event TO CURRENT_USER USING (true) WITH CHECK (true);
GRANT SELECT, DELETE ON push_event TO myos_runtime;

CREATE TABLE push_job (
  id         bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  event_id   bigint      NOT NULL REFERENCES push_event (id) ON DELETE CASCADE,
  session_id uuid        NOT NULL REFERENCES push_target (session_id) ON DELETE CASCADE,
  attempts   smallint    NOT NULL DEFAULT 0 CHECK (attempts >= 0),
  next_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (event_id, session_id)
);
CREATE INDEX push_job_next ON push_job (next_at);

ALTER TABLE push_job ENABLE ROW LEVEL SECURITY;
ALTER TABLE push_job FORCE ROW LEVEL SECURITY;
CREATE POLICY maintenance ON push_job TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');
CREATE POLICY definer ON push_job TO CURRENT_USER USING (true) WITH CHECK (true);
GRANT SELECT, UPDATE, DELETE ON push_job TO myos_runtime;

-- The topic an event kind needs; deletion reminders need none.
CREATE FUNCTION push_topic(p_kind smallint) RETURNS smallint
  LANGUAGE sql IMMUTABLE SET search_path = pg_catalog AS $$
    SELECT CASE p_kind WHEN 1 THEN 1::smallint WHEN 2 THEN 1::smallint
                       WHEN 3 THEN 2::smallint END
  $$;

-- Whether an event still has something to say.
CREATE FUNCTION push_event_live(e push_event) RETURNS boolean
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    SELECT CASE e.kind
      WHEN 1 THEN EXISTS (
        SELECT 1 FROM public.delivery d
        WHERE d.id = e.ref AND d.client_id = e.recipient AND d.state = 1
          AND EXISTS (SELECT 1 FROM public.consent_grant g
                      WHERE g.client_id = d.client_id
                        AND g.professional_id = d.professional_id
                        AND g.category = public.delivery_category(d.kind)
                        AND public.grant_live(g)))
      WHEN 2 THEN EXISTS (
        SELECT 1 FROM public.access_request r
        JOIN public.client_link l ON l.id = r.link_id AND l.ended_at IS NULL
        WHERE r.id = e.ref AND l.client_id = e.recipient AND r.answered_at IS NULL)
      WHEN 3 THEN EXISTS (
        SELECT 1 FROM public.client_summary s
        WHERE s.client_id = e.ref AND e.detail = ANY (s.alert_kinds)
          AND EXISTS (SELECT 1 FROM public.consent_grant g
                      JOIN public.client_link l ON l.id = g.link_id AND l.ended_at IS NULL
                      WHERE g.client_id = e.ref AND g.professional_id = e.recipient
                        AND g.category = public.alert_category(e.detail)
                        AND public.grant_live(g))
          AND NOT EXISTS (SELECT 1 FROM public.alert_resolution a
                          WHERE a.professional_id = e.recipient AND a.client_id = e.ref
                            AND a.kind = e.detail))
      WHEN 4 THEN EXISTS (
        SELECT 1 FROM public.account a
        WHERE a.user_id = e.recipient AND a.deleted_at IS NULL
          AND a.deletion_due_at > now())
      ELSE false
    END
  $$;

-- The caller registers the push target of one of its live sessions. An
-- endpoint belongs to one session only: registering it again (a device
-- that signed out offline and signed in to another account) takes it
-- from whichever session had it, so nothing meant for one account reaches
-- a device now used by another.
CREATE FUNCTION push_target_register(p_session uuid, p_provider smallint, p_endpoint text,
                                     p_p256dh bytea, p_auth bytea, p_topics smallint[],
                                     p_language smallint)
  RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
BEGIN
  PERFORM 1 FROM public.auth_session s
  WHERE s.id = p_session AND s.user_id = v_caller AND s.revoked_at IS NULL
    AND s.refresh_expires_at > now();
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no live session' USING ERRCODE = 'MYFB0';
  END IF;
  DELETE FROM public.push_target t WHERE t.endpoint = p_endpoint AND t.session_id <> p_session;
  INSERT INTO public.push_target AS t
    (session_id, user_id, provider, endpoint, p256dh, auth, topics, language)
  VALUES (p_session, v_caller, p_provider, p_endpoint, p_p256dh, p_auth, p_topics, p_language)
  ON CONFLICT (session_id) DO UPDATE SET
    provider = excluded.provider,
    endpoint = excluded.endpoint,
    p256dh = excluded.p256dh,
    auth = excluded.auth,
    topics = excluded.topics,
    language = excluded.language,
    updated_at = now();
  -- Jobs are keyed by session: those already queued go to the new endpoint.
END $$;

-- Jobs. Runs as maintenance only: due events fan out to the recipient's
-- live targets that want their topic (events that have nothing to say
-- any more are dropped), then up to `p_limit` due jobs are claimed with a
-- five-minute lease and returned with what sending needs. Jobs of events
-- that died since they were queued are dropped instead of returned.
CREATE FUNCTION push_claim(p_limit integer)
  RETURNS TABLE (job_id bigint, attempts smallint, kind smallint, ref uuid, detail smallint,
                 event_id bigint, session_id uuid, provider smallint, endpoint text,
                 p256dh bytea, auth bytea, language smallint)
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_column
DECLARE
  v_event public.push_event;
BEGIN
  IF current_setting('app.maintenance', true) IS DISTINCT FROM 'on' THEN
    RAISE EXCEPTION 'maintenance only' USING ERRCODE = '42501';
  END IF;
  FOR v_event IN
    SELECT * FROM public.push_event e
    WHERE e.fanned_at IS NULL AND e.due_at <= now()
    ORDER BY e.due_at LIMIT 500 FOR UPDATE SKIP LOCKED
  LOOP
    IF public.push_event_live(v_event) THEN
      INSERT INTO public.push_job (event_id, session_id)
      SELECT v_event.id, t.session_id
      FROM public.push_target t
      JOIN public.auth_session s ON s.id = t.session_id
      WHERE t.user_id = v_event.recipient
        AND s.revoked_at IS NULL AND s.refresh_expires_at > now()
        AND (public.push_topic(v_event.kind) IS NULL
             OR public.push_topic(v_event.kind) = ANY (t.topics))
      ON CONFLICT DO NOTHING;
      UPDATE public.push_event SET fanned_at = now() WHERE id = v_event.id;
    ELSE
      DELETE FROM public.push_event WHERE id = v_event.id;
    END IF;
  END LOOP;
  -- Events whose jobs are all done go.
  DELETE FROM public.push_event e
  WHERE e.fanned_at IS NOT NULL
    AND NOT EXISTS (SELECT 1 FROM public.push_job j WHERE j.event_id = e.id);
  -- Jobs of events that died, or of sessions that ended or expired.
  DELETE FROM public.push_job j
  USING public.push_event e
  WHERE e.id = j.event_id AND j.next_at <= now() AND NOT public.push_event_live(e);
  DELETE FROM public.push_job j
  USING public.auth_session s
  WHERE s.id = j.session_id AND (s.revoked_at IS NOT NULL OR s.refresh_expires_at <= now());
  RETURN QUERY
    WITH claimed AS (
      SELECT j.id FROM public.push_job j
      WHERE j.next_at <= now()
      ORDER BY j.next_at LIMIT p_limit FOR UPDATE SKIP LOCKED
    ), leased AS (
      UPDATE public.push_job j SET next_at = now() + interval '5 minutes',
                                   attempts = j.attempts + 1
      FROM claimed WHERE j.id = claimed.id
      RETURNING j.id, j.attempts, j.event_id, j.session_id
    )
    SELECT l.id, l.attempts, e.kind, e.ref, e.detail, e.id, t.session_id, t.provider,
           t.endpoint,
           t.p256dh, t.auth, t.language
    FROM leased l
    JOIN public.push_event e ON e.id = l.event_id
    JOIN public.push_target t ON t.session_id = l.session_id;
END $$;

-- A delivery reaches its client when it is due.
CREATE FUNCTION push_on_delivery() RETURNS trigger
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
BEGIN
  INSERT INTO public.push_event (recipient, kind, ref, due_at)
  VALUES (NEW.client_id, 1, NEW.id, greatest(coalesce(NEW.deliver_at, now()), now()));
  RETURN NEW;
END $$;
CREATE TRIGGER push_on_delivery AFTER INSERT ON delivery
  FOR EACH ROW EXECUTE FUNCTION push_on_delivery();

-- A request for more data reaches its client at once.
CREATE FUNCTION push_on_access_request() RETURNS trigger
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
BEGIN
  INSERT INTO public.push_event (recipient, kind, ref, due_at)
  SELECT l.client_id, 2, NEW.id, now()
  FROM public.client_link l WHERE l.id = NEW.link_id;
  RETURN NEW;
END $$;
CREATE TRIGGER push_on_access_request AFTER INSERT ON access_request
  FOR EACH ROW EXECUTE FUNCTION push_on_access_request();

-- An alert new in a client's summary reaches every professional who may
-- see it (a live grant of the alert's category), once a day at most per
-- professional, client and alert.
CREATE FUNCTION push_on_alerts() RETURNS trigger
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
BEGIN
  INSERT INTO public.push_event (recipient, kind, ref, detail, due_at)
  SELECT DISTINCT g.professional_id, 3, NEW.client_id, k.kind, now()
  FROM unnest(NEW.alert_kinds) AS k (kind)
  JOIN public.consent_grant g ON g.client_id = NEW.client_id
       AND g.category = public.alert_category(k.kind) AND public.grant_live(g)
  WHERE (TG_OP = 'INSERT' OR NOT (k.kind = ANY (OLD.alert_kinds)))
    AND NOT EXISTS (
      SELECT 1 FROM public.push_event p
      WHERE p.recipient = g.professional_id AND p.kind = 3 AND p.ref = NEW.client_id
        AND p.detail = k.kind AND p.created_at > now() - interval '1 day');
  RETURN NEW;
END $$;
CREATE TRIGGER push_on_alerts AFTER INSERT OR UPDATE OF alert_kinds ON client_summary
  FOR EACH ROW EXECUTE FUNCTION push_on_alerts();

-- A scheduled deletion reminds the account seven days and one day before
-- the purge; cancelling it drops the reminders.
CREATE FUNCTION push_on_deletion() RETURNS trigger
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
BEGIN
  IF NEW.deletion_due_at IS NOT NULL AND OLD.deletion_due_at IS NULL
     AND NEW.deleted_at IS NULL THEN
    INSERT INTO public.push_event (recipient, kind, ref, detail, due_at)
    SELECT NEW.user_id, 4, NEW.user_id, d.days,
           NEW.deletion_due_at - make_interval(days => d.days)
    FROM (VALUES (7::smallint), (1::smallint)) AS d (days)
    WHERE NEW.deletion_due_at - make_interval(days => d.days) > now();
  ELSIF NEW.deletion_due_at IS NULL AND OLD.deletion_due_at IS NOT NULL THEN
    DELETE FROM public.push_event WHERE recipient = NEW.user_id AND kind = 4;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER push_on_deletion AFTER UPDATE OF deletion_due_at ON account
  FOR EACH ROW EXECUTE FUNCTION push_on_deletion();

-- An ended session takes its push target along.
CREATE FUNCTION push_on_session_end() RETURNS trigger
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
BEGIN
  DELETE FROM public.push_target WHERE session_id = NEW.id;
  RETURN NEW;
END $$;
CREATE TRIGGER push_on_session_end AFTER UPDATE OF revoked_at ON auth_session
  FOR EACH ROW WHEN (NEW.revoked_at IS NOT NULL) EXECUTE FUNCTION push_on_session_end();

REVOKE ALL ON FUNCTION push_topic(smallint), push_event_live(push_event),
  push_target_register(uuid, smallint, text, bytea, bytea, smallint[], smallint),
  push_claim(integer), push_on_delivery(), push_on_access_request(), push_on_alerts(),
  push_on_deletion(), push_on_session_end() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION push_topic(smallint),
  push_target_register(uuid, smallint, text, bytea, bytea, smallint[], smallint),
  push_claim(integer) TO myos_runtime;
