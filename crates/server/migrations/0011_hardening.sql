-- Hardening: who may create objects, which columns the runtime may write,
-- bound sign-in codes with a lockout, step-up before identity and deletion
-- changes with a notice to the account's devices, the references a purge
-- also clears, purges that retry instead of blocking, a worker lease,
-- per-account storage counters and the server's data epoch.

-- Only the owner creates objects in the schema (PostgreSQL before 15 lets
-- every role create there).
REVOKE CREATE ON SCHEMA public FROM PUBLIC;

-- Admins rename an organization; its limits change only through the
-- owner's functions.
REVOKE UPDATE ON organization FROM myos_runtime;
GRANT UPDATE (name) ON organization TO myos_runtime;

-- A professional creates an invitation and may revoke it; nothing else of
-- it changes outside the definer functions (use, link).
REVOKE INSERT, UPDATE ON client_invite FROM myos_runtime;
GRANT INSERT (id, professional_id, org_id, token_hash, categories, cycle_access, expires_at,
              code_hash, suggested_name, emailed)
  ON client_invite TO myos_runtime;
GRANT UPDATE (revoked_at) ON client_invite TO myos_runtime;

-- Mailed codes belong to the attempt that asked for them: the code check
-- needs the attempt's secret too, so codes asked by someone else for the
-- same address are not theirs to guess. `source_hash`: keyed hash of the
-- asking address block, for the per-source limit.
ALTER TABLE email_code ADD COLUMN attempt_hash bytea
  CHECK (attempt_hash IS NULL OR octet_length(attempt_hash) = 32);
ALTER TABLE email_code ADD COLUMN source_hash bytea
  CHECK (source_hash IS NULL OR octet_length(source_hash) = 32);
CREATE UNIQUE INDEX email_code_attempt ON email_code (attempt_hash)
  WHERE attempt_hash IS NOT NULL;

