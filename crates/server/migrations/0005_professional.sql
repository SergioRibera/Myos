-- Professionals, organizations, client links, consent bound to links,
-- audited professional reads, client summaries, deliveries and shares.
--
-- Runtime policies (`TO myos_runtime`) let a caller reach their own rows.
-- Everything that crosses accounts runs in SECURITY DEFINER functions owned
-- by the migration role, which check the caller (`app.user_id`) themselves;
-- the owner-only policies below (`TO CURRENT_USER`) give those functions
-- the rows they need. Nothing but migrations and these functions runs as
-- the owner. Functions raise these SQLSTATEs, mapped to API errors:
-- MYNF0 not found, MYFB0 forbidden, MYCF0 conflict, MYIR0 invalid request,
-- MYIV0 invalid invitation, MYSL0 seat limit, MYCL0 client limit,
-- MYLI0 link inactive, MYNG0 no grant, MYSX0 share use limit.

CREATE TABLE professional (
  user_id      uuid        PRIMARY KEY REFERENCES account (user_id),
  display_name text        NOT NULL CHECK (length(display_name) BETWEEN 1 AND 80),
  kind         smallint    NOT NULL CHECK (kind BETWEEN 1 AND 3),
  created_at   timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE organization (
  id           uuid        PRIMARY KEY,
  name         text        NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
  seat_limit   integer     NOT NULL CHECK (seat_limit > 0),
  client_limit integer     NOT NULL CHECK (client_limit > 0),
  created_by   uuid        NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE org_site (
  id         uuid        PRIMARY KEY,
  org_id     uuid        NOT NULL REFERENCES organization (id),
  name       text        NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
  created_at timestamptz NOT NULL DEFAULT now(),
  deleted_at timestamptz
);
CREATE INDEX org_site_org ON org_site (org_id);

-- 1 owner, 2 admin, 3 trainer. A removed member keeps the row (rejoining
-- updates it).
CREATE TABLE org_member (
  org_id     uuid        NOT NULL REFERENCES organization (id),
  user_id    uuid        NOT NULL REFERENCES account (user_id),
  role       smallint    NOT NULL CHECK (role BETWEEN 1 AND 3),
  site_id    uuid        REFERENCES org_site (id),
  joined_at  timestamptz NOT NULL DEFAULT now(),
  removed_at timestamptz,
  PRIMARY KEY (org_id, user_id)
);
CREATE INDEX org_member_user ON org_member (user_id) WHERE removed_at IS NULL;

CREATE TABLE org_invite (
  id         uuid        PRIMARY KEY,
  org_id     uuid        NOT NULL REFERENCES organization (id),
  role       smallint    NOT NULL CHECK (role BETWEEN 2 AND 3),
  token_hash bytea       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
  created_by uuid        NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  expires_at timestamptz NOT NULL,
  max_uses   integer     NOT NULL CHECK (max_uses > 0),
  uses       integer     NOT NULL DEFAULT 0 CHECK (uses >= 0 AND uses <= max_uses),
  revoked_at timestamptz
);
CREATE INDEX org_invite_org ON org_invite (org_id);

CREATE TABLE client_link (
  id              uuid        PRIMARY KEY,
  client_id       uuid        NOT NULL,
  professional_id uuid        NOT NULL,
  org_id          uuid        REFERENCES organization (id),
  created_at      timestamptz NOT NULL DEFAULT now(),
  ended_at        timestamptz,
  ended_by        uuid,
  CHECK (client_id <> professional_id),
  CHECK ((ended_at IS NULL) = (ended_by IS NULL))
);
CREATE UNIQUE INDEX client_link_live ON client_link (client_id, professional_id)
  WHERE ended_at IS NULL;
CREATE INDEX client_link_professional ON client_link (professional_id) WHERE ended_at IS NULL;
CREATE INDEX client_link_org ON client_link (org_id) WHERE org_id IS NOT NULL;

-- A professional's invitation to a client: single use.
CREATE TABLE client_invite (
  id              uuid        PRIMARY KEY,
  professional_id uuid        NOT NULL REFERENCES professional (user_id),
  org_id          uuid        REFERENCES organization (id),
  token_hash      bytea       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
  categories      smallint[]  NOT NULL,
  cycle_access    smallint    CHECK (cycle_access BETWEEN 1 AND 2),
  created_at      timestamptz NOT NULL DEFAULT now(),
  expires_at      timestamptz NOT NULL,
  used_at         timestamptz,
  link_id         uuid        REFERENCES client_link (id),
  revoked_at      timestamptz,
  CHECK (cardinality(categories) BETWEEN 1 AND 5),
  CHECK (categories <@ ARRAY[1, 2, 3, 4, 5]::smallint[]),
  CHECK ((5 = ANY (categories)) = (cycle_access IS NOT NULL))
);
CREATE INDEX client_invite_professional ON client_invite (professional_id);

-- Grants belong to a link from now on.
ALTER TABLE consent_grant ADD COLUMN link_id uuid REFERENCES client_link (id);
CREATE INDEX consent_grant_link ON consent_grant (link_id);

CREATE OR REPLACE FUNCTION consent_grant_guard() RETURNS trigger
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
     OR NEW.link_id IS DISTINCT FROM OLD.link_id
     OR NEW.terms_version <> OLD.terms_version OR NEW.granted_at <> OLD.granted_at THEN
    RAISE EXCEPTION 'only the access level and the revocation of a grant change'
      USING ERRCODE = '42501';
  END IF;
  RETURN NEW;
END $$;

-- Every professional read of client data.
CREATE TABLE access_audit (
  id         bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  at         timestamptz NOT NULL DEFAULT now(),
  actor_id   uuid        NOT NULL,
  client_id  uuid        NOT NULL,
  categories smallint[]  NOT NULL,
  action     smallint    NOT NULL CHECK (action BETWEEN 1 AND 2),
  rows       integer     NOT NULL CHECK (rows >= 0)
);
CREATE INDEX access_audit_client ON access_audit (client_id, at);
CREATE INDEX access_audit_actor ON access_audit (actor_id, at);

-- The latest summary a client's device published.
CREATE TABLE client_summary (
  client_id         uuid        PRIMARY KEY REFERENCES account (user_id),
  last_session_day  integer     CHECK (last_session_day BETWEEN 0 AND 73000),
  week_adherence_bp integer     CHECK (week_adherence_bp BETWEEN 0 AND 10000),
  alert_kinds       smallint[]  NOT NULL,
  alert_values      bigint[]    NOT NULL,
  updated_at        timestamptz NOT NULL DEFAULT now(),
  CHECK (cardinality(alert_kinds) = cardinality(alert_values)),
  CHECK (cardinality(alert_kinds) <= 32)
);

-- Category whose grant shows an alert kind (`myos_api::summary`).
CREATE FUNCTION alert_category(kind smallint) RETURNS smallint
  LANGUAGE sql IMMUTABLE SET search_path = pg_catalog AS $$
    SELECT CASE kind WHEN 3 THEN 2::smallint WHEN 5 THEN 3::smallint ELSE 1::smallint END
  $$;

-- What a professional sends a client. 1 routine, 2 nutrition plan,
-- 3 periodization, 4 comment; state 1 pending, 2 accepted, 3 dismissed,
-- 4 withdrawn.
CREATE TABLE delivery (
  id              uuid        PRIMARY KEY,
  professional_id uuid        NOT NULL,
  client_id       uuid        NOT NULL,
  kind            smallint    NOT NULL CHECK (kind BETWEEN 1 AND 4),
  title           text        NOT NULL CHECK (length(title) BETWEEN 1 AND 120),
  content         bytea       NOT NULL CHECK (octet_length(content) BETWEEN 1 AND 262144),
  about_entity    smallint,
  about_id        uuid,
  state           smallint    NOT NULL DEFAULT 1 CHECK (state BETWEEN 1 AND 4),
  created_at      timestamptz NOT NULL DEFAULT now(),
  answered_at     timestamptz,
  CHECK ((about_entity IS NULL) = (about_id IS NULL)),
  CHECK ((state = 1) = (answered_at IS NULL))
);
CREATE INDEX delivery_client ON delivery (client_id, created_at);
CREATE INDEX delivery_professional ON delivery (professional_id, created_at);

-- Category a professional needs to send a delivery kind.
CREATE FUNCTION delivery_category(kind smallint) RETURNS smallint
  LANGUAGE sql IMMUTABLE SET search_path = pg_catalog AS $$
    SELECT CASE kind WHEN 2 THEN 3::smallint ELSE 1::smallint END
  $$;

-- Share links: the synced `routine_share` rows indexed by token hash (kept
-- by the push), use limits set by the owner, and who redeemed them.
CREATE TABLE share_index (
  token_hash bytea PRIMARY KEY CHECK (octet_length(token_hash) = 32),
  user_id    uuid  NOT NULL,
  share_id   uuid  NOT NULL,
  routine_id uuid  NOT NULL,
  UNIQUE (user_id, share_id)
);
CREATE TABLE share_use (
  share_id uuid    PRIMARY KEY,
  owner_id uuid    NOT NULL,
  max_uses integer CHECK (max_uses > 0)
);
CREATE TABLE share_redemption (
  share_id    uuid        NOT NULL,
  redeemer_id uuid        NOT NULL,
  at          timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (share_id, redeemer_id)
);
CREATE INDEX share_redemption_redeemer ON share_redemption (redeemer_id);

-- Dated entities (`myos_sync_wire::dating`, a test compares them): rows of
-- these are hidden before a grant's `data_from` when their day (or their
-- parent row's) is earlier or unknown.
CREATE TABLE entity_dating (
  entity        smallint PRIMARY KEY REFERENCES entity_category (entity),
  parent_entity smallint REFERENCES entity_category (entity)
);
INSERT INTO entity_dating (entity, parent_entity) VALUES
  (1, NULL),
  (2, NULL),
  (4, NULL),
  (8, 1),
  (9, NULL),
  (12, NULL),
  (13, 12),
  (18, NULL),
  (19, NULL),
  (20, NULL),
  (22, NULL),
  (23, 22),
  (25, NULL),
  (27, NULL),
  (28, NULL),
  (29, NULL),
  (30, NULL),
  (31, NULL),
  (33, NULL);

-- The caller's live organizations, at most `max_role` (1 owner, 2 admin,
-- 3 trainer).
CREATE FUNCTION caller_orgs(max_role smallint) RETURNS SETOF uuid
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    SELECT m.org_id FROM public.org_member m
    WHERE m.user_id = nullif(current_setting('app.user_id', true), '')::uuid
      AND m.removed_at IS NULL AND m.role <= max_role
  $$;

-- Row-level security of the new tables.
ALTER TABLE professional ENABLE ROW LEVEL SECURITY;
ALTER TABLE professional FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON professional TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY linked_read ON professional FOR SELECT TO myos_runtime
  USING (EXISTS (SELECT 1 FROM client_link l
                 WHERE l.professional_id = professional.user_id
                   AND l.client_id = nullif(current_setting('app.user_id', true), '')::uuid));
CREATE POLICY colleague_read ON professional FOR SELECT TO myos_runtime
  USING (EXISTS (SELECT 1 FROM org_member m
                 WHERE m.user_id = professional.user_id AND m.removed_at IS NULL
                   AND m.org_id IN (SELECT caller_orgs(3::smallint))));
CREATE POLICY definer ON professional TO CURRENT_USER USING (true) WITH CHECK (true);

ALTER TABLE organization ENABLE ROW LEVEL SECURITY;
ALTER TABLE organization FORCE ROW LEVEL SECURITY;
CREATE POLICY member_read ON organization FOR SELECT TO myos_runtime
  USING (id IN (SELECT caller_orgs(3::smallint)));
CREATE POLICY linked_read ON organization FOR SELECT TO myos_runtime
  USING (EXISTS (SELECT 1 FROM client_link l
                 WHERE l.org_id = organization.id
                   AND l.client_id = nullif(current_setting('app.user_id', true), '')::uuid));
CREATE POLICY admin_rename ON organization FOR UPDATE TO myos_runtime
  USING (id IN (SELECT caller_orgs(2::smallint)))
  WITH CHECK (id IN (SELECT caller_orgs(2::smallint)));
CREATE POLICY definer ON organization TO CURRENT_USER USING (true) WITH CHECK (true);

ALTER TABLE org_site ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_site FORCE ROW LEVEL SECURITY;
CREATE POLICY member_read ON org_site FOR SELECT TO myos_runtime
  USING (org_id IN (SELECT caller_orgs(3::smallint)));
CREATE POLICY admin_write ON org_site FOR INSERT TO myos_runtime
  WITH CHECK (org_id IN (SELECT caller_orgs(2::smallint)));
CREATE POLICY admin_update ON org_site FOR UPDATE TO myos_runtime
  USING (org_id IN (SELECT caller_orgs(2::smallint)))
  WITH CHECK (org_id IN (SELECT caller_orgs(2::smallint)));
CREATE POLICY definer ON org_site TO CURRENT_USER USING (true) WITH CHECK (true);

ALTER TABLE org_member ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_member FORCE ROW LEVEL SECURITY;
CREATE POLICY member_read ON org_member FOR SELECT TO myos_runtime
  USING (org_id IN (SELECT caller_orgs(3::smallint))
         OR user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer ON org_member TO CURRENT_USER USING (true) WITH CHECK (true);

ALTER TABLE org_invite ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_invite FORCE ROW LEVEL SECURITY;
-- Admins invite trainers; only owners invite admins. Owners and admins
-- read and revoke (the guard below lets only `revoked_at` change).
CREATE POLICY admin_read ON org_invite FOR SELECT TO myos_runtime
  USING (org_id IN (SELECT caller_orgs(2::smallint)));
CREATE POLICY admin_create ON org_invite FOR INSERT TO myos_runtime
  WITH CHECK (created_by = nullif(current_setting('app.user_id', true), '')::uuid
              AND uses = 0 AND revoked_at IS NULL
              AND ((role = 3 AND org_id IN (SELECT caller_orgs(2::smallint)))
                OR (role = 2 AND org_id IN (SELECT caller_orgs(1::smallint)))));
CREATE POLICY admin_revoke ON org_invite FOR UPDATE TO myos_runtime
  USING (org_id IN (SELECT caller_orgs(2::smallint)))
  WITH CHECK (org_id IN (SELECT caller_orgs(2::smallint)));

-- An invitation changes only by its use count and its revocation.
CREATE FUNCTION org_invite_guard() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  IF NEW.id <> OLD.id OR NEW.org_id <> OLD.org_id OR NEW.role <> OLD.role
     OR NEW.token_hash <> OLD.token_hash OR NEW.created_by <> OLD.created_by
     OR NEW.created_at <> OLD.created_at OR NEW.expires_at <> OLD.expires_at
     OR NEW.max_uses <> OLD.max_uses OR NEW.uses < OLD.uses
     OR (OLD.revoked_at IS NOT NULL AND NEW.revoked_at IS DISTINCT FROM OLD.revoked_at) THEN
    RAISE EXCEPTION 'only the use count and the revocation of an invitation change'
      USING ERRCODE = 'MYFB0';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER org_invite_guard BEFORE UPDATE ON org_invite
  FOR EACH ROW EXECUTE FUNCTION org_invite_guard();
CREATE POLICY definer ON org_invite TO CURRENT_USER USING (true) WITH CHECK (true);

ALTER TABLE client_link ENABLE ROW LEVEL SECURITY;
ALTER TABLE client_link FORCE ROW LEVEL SECURITY;
CREATE POLICY party_read ON client_link FOR SELECT TO myos_runtime
  USING (client_id = nullif(current_setting('app.user_id', true), '')::uuid
         OR professional_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer ON client_link TO CURRENT_USER USING (true) WITH CHECK (true);

ALTER TABLE client_invite ENABLE ROW LEVEL SECURITY;
ALTER TABLE client_invite FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON client_invite TO myos_runtime
  USING (professional_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
              AND (org_id IS NULL OR org_id IN (SELECT caller_orgs(3::smallint))));
CREATE POLICY definer ON client_invite TO CURRENT_USER USING (true) WITH CHECK (true);

ALTER TABLE access_audit ENABLE ROW LEVEL SECURITY;
ALTER TABLE access_audit FORCE ROW LEVEL SECURITY;
CREATE POLICY party_read ON access_audit FOR SELECT TO myos_runtime
  USING (client_id = nullif(current_setting('app.user_id', true), '')::uuid
         OR actor_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer_append ON access_audit FOR INSERT TO CURRENT_USER
  WITH CHECK (actor_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer_read ON access_audit FOR SELECT TO CURRENT_USER
  USING (actor_id = nullif(current_setting('app.user_id', true), '')::uuid);

ALTER TABLE client_summary ENABLE ROW LEVEL SECURITY;
ALTER TABLE client_summary FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON client_summary TO myos_runtime
  USING (client_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (client_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer ON client_summary FOR SELECT TO CURRENT_USER USING (true);

-- A live grant of `professional` from `client` on `category`, on a live
-- link.
CREATE FUNCTION grant_live(g consent_grant) RETURNS boolean
  LANGUAGE sql STABLE SET search_path = pg_catalog, public AS $$
    SELECT g.revoked_at IS NULL AND (g.expires_at IS NULL OR g.expires_at > now())
      AND EXISTS (SELECT 1 FROM public.client_link l
                  WHERE l.id = g.link_id AND l.ended_at IS NULL)
  $$;

ALTER TABLE delivery ENABLE ROW LEVEL SECURITY;
ALTER TABLE delivery FORCE ROW LEVEL SECURITY;
CREATE POLICY professional_send ON delivery FOR INSERT TO myos_runtime
  WITH CHECK (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
              AND state = 1
              AND EXISTS (SELECT 1 FROM consent_grant g
                          WHERE g.client_id = delivery.client_id
                            AND g.professional_id = delivery.professional_id
                            AND g.category = delivery_category(delivery.kind)
                            AND grant_live(g)));
CREATE POLICY party_read ON delivery FOR SELECT TO myos_runtime
  USING (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
         OR client_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY party_answer ON delivery FOR UPDATE TO myos_runtime
  USING (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
         OR client_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
              OR client_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY own_erase ON delivery FOR DELETE TO myos_runtime
  USING (professional_id = nullif(current_setting('app.user_id', true), '')::uuid
         OR client_id = nullif(current_setting('app.user_id', true), '')::uuid);

-- Deliveries change only by being answered once (state and time).
CREATE FUNCTION delivery_guard() RETURNS trigger
  LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
  IF OLD.state <> 1 OR NEW.state = 1 OR NEW.id <> OLD.id
     OR NEW.professional_id <> OLD.professional_id OR NEW.client_id <> OLD.client_id
     OR NEW.kind <> OLD.kind OR NEW.title <> OLD.title OR NEW.content <> OLD.content
     OR NEW.about_entity IS DISTINCT FROM OLD.about_entity
     OR NEW.about_id IS DISTINCT FROM OLD.about_id OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a delivery is answered once' USING ERRCODE = 'MYCF0';
  END IF;
  IF NEW.state = 4 AND OLD.professional_id <> nullif(current_setting('app.user_id', true), '')::uuid
     OR NEW.state IN (2, 3) AND OLD.client_id <> nullif(current_setting('app.user_id', true), '')::uuid THEN
    RAISE EXCEPTION 'not the party who answers this way' USING ERRCODE = 'MYFB0';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER delivery_guard BEFORE UPDATE ON delivery
  FOR EACH ROW EXECUTE FUNCTION delivery_guard();

ALTER TABLE share_index ENABLE ROW LEVEL SECURITY;
ALTER TABLE share_index FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON share_index TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer ON share_index FOR SELECT TO CURRENT_USER USING (true);

ALTER TABLE share_use ENABLE ROW LEVEL SECURITY;
ALTER TABLE share_use FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON share_use TO myos_runtime
  USING (owner_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (owner_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer ON share_use FOR SELECT TO CURRENT_USER USING (true);

ALTER TABLE share_redemption ENABLE ROW LEVEL SECURITY;
ALTER TABLE share_redemption FORCE ROW LEVEL SECURITY;
CREATE POLICY own_read ON share_redemption FOR SELECT TO myos_runtime
  USING (redeemer_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY own_erase ON share_redemption FOR DELETE TO myos_runtime
  USING (redeemer_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY definer ON share_redemption TO CURRENT_USER USING (true) WITH CHECK (true);

-- Consent functions run as the owner: they may update any grant (they
-- filter by caller themselves; the guard trigger still applies) and append
-- history for expiry and organization removals.
CREATE POLICY definer_update ON consent_grant FOR UPDATE TO CURRENT_USER
  USING (true) WITH CHECK (true);
CREATE POLICY definer_read ON consent_grant FOR SELECT TO CURRENT_USER USING (true);
CREATE POLICY definer_append ON consent_event FOR INSERT TO CURRENT_USER WITH CHECK (true);

-- A professional's reads of client rows (through `pro_client_rows` only):
-- the row's category must be under a live grant of the caller.
CREATE POLICY professional_read ON sync_row FOR SELECT TO CURRENT_USER
  USING (EXISTS (SELECT 1 FROM consent_grant g
                 JOIN entity_category ec ON ec.category = g.category
                 WHERE g.client_id = sync_row.user_id
                   AND g.professional_id = nullif(current_setting('app.user_id', true), '')::uuid
                   AND ec.entity = sync_row.entity
                   AND grant_live(g)
                   AND entity_readable(sync_row.entity, g.category, g.access)));
-- A share's routine rows (through `share_resolve` only).
CREATE POLICY share_read ON sync_row FOR SELECT TO CURRENT_USER
  USING (user_id = nullif(current_setting('app.share_owner', true), '')::uuid
         AND entity IN (14, 15, 32));

-- Grants now name their link; the caller must be the link's client.
DROP FUNCTION consent_grant_create(uuid, smallint, smallint, date, timestamptz, integer);
CREATE FUNCTION consent_grant_create(
  p_link uuid, p_category smallint, p_access smallint, p_data_from date,
  p_expires_at timestamptz, p_terms integer
) RETURNS uuid
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_link public.client_link;
  v_id uuid := gen_random_uuid();
BEGIN
  SELECT * INTO v_link FROM public.client_link l WHERE l.id = p_link AND l.client_id = v_caller;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no link of the caller' USING ERRCODE = 'MYNF0';
  END IF;
  IF v_link.ended_at IS NOT NULL THEN
    RAISE EXCEPTION 'link ended' USING ERRCODE = 'MYLI0';
  END IF;
  IF p_expires_at IS NOT NULL AND p_expires_at <= now() THEN
    RAISE EXCEPTION 'expiry in the past' USING ERRCODE = 'MYIR0';
  END IF;
  INSERT INTO public.consent_grant
    (id, client_id, professional_id, org_id, link_id, category, access, data_from,
     expires_at, terms_version)
  VALUES (v_id, v_caller, v_link.professional_id, v_link.org_id, v_link.id, p_category,
          p_access, p_data_from, p_expires_at, p_terms);
  INSERT INTO public.consent_event (grant_id, client_id, kind, access, actor_id)
  VALUES (v_id, v_caller, 1, p_access, v_caller);
  RETURN v_id;
END $$;

-- End a live link and revoke its live grants; `p_actor` is recorded.
CREATE FUNCTION link_end_as(p_link uuid, p_actor uuid) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
BEGIN
  UPDATE public.client_link SET ended_at = now(), ended_by = p_actor
  WHERE id = p_link AND ended_at IS NULL;
  WITH revoked AS (
    UPDATE public.consent_grant g SET revoked_at = now()
    WHERE g.link_id = p_link AND g.revoked_at IS NULL
    RETURNING g.id, g.client_id
  )
  INSERT INTO public.consent_event (grant_id, client_id, kind, access, actor_id)
  SELECT id, client_id, 3, NULL, p_actor FROM revoked;
END $$;
REVOKE ALL ON FUNCTION link_end_as(uuid, uuid) FROM PUBLIC;

-- The client or the professional of a link ends it.
CREATE FUNCTION link_end(p_link uuid) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
BEGIN
  PERFORM 1 FROM public.client_link l
  WHERE l.id = p_link AND l.ended_at IS NULL
    AND (l.client_id = v_caller OR l.professional_id = v_caller);
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no live link of the caller' USING ERRCODE = 'MYNF0';
  END IF;
  PERFORM public.link_end_as(p_link, v_caller);
END $$;

-- Every live grant and link the caller gave or holds ends (account
-- deletion).
CREATE OR REPLACE FUNCTION consent_revoke_all() RETURNS integer
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_link uuid;
  v_ended integer;
BEGIN
  FOR v_link IN SELECT l.id FROM public.client_link l
                WHERE l.ended_at IS NULL
                  AND (l.client_id = v_caller OR l.professional_id = v_caller) LOOP
    PERFORM public.link_end_as(v_link, v_caller);
  END LOOP;
  WITH revoked AS (
    UPDATE public.consent_grant g SET revoked_at = now()
    WHERE g.revoked_at IS NULL AND (g.client_id = v_caller OR g.professional_id = v_caller)
    RETURNING g.id, g.client_id
  ), logged AS (
    INSERT INTO public.consent_event (grant_id, client_id, kind, access, actor_id)
    SELECT id, client_id, 3, NULL, v_caller FROM revoked
    RETURNING 1
  )
  SELECT count(*) INTO v_ended FROM logged;
  UPDATE public.org_member SET removed_at = now()
  WHERE user_id = v_caller AND removed_at IS NULL;
  UPDATE public.org_invite SET revoked_at = now()
  WHERE created_by = v_caller AND revoked_at IS NULL;
  UPDATE public.client_invite SET revoked_at = now()
  WHERE professional_id = v_caller AND used_at IS NULL AND revoked_at IS NULL;
  RETURN v_ended;
END $$;

-- Grants past their expiry are closed and logged (job).
CREATE FUNCTION consent_expire_due() RETURNS integer
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_ended integer;
BEGIN
  WITH expired AS (
    UPDATE public.consent_grant g SET revoked_at = greatest(g.expires_at, g.granted_at)
    WHERE g.revoked_at IS NULL AND g.expires_at <= now()
    RETURNING g.id, g.client_id
  ), logged AS (
    INSERT INTO public.consent_event (grant_id, client_id, kind, access, actor_id)
    SELECT id, client_id, 4, NULL, client_id FROM expired
    RETURNING 1
  )
  SELECT count(*) INTO v_ended FROM logged;
  RETURN v_ended;
END $$;

-- The caller creates an organization and becomes its owner.
CREATE FUNCTION org_create(p_name text, p_seats integer, p_clients integer) RETURNS uuid
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_id uuid := gen_random_uuid();
BEGIN
  PERFORM 1 FROM public.professional p WHERE p.user_id = v_caller;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'professional profile first' USING ERRCODE = 'MYFB0';
  END IF;
  INSERT INTO public.organization (id, name, seat_limit, client_limit, created_by)
  VALUES (v_id, p_name, p_seats, p_clients, v_caller);
  INSERT INTO public.org_member (org_id, user_id, role) VALUES (v_id, v_caller, 1);
  RETURN v_id;
END $$;

-- Members and live client links of an organization.
CREATE FUNCTION org_usage(p_org uuid, OUT seats integer, OUT clients integer)
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    SELECT (SELECT count(*)::integer FROM public.org_member m
            WHERE m.org_id = p_org AND m.removed_at IS NULL),
           (SELECT count(*)::integer FROM public.client_link l
            WHERE l.org_id = p_org AND l.ended_at IS NULL)
  $$;

-- The caller accepts an organization invitation.
CREATE FUNCTION org_invite_accept(p_hash bytea) RETURNS uuid
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_invite public.org_invite;
  v_org public.organization;
  v_creator smallint;
  v_removed_at timestamptz;
BEGIN
  SELECT * INTO v_invite FROM public.org_invite i WHERE i.token_hash = p_hash FOR UPDATE;
  IF NOT FOUND OR v_invite.revoked_at IS NOT NULL OR v_invite.expires_at <= now()
     OR v_invite.uses >= v_invite.max_uses THEN
    RAISE EXCEPTION 'invitation not valid' USING ERRCODE = 'MYIV0';
  END IF;
  PERFORM 1 FROM public.professional p WHERE p.user_id = v_caller;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'professional profile first' USING ERRCODE = 'MYFB0';
  END IF;
  -- The creator must still be a member allowed to grant the role: owners
  -- invite admins, owners and admins invite trainers.
  SELECT m.role INTO v_creator FROM public.org_member m
  WHERE m.org_id = v_invite.org_id AND m.user_id = v_invite.created_by AND m.removed_at IS NULL;
  IF NOT FOUND OR (v_invite.role = 2 AND v_creator <> 1) OR (v_invite.role = 3 AND v_creator > 2) THEN
    RAISE EXCEPTION 'invitation not valid' USING ERRCODE = 'MYIV0';
  END IF;
  SELECT m.removed_at INTO v_removed_at FROM public.org_member m
  WHERE m.org_id = v_invite.org_id AND m.user_id = v_caller;
  IF FOUND AND v_removed_at IS NULL THEN
    RAISE EXCEPTION 'already a member' USING ERRCODE = 'MYCF0';
  END IF;
  -- A removed member rejoins only through an invitation made after the
  -- removal.
  IF FOUND AND v_invite.created_at <= v_removed_at THEN
    RAISE EXCEPTION 'invitation not valid' USING ERRCODE = 'MYIV0';
  END IF;
  SELECT * INTO v_org FROM public.organization o WHERE o.id = v_invite.org_id FOR UPDATE;
  IF (SELECT seats FROM public.org_usage(v_org.id)) >= v_org.seat_limit THEN
    RAISE EXCEPTION 'no free seat' USING ERRCODE = 'MYSL0';
  END IF;
  INSERT INTO public.org_member (org_id, user_id, role)
  VALUES (v_invite.org_id, v_caller, v_invite.role)
  ON CONFLICT (org_id, user_id) DO UPDATE
    SET role = excluded.role, site_id = NULL, joined_at = now(), removed_at = NULL;
  UPDATE public.org_invite SET uses = uses + 1 WHERE id = v_invite.id;
  RETURN v_invite.org_id;
END $$;

-- Rank of the caller in `p_org` (1 owner .. 3 trainer), or an error.
CREATE FUNCTION org_caller_role(p_org uuid) RETURNS smallint
  LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_role smallint;
BEGIN
  SELECT m.role INTO v_role FROM public.org_member m
  WHERE m.org_id = p_org AND m.user_id = public.consent_caller() AND m.removed_at IS NULL;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'not a member' USING ERRCODE = 'MYNF0';
  END IF;
  RETURN v_role;
END $$;

-- An owner or admin closes a site; its members stay, without a site.
CREATE FUNCTION org_site_delete(p_org uuid, p_site uuid) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
BEGIN
  IF public.org_caller_role(p_org) > 2 THEN
    RAISE EXCEPTION 'owners and admins only' USING ERRCODE = 'MYFB0';
  END IF;
  UPDATE public.org_site SET deleted_at = now()
  WHERE id = p_site AND org_id = p_org AND deleted_at IS NULL;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'no such site' USING ERRCODE = 'MYNF0';
  END IF;
  UPDATE public.org_member SET site_id = NULL WHERE org_id = p_org AND site_id = p_site;
END $$;

-- An owner or admin changes a member's role and site. Only the owner
-- manages admins; nobody becomes or stops being the owner this way.
CREATE FUNCTION org_member_update(p_org uuid, p_member uuid, p_role smallint, p_site uuid)
  RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_role smallint := public.org_caller_role(p_org);
  v_target smallint;
BEGIN
  SELECT m.role INTO v_target FROM public.org_member m
  WHERE m.org_id = p_org AND m.user_id = p_member AND m.removed_at IS NULL FOR UPDATE;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'not a member' USING ERRCODE = 'MYNF0';
  END IF;
  IF v_role > 2 OR p_role = 1 OR v_target = 1
     OR (v_role = 2 AND (v_target = 2 OR p_role = 2)) THEN
    RAISE EXCEPTION 'role change not allowed' USING ERRCODE = 'MYFB0';
  END IF;
  IF p_site IS NOT NULL THEN
    PERFORM 1 FROM public.org_site s
    WHERE s.id = p_site AND s.org_id = p_org AND s.deleted_at IS NULL;
    IF NOT FOUND THEN
      RAISE EXCEPTION 'no such site' USING ERRCODE = 'MYNF0';
    END IF;
  END IF;
  UPDATE public.org_member SET role = p_role, site_id = p_site
  WHERE org_id = p_org AND user_id = p_member;
  -- Invitations the member may no longer give stop working.
  UPDATE public.org_invite SET revoked_at = now()
  WHERE org_id = p_org AND created_by = p_member AND revoked_at IS NULL
    AND (p_role = 3 OR role = 2);
END $$;

-- A member leaves, or an owner / admin removes one (admins remove only
-- trainers; the owner never leaves). The member's client links through the
-- organization end with their grants.
CREATE FUNCTION org_member_remove(p_org uuid, p_member uuid) RETURNS void
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_role smallint := public.org_caller_role(p_org);
  v_target smallint;
  v_link uuid;
BEGIN
  SELECT m.role INTO v_target FROM public.org_member m
  WHERE m.org_id = p_org AND m.user_id = p_member AND m.removed_at IS NULL FOR UPDATE;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'not a member' USING ERRCODE = 'MYNF0';
  END IF;
  IF v_target = 1 OR (p_member <> v_caller AND (v_role > 2 OR (v_role = 2 AND v_target <> 3))) THEN
    RAISE EXCEPTION 'removal not allowed' USING ERRCODE = 'MYFB0';
  END IF;
  UPDATE public.org_member SET removed_at = now()
  WHERE org_id = p_org AND user_id = p_member;
  UPDATE public.org_invite SET revoked_at = now()
  WHERE org_id = p_org AND created_by = p_member AND revoked_at IS NULL;
  UPDATE public.client_invite SET revoked_at = now()
  WHERE org_id = p_org AND professional_id = p_member AND used_at IS NULL
    AND revoked_at IS NULL;
  FOR v_link IN SELECT l.id FROM public.client_link l
                WHERE l.org_id = p_org AND l.professional_id = p_member
                  AND l.ended_at IS NULL LOOP
    PERFORM public.link_end_as(v_link, v_caller);
  END LOOP;
END $$;

-- What a client sees of an invitation before accepting.
CREATE FUNCTION client_invite_preview(p_hash bytea)
  RETURNS TABLE (professional_id uuid, display_name text, kind smallint, org_name text,
                 categories smallint[], cycle_access smallint, expires_at timestamptz)
  LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_column
BEGIN
  PERFORM public.consent_caller();
  RETURN QUERY
    SELECT i.professional_id, p.display_name, p.kind, o.name, i.categories, i.cycle_access,
           i.expires_at
    FROM public.client_invite i
    JOIN public.professional p ON p.user_id = i.professional_id
    LEFT JOIN public.organization o ON o.id = i.org_id
    WHERE i.token_hash = p_hash AND i.used_at IS NULL AND i.revoked_at IS NULL
      AND i.expires_at > now();
  IF NOT FOUND THEN
    RAISE EXCEPTION 'invitation not valid' USING ERRCODE = 'MYIV0';
  END IF;
END $$;

-- The caller accepts a client invitation: a live link starts (grants
-- follow through `consent_grant_create`).
CREATE FUNCTION client_invite_accept(p_hash bytea) RETURNS uuid
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_invite public.client_invite;
  v_org public.organization;
  v_link uuid := gen_random_uuid();
BEGIN
  SELECT * INTO v_invite FROM public.client_invite i WHERE i.token_hash = p_hash FOR UPDATE;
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

-- Live grant categories of the caller (a professional) over `p_client`.
CREATE FUNCTION professional_categories(p_client uuid) RETURNS smallint[]
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    SELECT array_agg(DISTINCT g.category ORDER BY g.category) FROM public.consent_grant g
    WHERE g.client_id = p_client
      AND g.professional_id = nullif(current_setting('app.user_id', true), '')::uuid
      AND public.grant_live(g)
  $$;

-- A page of a client's rows the caller (a professional) may read: live
-- grants on live links, readable entities, no tombstones, nothing dated
-- before the grant's `data_from`. Each call is audited.
CREATE FUNCTION pro_client_rows(p_client uuid, p_after bigint, p_limit integer, p_bytes bigint)
  RETURNS TABLE (entity smallint, row_id uuid, op smallint, hlc bigint, node bigint,
                 rev bigint, payload_ver smallint, payload bytea)
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_column
DECLARE
  v_caller uuid := public.consent_caller();
  v_categories smallint[] := public.professional_categories(p_client);
  v_rows integer;
BEGIN
  IF v_categories IS NULL THEN
    RAISE EXCEPTION 'no live grant' USING ERRCODE = 'MYNG0';
  END IF;
  RETURN QUERY
    SELECT page.entity, page.row_id, page.op, page.hlc, page.node, page.rev,
           page.payload_ver, page.payload
    FROM (
      SELECT picked.*, sum(octet_length(picked.payload)) OVER (ORDER BY picked.rev) AS running
      FROM (
        SELECT r.entity, r.row_id, r.op, r.hlc, r.node, r.rev, r.payload_ver, r.payload
        FROM public.sync_row r
        JOIN public.entity_category ec ON ec.entity = r.entity
        JOIN public.consent_grant g
          ON g.client_id = r.user_id AND g.professional_id = v_caller
         AND g.category = ec.category AND public.grant_live(g)
        LEFT JOIN public.entity_dating d ON d.entity = r.entity
        LEFT JOIN public.sync_row p
          ON d.parent_entity IS NOT NULL AND p.user_id = r.user_id
         AND p.entity = d.parent_entity AND p.row_id = r.parent_id
        WHERE r.user_id = p_client AND r.rev > p_after AND NOT r.deleted
          AND public.entity_readable(r.entity, g.category, g.access)
          AND (g.data_from IS NULL OR d.entity IS NULL
               OR coalesce(r.day, p.day) >= (g.data_from - date '1970-01-01'))
        ORDER BY r.rev
        LIMIT p_limit
      ) picked
    ) page
    WHERE page.running - octet_length(page.payload) < p_bytes
    ORDER BY page.rev;
  GET DIAGNOSTICS v_rows = ROW_COUNT;
  INSERT INTO public.access_audit (actor_id, client_id, categories, action, rows)
  VALUES (v_caller, p_client, v_categories, 1, v_rows);
END $$;

-- Summaries of every client the caller holds a live grant from, cut to
-- what the grants cover. Each client returned is audited.
CREATE FUNCTION pro_client_summaries(p_client uuid)
  RETURNS TABLE (client_id uuid, last_session_day integer, week_adherence_bp integer,
                 alert_kinds smallint[], alert_values bigint[], updated_at timestamptz)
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
    ELSE
      last_session_day := NULL;
      week_adherence_bp := NULL;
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

-- Aggregates of an organization for its owner and admins: counts only.
CREATE FUNCTION org_metrics(p_org uuid)
  RETURNS TABLE (members integer, clients integer, active_7d integer, active_30d integer,
                 mean_adherence_bp integer, retention_bp integer)
  LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_column
DECLARE
  v_today integer := (current_date - date '1970-01-01');
BEGIN
  IF public.org_caller_role(p_org) > 2 THEN
    RAISE EXCEPTION 'owners and admins only' USING ERRCODE = 'MYFB0';
  END IF;
  RETURN QUERY
    WITH live AS (
      SELECT l.client_id, l.professional_id FROM public.client_link l
      WHERE l.org_id = p_org AND l.ended_at IS NULL
    ), training AS (
      -- Only summaries a professional of the organization may see.
      SELECT DISTINCT s.client_id, s.last_session_day, s.week_adherence_bp
      FROM live
      JOIN public.client_summary s ON s.client_id = live.client_id
      JOIN public.consent_grant g
        ON g.client_id = live.client_id AND g.professional_id = live.professional_id
       AND g.category = 1 AND public.grant_live(g)
    ), cohort AS (
      SELECT l.ended_at IS NULL AS kept FROM public.client_link l
      WHERE l.org_id = p_org
        AND l.created_at BETWEEN now() - interval '90 days' AND now() - interval '30 days'
    )
    SELECT (SELECT seats FROM public.org_usage(p_org)),
           (SELECT count(DISTINCT client_id)::integer FROM live),
           (SELECT count(*)::integer FROM training WHERE last_session_day >= v_today - 7),
           (SELECT count(*)::integer FROM training WHERE last_session_day >= v_today - 30),
           (SELECT avg(week_adherence_bp)::integer FROM training),
           (SELECT CASE WHEN count(*) = 0 THEN NULL
                        ELSE (10000 * count(*) FILTER (WHERE kept) / count(*))::integer END
            FROM cohort);
END $$;

-- A share link's rows, by the hash of its token: the share, its routine
-- and the routine's versions (the caller decodes them).
CREATE FUNCTION share_resolve(p_hash bytea)
  RETURNS TABLE (owner_id uuid, entity smallint, row_id uuid, op smallint, payload bytea)
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_column
DECLARE
  v_found public.share_index;
BEGIN
  SELECT * INTO v_found FROM public.share_index s WHERE s.token_hash = p_hash;
  IF NOT FOUND THEN
    RETURN;
  END IF;
  PERFORM set_config('app.share_owner', v_found.user_id::text, true);
  RETURN QUERY
    SELECT r.user_id, r.entity, r.row_id, r.op, r.payload FROM public.sync_row r
    WHERE r.user_id = v_found.user_id
      AND ((r.entity = 32 AND r.row_id = v_found.share_id)
        OR (r.entity = 14 AND r.row_id = v_found.routine_id)
        OR (r.entity = 15 AND r.parent_id = v_found.routine_id));
  PERFORM set_config('app.share_owner', '', true);
END $$;

-- The caller redeems a share: one use per account, within the owner's
-- limit. Returns false when the limit is reached.
CREATE FUNCTION share_redeem(p_share uuid, p_owner uuid) RETURNS boolean
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
DECLARE
  v_caller uuid := public.consent_caller();
  v_max integer;
BEGIN
  PERFORM 1 FROM public.share_redemption s WHERE s.share_id = p_share AND s.redeemer_id = v_caller;
  IF FOUND OR v_caller = p_owner THEN
    RETURN true;
  END IF;
  -- Serialise redemptions of one share so the limit holds.
  PERFORM pg_advisory_xact_lock(hashtextextended(p_share::text, 7421));
  SELECT u.max_uses INTO v_max FROM public.share_use u WHERE u.share_id = p_share AND u.owner_id = p_owner;
  IF v_max IS NOT NULL AND
     (SELECT count(*) FROM public.share_redemption s WHERE s.share_id = p_share) >= v_max THEN
    RETURN false;
  END IF;
  INSERT INTO public.share_redemption (share_id, redeemer_id) VALUES (p_share, v_caller);
  RETURN true;
END $$;

-- Redemptions of the caller's share.
CREATE FUNCTION share_uses(p_share uuid) RETURNS integer
  LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, public AS $$
    SELECT count(*)::integer FROM public.share_redemption r
    WHERE r.share_id = p_share AND EXISTS (
      SELECT 1 FROM public.share_index i
      WHERE i.share_id = p_share
        AND i.user_id = nullif(current_setting('app.user_id', true), '')::uuid)
  $$;

REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC;
GRANT EXECUTE ON FUNCTION
  consent_grant_create(uuid, smallint, smallint, date, timestamptz, integer),
  consent_grant_set_access(uuid, smallint), consent_grant_revoke(uuid), consent_revoke_all(),
  consent_expire_due(), entity_readable(smallint, smallint, smallint),
  caller_orgs(smallint), grant_live(consent_grant), alert_category(smallint),
  delivery_category(smallint), link_end(uuid), org_create(text, integer, integer),
  org_usage(uuid), org_invite_accept(bytea), org_caller_role(uuid),
  org_member_update(uuid, uuid, smallint, uuid), org_member_remove(uuid, uuid),
  org_site_delete(uuid, uuid),
  client_invite_preview(bytea), client_invite_accept(bytea), professional_categories(uuid),
  pro_client_rows(uuid, bigint, integer, bigint), pro_client_summaries(uuid),
  org_metrics(uuid), share_resolve(bytea), share_redeem(uuid, uuid), share_uses(uuid),
  epoch_ms(timestamptz)
  TO myos_runtime;

GRANT SELECT ON entity_dating TO myos_runtime;
GRANT SELECT, INSERT, UPDATE, DELETE
  ON professional, organization, org_site, org_member, org_invite, client_link,
     client_invite, access_audit, client_summary, delivery, share_index, share_use,
     share_redemption
  TO myos_runtime;
