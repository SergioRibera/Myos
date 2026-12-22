-- Accounts, identities, sign-in material and sessions.
--
-- Secrets are stored only as hashes: SHA-256 of random tokens (access,
-- refresh, nonces), HMAC with a server key of e-mail addresses and of
-- one-time codes. Rows are reached in two ways: by their owner
-- (`app.user_id`), or by the sign-in code (`app.scope = 'auth'`), which looks
-- secrets up before anyone is authenticated. Jobs use `app.maintenance`.

-- Unix milliseconds of an instant (API answers carry `*_ms`).
CREATE FUNCTION epoch_ms(t timestamptz) RETURNS bigint
  LANGUAGE sql IMMUTABLE SET search_path = pg_catalog AS $$
    SELECT (extract(epoch FROM t) * 1000)::bigint
  $$;

CREATE TABLE account (
  user_id               uuid        PRIMARY KEY,
  account_key           bytea       NOT NULL CHECK (octet_length(account_key) = 32),
  id_epoch              integer     NOT NULL DEFAULT 1 CHECK (id_epoch > 0),
  created_at            timestamptz NOT NULL DEFAULT now(),
  deletion_requested_at timestamptz,
  deletion_due_at       timestamptz,
  deleted_at            timestamptz,
  CHECK ((deletion_requested_at IS NULL) = (deletion_due_at IS NULL))
);
CREATE INDEX account_deletion_due ON account (deletion_due_at)
  WHERE deletion_due_at IS NOT NULL AND deleted_at IS NULL;

-- `subject`: the provider's `sub` (Apple, Google) or the keyed hash of the
-- normalised address (e-mail), hex.
CREATE TABLE identity (
  id           uuid        PRIMARY KEY,
  user_id      uuid        NOT NULL REFERENCES account (user_id),
  kind         smallint    NOT NULL CHECK (kind BETWEEN 1 AND 3),
  subject      text        NOT NULL CHECK (length(subject) BETWEEN 1 AND 255),
  created_at   timestamptz NOT NULL DEFAULT now(),
  last_used_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (kind, subject)
);
CREATE INDEX identity_user ON identity (user_id);

-- Nonces handed out for the next ID token; deleted when used.
CREATE TABLE auth_nonce (
  hash       bytea       PRIMARY KEY CHECK (octet_length(hash) = 32),
  expires_at timestamptz NOT NULL
);

CREATE TABLE email_code (
  id          uuid        PRIMARY KEY,
  email_hash  bytea       NOT NULL CHECK (octet_length(email_hash) = 32),
  code_mac    bytea       NOT NULL CHECK (octet_length(code_mac) = 32),
  created_at  timestamptz NOT NULL DEFAULT now(),
  expires_at  timestamptz NOT NULL,
  attempts    smallint    NOT NULL DEFAULT 0 CHECK (attempts >= 0),
  consumed_at timestamptz
);
CREATE INDEX email_code_lookup ON email_code (email_hash, created_at);

-- One session per signed-in device. The refresh token rotates on every
-- use; the hashes of used ones stay so that a reuse (a stolen copy) ends
-- the session.
CREATE TABLE auth_session (
  id                 uuid        PRIMARY KEY,
  user_id            uuid        NOT NULL REFERENCES account (user_id),
  device_id          uuid        NOT NULL,
  device_name        text        CHECK (length(device_name) <= 64),
  platform           smallint    NOT NULL CHECK (platform BETWEEN 1 AND 6),
  created_at         timestamptz NOT NULL DEFAULT now(),
  last_seen_at       timestamptz NOT NULL DEFAULT now(),
  revoked_at         timestamptz,
  -- 1 signed out, 2 signed out everywhere, 3 refresh token reused,
  -- 4 removed from another device, 5 account deleted, 6 identity removed
  revoke_reason      smallint    CHECK (revoke_reason BETWEEN 1 AND 6),
  access_hash        bytea       NOT NULL UNIQUE CHECK (octet_length(access_hash) = 32),
  access_expires_at  timestamptz NOT NULL,
  refresh_hash       bytea       NOT NULL UNIQUE CHECK (octet_length(refresh_hash) = 32),
  refresh_expires_at timestamptz NOT NULL,
  CHECK ((revoked_at IS NULL) = (revoke_reason IS NULL))
);
CREATE INDEX auth_session_user ON auth_session (user_id);

