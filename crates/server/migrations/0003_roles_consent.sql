-- Separate roles: the migration role owns every table and function; the
-- server runs as a member of the group role `myos_runtime` (created by the
-- deployment, never a table owner, superuser or BYPASSRLS role), which gets
-- only what it needs. Consent is written only through the SECURITY DEFINER
-- functions below, which take the caller from `app.user_id` and the time
-- from the database clock; history is append-only.

GRANT USAGE ON SCHEMA public TO myos_runtime;
GRANT SELECT ON schema_version, data_category, entity_category TO myos_runtime;
GRANT SELECT, INSERT, UPDATE, DELETE ON user_rev, sync_row, push_receipt TO myos_runtime;
REVOKE ALL ON consent_grant, consent_event FROM PUBLIC;
GRANT SELECT ON consent_grant, consent_event TO myos_runtime;

-- Grants: everyone involved reads; writes come from the functions (which
-- run as the owner, still under these policies: FORCE ROW LEVEL SECURITY).
DROP POLICY client ON consent_grant;
CREATE POLICY client_read ON consent_grant FOR SELECT
  USING (client_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY client_write ON consent_grant FOR ALL TO CURRENT_USER
  USING (client_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (client_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY professional_revoke ON consent_grant FOR UPDATE TO CURRENT_USER
  USING (professional_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (professional_id = nullif(current_setting('app.user_id', true), '')::uuid);

DROP POLICY client_append ON consent_event;
CREATE POLICY professional_read ON consent_event FOR SELECT
  USING (actor_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY append ON consent_event FOR INSERT TO CURRENT_USER
  WITH CHECK (actor_id = nullif(current_setting('app.user_id', true), '')::uuid);

-- A grant changes only by its access level (cycle grants) and by being
-- revoked once; revoked grants are frozen; grants are never deleted.
CREATE FUNCTION consent_grant_guard() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'consent grants are never deleted' USING ERRCODE = '42501';
  END IF;
  IF OLD.revoked_at IS NOT NULL THEN
    RAISE EXCEPTION 'a revoked grant cannot change' USING ERRCODE = '42501';
  END IF;
  IF NEW.id <> OLD.id OR NEW.client_id <> OLD.client_id
     OR NEW.professional_id <> OLD.professional_id
     OR NEW.org_id IS DISTINCT FROM OLD.org_id OR NEW.category <> OLD.category
     OR NEW.data_from IS DISTINCT FROM OLD.data_from
     OR NEW.expires_at IS DISTINCT FROM OLD.expires_at
     OR NEW.terms_version <> OLD.terms_version OR NEW.granted_at <> OLD.granted_at THEN
    RAISE EXCEPTION 'only the access level and the revocation of a grant change'
      USING ERRCODE = '42501';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER consent_grant_guard BEFORE UPDATE OR DELETE ON consent_grant
  FOR EACH ROW EXECUTE FUNCTION consent_grant_guard();

CREATE FUNCTION consent_event_append_only() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  RAISE EXCEPTION 'consent history is append-only' USING ERRCODE = '42501';
END $$;
CREATE TRIGGER consent_event_append_only BEFORE UPDATE OR DELETE ON consent_event
  FOR EACH ROW EXECUTE FUNCTION consent_event_append_only();
CREATE TRIGGER consent_event_no_truncate BEFORE TRUNCATE ON consent_event
  FOR EACH STATEMENT EXECUTE FUNCTION consent_event_append_only();

-- The caller, from the per-transaction setting the server sets after
-- authenticating the request.
CREATE FUNCTION consent_caller() RETURNS uuid
  LANGUAGE plpgsql STABLE SET search_path = pg_catalog, public AS $$
DECLARE
  caller uuid := nullif(current_setting('app.user_id', true), '')::uuid;
BEGIN
  IF caller IS NULL THEN
    RAISE EXCEPTION 'no authenticated caller' USING ERRCODE = '42501';
  END IF;
  RETURN caller;
END $$;

-- The caller (a client) grants `professional` access to `category`.
CREATE FUNCTION consent_grant_create(
  professional uuid, category smallint, access smallint, data_from date,
  expires_at timestamptz, terms_version integer
) RETURNS uuid
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_variable
DECLARE
  caller uuid := public.consent_caller();
  created uuid := gen_random_uuid();
BEGIN
  INSERT INTO public.consent_grant
    (id, client_id, professional_id, category, access, data_from, expires_at, terms_version)
  VALUES (created, caller, professional, category, access, data_from, expires_at,
          terms_version);
  INSERT INTO public.consent_event (grant_id, client_id, kind, access, actor_id)
  VALUES (created, caller, 1, access, caller);
  RETURN created;
END $$;

-- The caller (the client) changes the access level of a live cycle grant.
CREATE FUNCTION consent_grant_set_access(grant_id uuid, access smallint) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_variable
DECLARE
  caller uuid := public.consent_caller();
BEGIN
  UPDATE public.consent_grant g SET access = consent_grant_set_access.access
  WHERE g.id = consent_grant_set_access.grant_id AND g.client_id = caller
    AND g.revoked_at IS NULL AND g.category = 5;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no live cycle grant of the caller' USING ERRCODE = 'P0002';
  END IF;
  INSERT INTO public.consent_event (grant_id, client_id, kind, access, actor_id)
  VALUES (consent_grant_set_access.grant_id, caller, 2, consent_grant_set_access.access, caller);
END $$;

-- The client, or the professional who holds it, ends a live grant.
CREATE FUNCTION consent_grant_revoke(grant_id uuid) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_variable
DECLARE
  caller uuid := public.consent_caller();
  client uuid;
BEGIN
  UPDATE public.consent_grant g SET revoked_at = now()
  WHERE g.id = consent_grant_revoke.grant_id AND g.revoked_at IS NULL
    AND (g.client_id = caller OR g.professional_id = caller)
  RETURNING g.client_id INTO client;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no live grant of the caller' USING ERRCODE = 'P0002';
  END IF;
  INSERT INTO public.consent_event (grant_id, client_id, kind, access, actor_id)
  VALUES (consent_grant_revoke.grant_id, client, 3, NULL, caller);
END $$;

-- Every live grant the caller gave or holds ends (account erasure).
CREATE FUNCTION consent_revoke_all() RETURNS integer
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_variable
DECLARE
  caller uuid := public.consent_caller();
  ended integer;
BEGIN
  WITH revoked AS (
    UPDATE public.consent_grant g SET revoked_at = now()
    WHERE g.revoked_at IS NULL AND (g.client_id = caller OR g.professional_id = caller)
    RETURNING g.id, g.client_id
  ), logged AS (
    INSERT INTO public.consent_event (grant_id, client_id, kind, access, actor_id)
    SELECT id, client_id, 3, NULL, caller FROM revoked
    RETURNING 1
  )
  SELECT count(*) INTO ended FROM logged;
  RETURN ended;
END $$;

REVOKE ALL ON FUNCTION consent_grant_create(uuid, smallint, smallint, date, timestamptz, integer),
  consent_grant_set_access(uuid, smallint), consent_grant_revoke(uuid), consent_revoke_all(),
  consent_caller() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION
  consent_grant_create(uuid, smallint, smallint, date, timestamptz, integer),
  consent_grant_set_access(uuid, smallint), consent_grant_revoke(uuid), consent_revoke_all()
  TO myos_runtime;
