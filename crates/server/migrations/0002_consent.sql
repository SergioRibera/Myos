-- Data categories and consent. Categories group synced entities for
-- consent, export and deletion; the table mirrors
-- `myos_sync_wire::category` (a test compares them). Consent is a server
-- command, never a synced row: the client grants and revokes, every change
-- is logged in `consent_event`.

CREATE TABLE data_category (
  code          smallint PRIMARY KEY,
  name          text     NOT NULL UNIQUE,
  shareable     boolean  NOT NULL,      -- may be granted at all
  in_full_grant boolean  NOT NULL       -- part of "share everything"
);
INSERT INTO data_category (code, name, shareable, in_full_grant) VALUES
  (1, 'training',  true,  true),
  (2, 'body',      true,  true),
  (3, 'diet',      true,  true),
  (4, 'wellbeing', true,  true),
  (5, 'cycle',     true,  false),
  (6, 'settings',  false, false),
  (7, 'practice',  false, false);

CREATE TABLE entity_category (
  entity   smallint PRIMARY KEY,
  category smallint NOT NULL REFERENCES data_category (code)
);
INSERT INTO entity_category (entity, category) VALUES
  (1, 1),
  (2, 1),
  (3, 2),
  (4, 1),
  (5, 6),
  (6, 1),
  (7, 1),
  (8, 1),
  (9, 2),
  (10, 3),
  (11, 3),
  (12, 3),
  (13, 3),
  (14, 1),
  (15, 1),
  (16, 3),
  (17, 3),
  (18, 1),
  (19, 1),
  (20, 1),
  (21, 1),
  (22, 1),
  (23, 1),
  (24, 1),
  (25, 4),
  (26, 5),
  (27, 5),
  (28, 5),
  (29, 5),
  (30, 5),
  (31, 2),
  (32, 1),
  (33, 1),
  (34, 7);

-- One live grant per client, professional and category. `access` exists
-- only on cycle grants: 1 limited (`cycle_status` only), 2 full.
CREATE TABLE consent_grant (
  id              uuid        PRIMARY KEY,
  client_id       uuid        NOT NULL,
  professional_id uuid        NOT NULL,
  org_id          uuid,
  category        smallint    NOT NULL REFERENCES data_category (code),
  access          smallint,
  data_from       date,                       -- rows before it stay hidden
  expires_at      timestamptz,
  terms_version   integer     NOT NULL CHECK (terms_version > 0),
  granted_at      timestamptz NOT NULL DEFAULT now(),
  revoked_at      timestamptz,
  CHECK (client_id <> professional_id),
  CHECK (category NOT IN (6, 7)),
  CHECK ((category = 5) = (access IS NOT NULL)),
  CHECK (access IS NULL OR access BETWEEN 1 AND 2),
  CHECK (revoked_at IS NULL OR revoked_at >= granted_at)
);
CREATE UNIQUE INDEX consent_grant_live ON consent_grant (client_id, professional_id, category)
  WHERE revoked_at IS NULL;
CREATE INDEX consent_grant_professional ON consent_grant (professional_id)
  WHERE revoked_at IS NULL;

-- Append-only history: 1 granted, 2 access changed, 3 revoked, 4 expired.
CREATE TABLE consent_event (
  id         bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  grant_id   uuid        NOT NULL REFERENCES consent_grant (id),
  client_id  uuid        NOT NULL,
  kind       smallint    NOT NULL CHECK (kind BETWEEN 1 AND 4),
  access     smallint    CHECK (access IS NULL OR access BETWEEN 1 AND 2),
  actor_id   uuid        NOT NULL,
  at         timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX consent_event_grant ON consent_event (grant_id, at);

-- Whether a grant of `category` with `access` lets a professional read
-- `entity`: mirrors `myos_sync_wire::category::readable`.
CREATE FUNCTION entity_readable(entity smallint, category smallint, access smallint)
  RETURNS boolean LANGUAGE sql STABLE SET search_path = pg_catalog, public AS $$
    SELECT EXISTS (
      SELECT 1 FROM public.entity_category e JOIN public.data_category c ON c.code = e.category
      WHERE e.entity = $1 AND e.category = $2 AND c.shareable
        AND ($2 <> 5 OR $3 = 2 OR ($3 = 1 AND $1 = 30)))
  $$;

-- Grants are visible to the client who gave them and to the professional
-- who holds them; only the client writes them (revocation is an update).
ALTER TABLE consent_grant ENABLE ROW LEVEL SECURITY;
ALTER TABLE consent_grant FORCE ROW LEVEL SECURITY;
CREATE POLICY client ON consent_grant
  USING (client_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (client_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY professional_read ON consent_grant FOR SELECT
  USING (professional_id = nullif(current_setting('app.user_id', true), '')::uuid);

ALTER TABLE consent_event ENABLE ROW LEVEL SECURITY;
ALTER TABLE consent_event FORCE ROW LEVEL SECURITY;
CREATE POLICY client_read ON consent_event FOR SELECT
  USING (client_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY client_append ON consent_event FOR INSERT
  WITH CHECK (client_id = nullif(current_setting('app.user_id', true), '')::uuid);
