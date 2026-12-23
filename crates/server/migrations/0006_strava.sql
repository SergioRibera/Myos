-- Strava: the link of an account to a Strava athlete, webhook events and
-- the activities read for the device to import.
--
-- Tokens are sealed with the server's key (ChaCha20-Poly1305, nonce then
-- ciphertext, the user id as associated data): the database alone never
-- holds a usable token. The webhook and the worker run as maintenance;
-- the account reaches its own link and activities.

CREATE TABLE strava_link (
  user_id       uuid        PRIMARY KEY REFERENCES account (user_id),
  athlete_id    bigint      NOT NULL UNIQUE,
  access_token  bytea       NOT NULL CHECK (octet_length(access_token) BETWEEN 29 AND 1024),
  refresh_token bytea       NOT NULL CHECK (octet_length(refresh_token) BETWEEN 29 AND 1024),
  expires_at    timestamptz NOT NULL,
  scope         text        NOT NULL CHECK (length(scope) <= 512),
  connected_at  timestamptz NOT NULL DEFAULT now(),
  backfilled_at timestamptz,
  last_read_at  timestamptz
);

-- Webhook events, once each: Strava sends an event up to three times.
-- object_type 1 activity, 2 athlete; aspect 1 create, 2 update, 3 delete,
-- 4 deauthorized.
CREATE TABLE strava_event (
  id          bigserial   PRIMARY KEY,
  owner_id    bigint      NOT NULL,
  object_type smallint    NOT NULL CHECK (object_type BETWEEN 1 AND 2),
  object_id   bigint      NOT NULL,
  aspect      smallint    NOT NULL CHECK (aspect BETWEEN 1 AND 4),
  event_time  bigint      NOT NULL,
  received_at timestamptz NOT NULL DEFAULT now(),
  attempts    smallint    NOT NULL DEFAULT 0 CHECK (attempts >= 0),
  next_try_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (owner_id, object_type, object_id, aspect, event_time)
);
CREATE INDEX strava_event_due ON strava_event (next_try_at);

-- The account's feed: `rev` grows with every change, the device's cursor.
CREATE SEQUENCE strava_rev;
CREATE TABLE strava_activity (
  user_id      uuid        NOT NULL REFERENCES account (user_id),
  activity_id  bigint      NOT NULL,
  rev          bigint      NOT NULL,
  sport        text        NOT NULL CHECK (length(sport) BETWEEN 1 AND 64),
  start_ms     bigint      NOT NULL,
  utc_offset_s integer     NOT NULL CHECK (utc_offset_s BETWEEN -86400 AND 86400),
  elapsed_s    integer     NOT NULL CHECK (elapsed_s >= 0),
  distance_m   double precision CHECK (distance_m >= 0),
  average_bpm  smallint    CHECK (average_bpm BETWEEN 1 AND 300),
  max_bpm      smallint    CHECK (max_bpm BETWEEN 1 AND 300),
  deleted      boolean     NOT NULL DEFAULT false,
  read_at      timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, activity_id)
);
CREATE INDEX strava_activity_feed ON strava_activity (user_id, rev);

ALTER TABLE strava_link ENABLE ROW LEVEL SECURITY;
ALTER TABLE strava_link FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON strava_link TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY maintenance ON strava_link TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on')
  WITH CHECK (current_setting('app.maintenance', true) = 'on');

ALTER TABLE strava_event ENABLE ROW LEVEL SECURITY;
ALTER TABLE strava_event FORCE ROW LEVEL SECURITY;
CREATE POLICY maintenance ON strava_event TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on')
  WITH CHECK (current_setting('app.maintenance', true) = 'on');

ALTER TABLE strava_activity ENABLE ROW LEVEL SECURITY;
ALTER TABLE strava_activity FORCE ROW LEVEL SECURITY;
CREATE POLICY own ON strava_activity TO myos_runtime
  USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
  WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
CREATE POLICY maintenance ON strava_activity TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on')
  WITH CHECK (current_setting('app.maintenance', true) = 'on');

GRANT SELECT, INSERT, UPDATE, DELETE ON strava_link, strava_event, strava_activity
  TO myos_runtime;
GRANT USAGE ON SEQUENCE strava_rev, strava_event_id_seq TO myos_runtime;