-- Wrong codes per address over a day. Every few failures lock the address
-- for a while, doubling each time; while locked only an attempt that has
-- not failed yet may still be checked (the owner typing the code they just
-- received is never locked out by someone else's guesses).
CREATE TABLE email_guard (
  email_hash   bytea       PRIMARY KEY CHECK (octet_length(email_hash) = 32),
  failures     integer     NOT NULL DEFAULT 0 CHECK (failures >= 0),
  window_start timestamptz NOT NULL DEFAULT now(),
  lockouts     smallint    NOT NULL DEFAULT 0 CHECK (lockouts >= 0),
  locked_until timestamptz
);
ALTER TABLE email_guard ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_guard FORCE ROW LEVEL SECURITY;
CREATE POLICY auth ON email_guard TO myos_runtime
  USING (current_setting('app.scope', true) = 'auth')
  WITH CHECK (current_setting('app.scope', true) = 'auth');
CREATE POLICY maintenance ON email_guard TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');
GRANT SELECT, INSERT, UPDATE, DELETE ON email_guard TO myos_runtime;

-- When the session last proved who it is (its sign-in, or a re-check):
-- linking or removing identities and asking for deletion need it recent.
-- Backfills run with row-level security lifted for the migration role
-- (FORCE applies the policies to the tables' owner too, and none of them
-- lets the owner write): the whole migration is one transaction, so no
-- other session ever sees the tables without it.
ALTER TABLE auth_session ADD COLUMN verified_at timestamptz;
ALTER TABLE auth_session NO FORCE ROW LEVEL SECURITY;
UPDATE auth_session SET verified_at = created_at;
ALTER TABLE auth_session FORCE ROW LEVEL SECURITY;
ALTER TABLE auth_session ALTER COLUMN verified_at SET NOT NULL;
ALTER TABLE auth_session ALTER COLUMN verified_at SET DEFAULT now();

-- 5: account security notice (ref: account; detail 1 identity linked,
-- 2 identity removed, 3 deletion requested). Needs no topic.
ALTER TABLE push_event DROP CONSTRAINT push_event_kind_check;
ALTER TABLE push_event ADD CONSTRAINT push_event_kind_check CHECK (kind BETWEEN 1 AND 5);
ALTER TABLE push_event DROP CONSTRAINT push_event_check;
ALTER TABLE push_event ADD CONSTRAINT push_event_check
  CHECK ((kind IN (3, 4, 5)) = (detail IS NOT NULL));

CREATE OR REPLACE FUNCTION push_event_live(e push_event) RETURNS boolean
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
      WHEN 5 THEN EXISTS (
        SELECT 1 FROM public.account a
        WHERE a.user_id = e.recipient AND a.deleted_at IS NULL)
      ELSE false
    END
  $$;

-- The caller's devices hear about a change to the account's security.
CREATE FUNCTION push_security_notice(p_detail smallint) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
BEGIN
  IF p_detail NOT BETWEEN 1 AND 3 THEN
    RAISE EXCEPTION 'unknown notice' USING ERRCODE = 'MYIR0';
  END IF;
  INSERT INTO public.push_event (recipient, kind, ref, detail, due_at)
  VALUES (v_caller, 5, v_caller, p_detail, now());
END $$;

-- What a purge clears beyond the account's own rows: names others keep
-- for the account on links and invitations, its alert history, requests
-- on its links, and its place in organizations (an organization left
-- without an owner goes to its longest-serving admin, else trainer; one
-- nobody else is left in loses its name and sites).
CREATE FUNCTION purge_user_refs(p_user uuid) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_org record;
  v_heir uuid;
BEGIN
  IF p_user IS DISTINCT FROM public.consent_caller() THEN
    RAISE EXCEPTION 'only the account being purged' USING ERRCODE = '42501';
  END IF;
  UPDATE public.client_link SET client_name = NULL
  WHERE client_id = p_user AND client_name IS NOT NULL;
  UPDATE public.client_invite i SET suggested_name = NULL
  FROM public.client_link l
  WHERE l.id = i.link_id AND l.client_id = p_user AND i.suggested_name IS NOT NULL;
  DELETE FROM public.alert_resolution WHERE professional_id = p_user OR client_id = p_user;
  DELETE FROM public.alert_response WHERE professional_id = p_user OR client_id = p_user;
  DELETE FROM public.access_request r
  USING public.client_link l
  WHERE l.id = r.link_id AND (l.client_id = p_user OR l.professional_id = p_user);
  UPDATE public.org_invite SET revoked_at = now()
  WHERE created_by = p_user AND revoked_at IS NULL;
  -- Memberships ended when deletion was asked (`consent_revoke_all`).
  UPDATE public.org_member SET removed_at = now()
  WHERE user_id = p_user AND removed_at IS NULL;
  FOR v_org IN
    SELECT DISTINCT m.org_id FROM public.org_member m WHERE m.user_id = p_user
  LOOP
    SELECT m.user_id INTO v_heir FROM public.org_member m
    WHERE m.org_id = v_org.org_id AND m.removed_at IS NULL
    ORDER BY m.role, m.joined_at LIMIT 1;
    IF v_heir IS NULL THEN
      UPDATE public.organization SET name = '-' WHERE id = v_org.org_id;
      UPDATE public.org_site SET name = '-', address = NULL,
                                 deleted_at = coalesce(deleted_at, now())
      WHERE org_id = v_org.org_id;
    ELSIF NOT EXISTS (SELECT 1 FROM public.org_member m
                      WHERE m.org_id = v_org.org_id AND m.removed_at IS NULL
                        AND m.role = 1) THEN
      UPDATE public.org_member SET role = 1
      WHERE org_id = v_org.org_id AND user_id = v_heir;
    END IF;
  END LOOP;
END $$;

-- Accounts whose purge failed wait before the next try, so one broken
-- account never holds up the others.
CREATE TABLE purge_retry (
  user_id  uuid        PRIMARY KEY,
  failures integer     NOT NULL CHECK (failures > 0),
  retry_at timestamptz NOT NULL
);
ALTER TABLE purge_retry ENABLE ROW LEVEL SECURITY;
ALTER TABLE purge_retry FORCE ROW LEVEL SECURITY;
CREATE POLICY maintenance ON purge_retry TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on')
  WITH CHECK (current_setting('app.maintenance', true) = 'on');
GRANT SELECT, INSERT, UPDATE, DELETE ON purge_retry TO myos_runtime;

-- One holder at a time for background work that must not run twice at
-- once (the Strava worker): a lease that the holder renews.
CREATE TABLE worker_lease (
  name   text        PRIMARY KEY CHECK (length(name) BETWEEN 1 AND 64),
  holder uuid        NOT NULL,
  until  timestamptz NOT NULL
);
ALTER TABLE worker_lease ENABLE ROW LEVEL SECURITY;
ALTER TABLE worker_lease FORCE ROW LEVEL SECURITY;
CREATE POLICY maintenance ON worker_lease TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on')
  WITH CHECK (current_setting('app.maintenance', true) = 'on');
GRANT SELECT, INSERT, UPDATE, DELETE ON worker_lease TO myos_runtime;

-- What each account stores (rows and payload bytes), kept by the
-- statement triggers below; pushes past the quota are refused.
ALTER TABLE user_rev ADD COLUMN row_count bigint NOT NULL DEFAULT 0;
ALTER TABLE user_rev ADD COLUMN payload_bytes bigint NOT NULL DEFAULT 0;
ALTER TABLE user_rev NO FORCE ROW LEVEL SECURITY;
ALTER TABLE sync_row NO FORCE ROW LEVEL SECURITY;
UPDATE user_rev u SET row_count = s.rows, payload_bytes = s.bytes
FROM (SELECT user_id, count(*) AS rows, sum(octet_length(payload)) AS bytes
      FROM sync_row GROUP BY user_id) s
WHERE s.user_id = u.user_id;
ALTER TABLE user_rev FORCE ROW LEVEL SECURITY;
ALTER TABLE sync_row FORCE ROW LEVEL SECURITY;

CREATE FUNCTION sync_row_usage_insert() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  UPDATE public.user_rev u
  SET row_count = u.row_count + d.rows, payload_bytes = u.payload_bytes + d.bytes
  FROM (SELECT user_id, count(*) AS rows, sum(octet_length(payload)) AS bytes
        FROM new_rows GROUP BY user_id) d
  WHERE u.user_id = d.user_id;
  RETURN NULL;
END $$;
CREATE FUNCTION sync_row_usage_update() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  UPDATE public.user_rev u SET payload_bytes = u.payload_bytes + d.bytes
  FROM (SELECT user_id, sum(bytes) AS bytes FROM (
          SELECT user_id, octet_length(payload)::bigint AS bytes FROM new_rows
          UNION ALL
          SELECT user_id, -octet_length(payload)::bigint FROM old_rows) c
        GROUP BY user_id) d
  WHERE u.user_id = d.user_id AND d.bytes <> 0;
  RETURN NULL;
END $$;
CREATE FUNCTION sync_row_usage_delete() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  UPDATE public.user_rev u
  SET row_count = greatest(u.row_count - d.rows, 0),
      payload_bytes = greatest(u.payload_bytes - d.bytes, 0)
  FROM (SELECT user_id, count(*) AS rows, sum(octet_length(payload)) AS bytes
        FROM old_rows GROUP BY user_id) d
  WHERE u.user_id = d.user_id;
  RETURN NULL;
END $$;
CREATE TRIGGER sync_row_usage_insert AFTER INSERT ON sync_row
  REFERENCING NEW TABLE AS new_rows
  FOR EACH STATEMENT EXECUTE FUNCTION sync_row_usage_insert();
CREATE TRIGGER sync_row_usage_update AFTER UPDATE ON sync_row
  REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows
  FOR EACH STATEMENT EXECUTE FUNCTION sync_row_usage_update();
CREATE TRIGGER sync_row_usage_delete AFTER DELETE ON sync_row
  REFERENCING OLD TABLE AS old_rows
  FOR EACH STATEMENT EXECUTE FUNCTION sync_row_usage_delete();

-- The data epoch: a new value after a restore from backup (the operator
-- runs `myos-server rotate-epoch`) tells devices the server may have lost
-- writes they already saw, so they send their rows again.
CREATE TABLE server_epoch (
  id         boolean     PRIMARY KEY DEFAULT true CHECK (id),
  epoch      uuid        NOT NULL,
  rotated_at timestamptz NOT NULL DEFAULT now()
);
INSERT INTO server_epoch (epoch) VALUES (gen_random_uuid());
ALTER TABLE server_epoch ENABLE ROW LEVEL SECURITY;
ALTER TABLE server_epoch FORCE ROW LEVEL SECURITY;
CREATE POLICY read ON server_epoch FOR SELECT TO myos_runtime USING (true);
CREATE POLICY definer ON server_epoch TO CURRENT_USER USING (true) WITH CHECK (true);
GRANT SELECT ON server_epoch TO myos_runtime;

REVOKE ALL ON FUNCTION push_security_notice(smallint), purge_user_refs(uuid),
  sync_row_usage_insert(), sync_row_usage_update(), sync_row_usage_delete() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION push_security_notice(smallint), purge_user_refs(uuid),
  sync_row_usage_insert(), sync_row_usage_update(), sync_row_usage_delete() TO myos_runtime;