CREATE TABLE auth_refresh_used (
  hash       bytea       PRIMARY KEY CHECK (octet_length(hash) = 32),
  session_id uuid        NOT NULL REFERENCES auth_session (id) ON DELETE CASCADE,
  used_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX auth_refresh_used_session ON auth_refresh_used (session_id);

ALTER TABLE account ENABLE ROW LEVEL SECURITY;
ALTER TABLE account FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON account TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY auth ON account TO myos_runtime
  USING (current_setting('app.scope', true) = 'auth')
  WITH CHECK (current_setting('app.scope', true) = 'auth');
CREATE POLICY maintenance_read ON account FOR SELECT TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');

ALTER TABLE identity ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON identity TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY auth ON identity TO myos_runtime
  USING (current_setting('app.scope', true) = 'auth')
  WITH CHECK (current_setting('app.scope', true) = 'auth');

ALTER TABLE auth_nonce ENABLE ROW LEVEL SECURITY;
ALTER TABLE auth_nonce FORCE ROW LEVEL SECURITY;
CREATE POLICY auth ON auth_nonce TO myos_runtime
  USING (current_setting('app.scope', true) = 'auth')
  WITH CHECK (current_setting('app.scope', true) = 'auth');
CREATE POLICY maintenance ON auth_nonce TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');

ALTER TABLE email_code ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_code FORCE ROW LEVEL SECURITY;
CREATE POLICY auth ON email_code TO myos_runtime
  USING (current_setting('app.scope', true) = 'auth')
  WITH CHECK (current_setting('app.scope', true) = 'auth');
CREATE POLICY maintenance ON email_code TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');

ALTER TABLE auth_session ENABLE ROW LEVEL SECURITY;
ALTER TABLE auth_session FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON auth_session TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY auth ON auth_session TO myos_runtime
  USING (current_setting('app.scope', true) = 'auth')
  WITH CHECK (current_setting('app.scope', true) = 'auth');
CREATE POLICY maintenance ON auth_session TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');

ALTER TABLE auth_refresh_used ENABLE ROW LEVEL SECURITY;
ALTER TABLE auth_refresh_used FORCE ROW LEVEL SECURITY;
CREATE POLICY auth ON auth_refresh_used TO myos_runtime
  USING (current_setting('app.scope', true) = 'auth')
  WITH CHECK (current_setting('app.scope', true) = 'auth');
CREATE POLICY maintenance ON auth_refresh_used TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');

GRANT SELECT, INSERT, UPDATE, DELETE
  ON account, identity, auth_nonce, email_code, auth_session, auth_refresh_used
  TO myos_runtime;

-- Tombstones older than the retention are purged; the highest purged
-- revision is the horizon: a device whose cursor is below it resyncs.
ALTER TABLE user_rev ADD COLUMN horizon bigint NOT NULL DEFAULT 0 CHECK (horizon >= 0);

-- Day of a row (from its payload) and the row it belongs to: consent
-- windows (`data_from`) and share resolution read them.
-- `deleted`: the stored version is a tombstone (`deleted_at` set; a
-- per-field merge stores tombstones with op 1, so `op` alone does not say).
ALTER TABLE sync_row ADD COLUMN day integer;
ALTER TABLE sync_row ADD COLUMN parent_id uuid;
ALTER TABLE sync_row ADD COLUMN deleted boolean NOT NULL DEFAULT false;
CREATE INDEX sync_row_parent ON sync_row (user_id, parent_id) WHERE parent_id IS NOT NULL;
CREATE INDEX sync_row_tombstones ON sync_row (received_at) WHERE deleted;

-- Maintenance finds the accounts that hold old tombstones; the purge
-- itself runs as each account.
CREATE POLICY maintenance_tombstones ON sync_row FOR SELECT TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on' AND deleted);
