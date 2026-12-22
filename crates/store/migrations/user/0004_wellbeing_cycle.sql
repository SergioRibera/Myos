-- Daily check-in (every user), menstrual cycle tracking (female profiles
-- that turn it on), body goals and the self-assessed somatotype.
--
-- Natural-key ids: daily_checkin, cycle_day and cycle_status from the day,
-- cycle_period from its start day, cycle_context and body_goal from their
-- key. No unique index on those keys: rows minted under different pre-login
-- keys coexist until the login rewrite; reads take the newest by (hlc, node).

ALTER TABLE profile ADD COLUMN somatotype INTEGER CHECK (somatotype BETWEEN 0 AND 255);

CREATE TABLE daily_checkin (
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  day           INTEGER NOT NULL CHECK (day BETWEEN 0 AND 73000),
  energy        INTEGER CHECK (energy BETWEEN 1 AND 5),
  mood          INTEGER CHECK (mood BETWEEN 1 AND 5),
  stress        INTEGER CHECK (stress BETWEEN 1 AND 5),
  soreness      INTEGER CHECK (soreness BETWEEN 1 AND 5),
  sleep_quality INTEGER CHECK (sleep_quality BETWEEN 1 AND 5),
  sleep_min     INTEGER CHECK (sleep_min BETWEEN 0 AND 1440),
  source        INTEGER NOT NULL DEFAULT 0 CHECK (source BETWEEN 0 AND 255),
  note          TEXT CHECK (length(note) <= 500),
  field_hlc     BLOB,
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT, WITHOUT ROWID;
CREATE INDEX daily_checkin_day ON daily_checkin (day) WHERE deleted_at IS NULL;
CREATE INDEX daily_checkin_seq ON daily_checkin (local_seq);

CREATE TABLE cycle_settings (           -- singleton, fixed id
  id                  BLOB PRIMARY KEY CHECK (length(id) = 16),
  tracking            INTEGER NOT NULL DEFAULT 0 CHECK (tracking BETWEEN 0 AND 255),
  typical_cycle_days  INTEGER CHECK (typical_cycle_days BETWEEN 10 AND 120),
  typical_period_days INTEGER CHECK (typical_period_days BETWEEN 1 AND 30),
  notify_lead_days    INTEGER CHECK (notify_lead_days BETWEEN 0 AND 14),
  adjust_training     INTEGER NOT NULL DEFAULT 0 CHECK (adjust_training BETWEEN 0 AND 255),
  field_hlc           BLOB,
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT;

CREATE TABLE cycle_context (            -- time series, id from from_day
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  from_day      INTEGER NOT NULL CHECK (from_day BETWEEN 0 AND 73000),
  contraception INTEGER NOT NULL DEFAULT 0 CHECK (contraception BETWEEN 0 AND 255),
  regularity    INTEGER NOT NULL DEFAULT 0 CHECK (regularity BETWEEN 0 AND 255),
  life_stage    INTEGER NOT NULL DEFAULT 0 CHECK (life_stage BETWEEN 0 AND 255),
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT;
CREATE INDEX cycle_context_from ON cycle_context (from_day) WHERE deleted_at IS NULL;

CREATE TABLE cycle_period (             -- id from start_day
  id           BLOB PRIMARY KEY CHECK (length(id) = 16),
  start_day    INTEGER NOT NULL CHECK (start_day BETWEEN 0 AND 73000),
  end_day      INTEGER CHECK (end_day BETWEEN start_day AND start_day + 60),
  source       INTEGER NOT NULL DEFAULT 0 CHECK (source BETWEEN 0 AND 255),
  external_ref TEXT CHECK (length(external_ref) <= 200),
  note         TEXT CHECK (length(note) <= 500),
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT, WITHOUT ROWID;
CREATE INDEX cycle_period_start ON cycle_period (start_day) WHERE deleted_at IS NULL;

CREATE TABLE cycle_day (                -- id from day
  id       BLOB PRIMARY KEY CHECK (length(id) = 16),
  day      INTEGER NOT NULL CHECK (day BETWEEN 0 AND 73000),
  flow     INTEGER CHECK (flow BETWEEN 0 AND 255),
  pain     INTEGER CHECK (pain BETWEEN 1 AND 5),
  symptoms BLOB CHECK (length(symptoms) <= 256),   -- TLV list of Symptom codes
  note     TEXT CHECK (length(note) <= 500),
  field_hlc BLOB,
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT, WITHOUT ROWID;
CREATE INDEX cycle_day_day ON cycle_day (day) WHERE deleted_at IS NULL;
CREATE INDEX cycle_day_seq ON cycle_day (local_seq);

CREATE TABLE cycle_status (             -- id from day; written by the device
  id           BLOB PRIMARY KEY CHECK (length(id) = 16),
  day          INTEGER NOT NULL CHECK (day BETWEEN 0 AND 73000),
  state        INTEGER NOT NULL CHECK (state BETWEEN 0 AND 255),
  capacity     INTEGER NOT NULL CHECK (capacity BETWEEN 0 AND 255),
  rule_version INTEGER NOT NULL CHECK (rule_version BETWEEN 0 AND 65535),
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT, WITHOUT ROWID;
CREATE INDEX cycle_status_day ON cycle_status (day) WHERE deleted_at IS NULL;

CREATE TABLE body_goal (                -- id from (kind, from_day)
  id       BLOB PRIMARY KEY CHECK (length(id) = 16),
  from_day INTEGER NOT NULL CHECK (from_day BETWEEN 0 AND 73000),
  kind     INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 65535),
  target   INTEGER NOT NULL,
  by_day   INTEGER CHECK (by_day BETWEEN from_day AND 73000),
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT;
CREATE INDEX body_goal_kind ON body_goal (kind, from_day) WHERE deleted_at IS NULL;
