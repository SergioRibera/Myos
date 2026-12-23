# Myos data schema

Device: SQLite + SQLCipher through `rusqlite`. Server: PostgreSQL. Sync: own
outbox (push) + per-user change feed (pull). This document is the contract
both sides implement; DDL here is normative unless marked *sketch*.

## 1. Files on device

| File | Encrypted | Opened as | Synced | Contents |
|---|---|---|---|---|
| `user.db` | SQLCipher, raw key | read-write, main | yes | everything the user creates |
| `derived.db` | SQLCipher, same key, explicit `KEY` | attached | no | recomputable caches |
| `catalog.db` | no | `file:catalog.db?mode=ro&immutable=1`, `KEY ''` | replaced as a file | Myos exercises, foods, taxonomy, reference tables |
| `off-<cc>.db` | no | same as catalog | replaced as a file | Open Food Facts products (barcode layer) |

Rules:

- Nothing the user does (searches, favourites, scans, recents) is ever
  written to `catalog.db` / `off-*.db`; those files are immutable.
- `user.db` and `derived.db` are never written in the same transaction
  (WAL atomicity is per file). `derived.db` is a cache keyed by a
  `local_seq` watermark; on version mismatch or corruption it is deleted
  and rebuilt.
- Catalog / OFF updates replace the whole file: build `*.next.db`, verify
  sha256 + ed25519 signature, fsync, `DETACH`, `rename()`, `ATTACH`.
- ATTACH once per connection, outside any transaction.

## 2. Encryption and keys

- Key: 32 random bytes generated on first launch; passed as
  `PRAGMA key = "x'<64 hex>'"` (raw key, no KDF), then
  `PRAGMA cipher_compatibility = 4`. Key bytes are zeroized in Rust after use.
- Storage of the key:
  - Android: non-exportable AES-GCM key in Android Keystore (StrongBox if
    available), no user-auth requirement; it wraps the SQLCipher key, wrapped
    blob stored in `noBackupFilesDir`.
  - iOS / macOS: Keychain, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`.
  - Windows: DPAPI / Credential Manager.
  - Linux: Secret Service → XDG portal → Argon2id passphrase prompt; a 0600
    key file only after explicit user acknowledgement. Never silently plain.
- Backups: every DB file, `-wal`, `-shm`, wrapped key and attachment are
  excluded from OS backups (Android `dataExtractionRules` +
  `fullBackupContent`; iOS `isExcludedFromBackup`). Opening with a wrong or
  missing key (`SQLITE_NOTADB`) routes to recovery (server restore or
  encrypted export import), never a crash.
- `PRAGMA temp_store = MEMORY` (the bundled `SQLCipher` build sets
  `SQLITE_TEMP_STORE=2`, which honours the pragma); `VACUUM INTO` and
  any plaintext export of `user.db` are forbidden.
- Logout: checkpoint, close, delete `user.db*` and `derived.db*`, drop the
  key.
- Build: `bundled-sqlcipher-vendored-openssl` on Android / Windows / Linux;
  `bundled-sqlcipher` (CommonCrypto) on Apple targets built on a macOS host.

## 3. Device conventions

- Every table `STRICT`. Large synced tables `WITHOUT ROWID`.
- Ids: 16-byte UUID `BLOB`, `CHECK (length(id) = 16)`; v7 for created rows.
  Singletons (`profile`, `preferences`) use fixed v8 ids: the server keys
  rows by user, so every device already agrees. Natural keys
  (`profile_goal` by start day, `external_activity`, `volume_range_override`)
  use **deterministic ids**: UUID v8 of
  `HMAC-SHA256(user_key, entity code (u16 BE) ‖ (len u32 BE ‖ part)*)`.
  Before an account exists, `user_key` is a device-local random key
  (`sync_state.user_key`); on first login the server returns the account
  key, natural-key ids are rewritten once and `id_epoch` bumps.
- Instants: `INTEGER` Unix ms UTC (`*_at`) + `tz_offset_min` where a local
  day matters.
- Local day: `INTEGER` days since 1970-01-01, `CHECK (day BETWEEN 0 AND 73000)`.
  ISO week Monday = `day - ((day + 3) % 7)`.
- Units: suffix is the SI unit of the stored integer: `_g`, `_mg`, `_ug`,
  `_j` (energy, integer joules), `_m`, `_mm`, `_dmm` (0.1 mm), `_ms`,
  `_bpm`, `_bp` (basis points 0..=10000), `_milli` (set equivalents × 1000).
- Enums: `INTEGER` codes from `myos_core::code::Code` (`u16`), pinned by
  tests, 0 = unspecified, append-only, never reused. **No `IN (...)` CHECK**
  on growable enums — range checks only. The row keeps the raw integer;
  Rust decodes an unknown code to `None` and leaves the row out of reads
  (counted as undecodable) instead of failing.
- Text: `CHECK (length(x) <= N)` on every text column.
- FKs: `DEFERRABLE INITIALLY DEFERRED` inside an aggregate; **no FK between
  sync roots** (children may arrive before parents). Visibility rule: a row is
  live only if it and every ancestor have `deleted_at IS NULL`.
- Indexes on live rows are partial: `WHERE deleted_at IS NULL`.
- Migrations: own runner. `BEGIN IMMEDIATE` → check `user_version` → step →
  `PRAGMA foreign_key_check` empty → `user_version = N` → `COMMIT`. Refuse
  files newer than the app. Expand / contract across releases.
- `PRAGMA auto_vacuum = INCREMENTAL` before the first table; periodic
  `incremental_vacuum` and `wal_checkpoint(TRUNCATE)`; `quick_check` after an
  unclean shutdown.

### 3.1 Sync columns

Every **sync root** table carries:

```sql
hlc         INTEGER NOT NULL,   -- 48-bit ms + 16-bit counter of the last write
node        INTEGER NOT NULL,   -- writer node id (tiebreak for equal hlc)
server_rev  INTEGER,            -- per-user revision acked by the server
local_seq   INTEGER NOT NULL,   -- bumped on every local or remote write (derived watermark)
deleted_at  INTEGER,            -- tombstone (sticky: deletes win)
extra       BLOB                -- TLV fields this app version does not know
```

Header tables merged per field also carry `field_hlc BLOB` (TLV of
`tag → hlc`). Each table is declared in code as exactly one of: sync root
(per-row LWW), sync root (per-field LWW), aggregate member (travels in the
root's payload), local only.

## 4. `user.db`

### 4.1 Sync bookkeeping (local only)

```sql
CREATE TABLE sync_state (
  k                INTEGER PRIMARY KEY CHECK (k = 1),
  device_id        BLOB NOT NULL CHECK (length(device_id) = 16),
  node             INTEGER NOT NULL,
  user_id          BLOB CHECK (user_id IS NULL OR length(user_id) = 16),
  user_key         BLOB NOT NULL CHECK (length(user_key) = 32),  -- natural-key ids
  id_epoch         INTEGER NOT NULL DEFAULT 0,
  hlc_last         INTEGER NOT NULL,
  server_offset_ms INTEGER NOT NULL DEFAULT 0,
  local_seq        INTEGER NOT NULL DEFAULT 0,
  proto            INTEGER NOT NULL DEFAULT 1,
  read_only        INTEGER NOT NULL DEFAULT 0 CHECK (read_only IN (0, 1))  -- server needs a newer app
) STRICT;

CREATE TABLE sync_outbox (
  seq          INTEGER PRIMARY KEY,
  op_id        BLOB NOT NULL UNIQUE CHECK (length(op_id) = 16),
  entity       INTEGER NOT NULL,
  row_id       BLOB NOT NULL CHECK (length(row_id) = 16),
  op           INTEGER NOT NULL CHECK (op BETWEEN 1 AND 3),   -- upsert, delete, restore
  hlc          INTEGER NOT NULL,
  state        INTEGER NOT NULL DEFAULT 0 CHECK (state BETWEEN 0 AND 2),  -- pending, in_flight, failed
  attempts     INTEGER NOT NULL DEFAULT 0,
  error_code   INTEGER,                                       -- never a message (no PII)
  next_attempt_at INTEGER,                                    -- backoff
  created_at   INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX sync_outbox_pending ON sync_outbox(entity, row_id) WHERE state = 0;

CREATE TABLE sync_cursor (
  stream     INTEGER PRIMARY KEY,     -- 1 own, 2 assigned-to-me, 3 consent mirror
  cursor     INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE sync_quarantine (        -- rows this version cannot decode yet
  stream INTEGER NOT NULL, server_rev INTEGER NOT NULL, entity INTEGER NOT NULL,
  row_id BLOB NOT NULL, payload_ver INTEGER NOT NULL, payload BLOB, reason INTEGER NOT NULL,
  PRIMARY KEY (stream, server_rev)
) STRICT;
```

The payload is built from the row when pushing, so a coalesced entry always
sends the latest state. Coalescing updates the pending row in place (keeps
`seq`). Ack deletes by
`op_id` only.

### 4.2 Profile and preferences (singletons, per-field LWW)

```sql
CREATE TABLE profile (
  id          BLOB PRIMARY KEY CHECK (length(id) = 16),
  birth_year  INTEGER CHECK (birth_year BETWEEN 1900 AND 2100),
  sex         INTEGER CHECK (sex BETWEEN 0 AND 255),
  height_mm   INTEGER CHECK (height_mm BETWEEN 500 AND 2800),
  hr_max_bpm  INTEGER CHECK (hr_max_bpm BETWEEN 100 AND 250),   -- entered maximum heart rate
  hr_rest_bpm INTEGER CHECK (hr_rest_bpm BETWEEN 25 AND 120),   -- entered resting heart rate
  somatotype  INTEGER CHECK (somatotype BETWEEN 0 AND 255),     -- self-assessed body type
  -- sync columns + field_hlc
) STRICT;

CREATE TABLE profile_goal (           -- goal and level as a time series
  id        BLOB PRIMARY KEY CHECK (length(id) = 16),
  from_day  INTEGER NOT NULL,
  goal      INTEGER NOT NULL CHECK (goal BETWEEN 0 AND 255),
  level     INTEGER NOT NULL CHECK (level BETWEEN 0 AND 255)
  -- sync columns
) STRICT;

CREATE TABLE preferences (
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  theme         INTEGER NOT NULL DEFAULT 0,
  unit_mass     INTEGER NOT NULL DEFAULT 0,
  unit_distance INTEGER NOT NULL DEFAULT 0,
  unit_energy   INTEGER NOT NULL DEFAULT 0,
  effort_scale  INTEGER NOT NULL DEFAULT 0,
  diet_mode     INTEGER NOT NULL DEFAULT 0,
  locale        TEXT CHECK (length(locale) <= 35),
  notifications INTEGER,                                     -- 0005: NotificationKind bits; NULL = all
  gym_mode      INTEGER NOT NULL DEFAULT 0,                  -- 0005
  train_modalities INTEGER,                                  -- 0009: Modality bits (code - 1); NULL = unanswered
  train_days    INTEGER CHECK (train_days BETWEEN 1 AND 7),  -- 0009: training days per week
  unit_length   INTEGER,                                     -- 0012: LengthUnit code; NULL = inches with miles, else cm
  unit_swim     INTEGER,                                     -- 0012: SwimUnit code; NULL = meters
  effort_deload INTEGER CHECK (effort_deload IN (0, 1))      -- 0013: earlier deload on rising effort; NULL = on
  -- sync columns + field_hlc
) STRICT;
```

### 4.3 Exercise references

```sql
-- Local index of every exercise referenced, rebuilt from synced rows. The
-- source follows from the id: catalog ids are UUID v5, user and organization
-- exercises v7. No foreign key: sets may arrive before their exercise.
CREATE TABLE exercise_ref (
  id  BLOB PRIMARY KEY CHECK (length(id) = 16),
  src INTEGER NOT NULL CHECK (src BETWEEN 0 AND 255)  -- 0 unresolved, 1 catalog, 2 custom
) STRICT;

CREATE TABLE custom_exercise (        -- aggregate root, per-row LWW
  id              BLOB PRIMARY KEY CHECK (length(id) = 16),
  modality        INTEGER NOT NULL CHECK (modality BETWEEN 0 AND 255),
  cardio_activity INTEGER CHECK (cardio_activity BETWEEN 0 AND 65535),
  name            TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
  based_on        BLOB CHECK (based_on IS NULL OR length(based_on) = 16),
  movement_mask   INTEGER NOT NULL DEFAULT 0,   -- MovementPattern codes, bit code - 1
  equipment_mask  INTEGER NOT NULL DEFAULT 0,   -- Equipment codes needed (all); 0 = body weight
  level           INTEGER CHECK (level BETWEEN 0 AND 255)
  -- sync columns
) STRICT;

CREATE TABLE custom_exercise_target ( -- aggregate member
  exercise_id BLOB NOT NULL REFERENCES custom_exercise(id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
  muscle      INTEGER NOT NULL CHECK (muscle BETWEEN 0 AND 65535),
  role        INTEGER NOT NULL CHECK (role BETWEEN 0 AND 255),
  weight_bp   INTEGER CHECK (weight_bp BETWEEN 0 AND 10000),
  PRIMARY KEY (exercise_id, muscle)
) STRICT, WITHOUT ROWID;
```

Equipment profiles follow the same root + member shape
(`equipment_profile(name, is_default)`, `equipment_profile_item(profile_id,
equipment, max_load_g)`, `equipment` an `Equipment` code). Setting a
profile as default clears the flag on the others; with two defaults from
two devices the newest by clock wins on read.

### 4.4 Training log

```sql
CREATE TABLE workout_session (        -- sync root, per-field LWW
  id                BLOB PRIMARY KEY CHECK (length(id) = 16),
  started_at        INTEGER NOT NULL,
  ended_at          INTEGER,
  day               INTEGER NOT NULL CHECK (day BETWEEN 0 AND 73000),
  tz_offset_min     INTEGER NOT NULL CHECK (tz_offset_min BETWEEN -840 AND 840),
  origin            INTEGER NOT NULL CHECK (origin BETWEEN 0 AND 255),
  routine_version_id BLOB,
  routine_day_id    BLOB,
  equipment_profile_id BLOB,
  pool_length_m     INTEGER CHECK (pool_length_m BETWEEN 10 AND 100),
  feel              INTEGER CHECK (feel BETWEEN 1 AND 5),   -- Feeling code: how it felt, NULL = unanswered
  import_batch_id   BLOB,
  note              TEXT CHECK (length(note) <= 2000)
  -- sync columns + field_hlc
) STRICT;
CREATE INDEX workout_session_day ON workout_session(day) WHERE deleted_at IS NULL;

CREATE TABLE set_entry (              -- sync root, per-row LWW
  id              BLOB PRIMARY KEY CHECK (length(id) = 16),
  session_id      BLOB NOT NULL CHECK (length(session_id) = 16),  -- no FK (sync roots)
  day             INTEGER NOT NULL,                               -- copied from session for history scans
  position        INTEGER NOT NULL,
  exercise_id     BLOB NOT NULL CHECK (length(exercise_id) = 16),
  routine_item_id BLOB,
  kind            INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 255),
  side            INTEGER NOT NULL DEFAULT 0 CHECK (side BETWEEN 0 AND 255),
  load_g          INTEGER CHECK (load_g BETWEEN 0 AND 4000000),
  assist_g        INTEGER CHECK (assist_g BETWEEN 0 AND 400000),
  bodyweight_g    INTEGER CHECK (bodyweight_g BETWEEN 0 AND 400000),
  reps            INTEGER CHECK (reps BETWEEN 0 AND 10000),
  rir             INTEGER CHECK (rir BETWEEN 0 AND 10),
  rpe_half        INTEGER CHECK (rpe_half BETWEEN 2 AND 20),
  duration_ms     INTEGER CHECK (duration_ms >= 0),
  distance_m      INTEGER CHECK (distance_m >= 0),
  hr_avg_bpm      INTEGER CHECK (hr_avg_bpm BETWEEN 25 AND 250),
  hr_max_bpm      INTEGER CHECK (hr_max_bpm BETWEEN 25 AND 250),
  stroke          INTEGER CHECK (stroke BETWEEN 0 AND 255),
  hr_zones        BLOB,                                           -- TLV zone → ms (was set_hr_zone)
  superset        INTEGER,
  rest_ms         INTEGER CHECK (rest_ms >= 0),
  completed_at    INTEGER,
  -- sync columns
  CHECK (rir IS NULL OR rpe_half IS NULL),
  CHECK (hr_max_bpm IS NULL OR hr_avg_bpm IS NULL OR hr_max_bpm >= hr_avg_bpm)
) STRICT, WITHOUT ROWID;
CREATE INDEX set_entry_session ON set_entry(session_id, position) WHERE deleted_at IS NULL;
CREATE INDEX set_entry_history ON set_entry(exercise_id, day) WHERE deleted_at IS NULL;

CREATE TABLE external_activity (      -- sync root; id = HMAC(user_key, source ‖ external_id)
  id          BLOB PRIMARY KEY CHECK (length(id) = 16),
  source      INTEGER NOT NULL CHECK (source BETWEEN 0 AND 255),
  external_id TEXT NOT NULL CHECK (length(external_id) <= 200),
  session_id  BLOB NOT NULL,
  imported_at INTEGER NOT NULL
  -- sync columns
) STRICT;

CREATE TABLE import_batch (
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  source INTEGER NOT NULL, file_sha256 BLOB, started_at INTEGER NOT NULL,
  rows INTEGER NOT NULL DEFAULT 0, status INTEGER NOT NULL
  -- sync columns
) STRICT;
```

Edits to a set are LWW updates; the server keeps an append-only revision
history (§6).

### 4.5 Body

```sql
CREATE TABLE body_measurement (       -- sync root, per-row LWW
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  measured_at   INTEGER NOT NULL,
  day           INTEGER NOT NULL,
  tz_offset_min INTEGER NOT NULL,
  kind          INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 65535),  -- catalog measurement_kind
  side          INTEGER NOT NULL DEFAULT 0 CHECK (side BETWEEN 0 AND 2),
  method        INTEGER NOT NULL DEFAULT 0 CHECK (method BETWEEN 0 AND 255),
  value         INTEGER NOT NULL,                                   -- unit from measurement_kind
  source        INTEGER NOT NULL CHECK (source BETWEEN 0 AND 255),
  external_ref  TEXT CHECK (length(external_ref) <= 200),
  import_batch_id BLOB,
  note          TEXT CHECK (length(note) <= 500)
  -- sync columns
) STRICT, WITHOUT ROWID;
CREATE INDEX body_measurement_kind_day ON body_measurement(kind, day) WHERE deleted_at IS NULL;

CREATE TABLE body_goal (              -- time series per kind; id = HMAC(user_key, kind ‖ from_day)
  id       BLOB PRIMARY KEY CHECK (length(id) = 16),
  from_day INTEGER NOT NULL,
  kind     INTEGER NOT NULL,                                  -- MeasurementKind
  target   INTEGER NOT NULL,                                  -- unit of the kind
  by_day   INTEGER CHECK (by_day BETWEEN from_day AND 73000)  -- wanted by, optional
  -- sync columns
) STRICT;
```

### 4.6 Routines (single writer per routine, immutable versions)

```sql
CREATE TABLE routine (                -- head; sync root, per-field LWW; owner is the only writer
  id                 BLOB PRIMARY KEY CHECK (length(id) = 16),
  owner_user_id      BLOB,             -- professional for assigned routines
  name               TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
  current_version_id BLOB NOT NULL,
  upstream_id        BLOB,             -- routine it was copied / forked from
  follow_mode        INTEGER CHECK (follow_mode BETWEEN 0 AND 255),  -- own, copy, follow
  followed_version_id BLOB,
  owner_name         TEXT              -- 0010: the professional's name when accepted
  -- sync columns + field_hlc
) STRICT;

CREATE TABLE routine_version (        -- sync root, immutable after creation
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  routine_id BLOB NOT NULL, n INTEGER NOT NULL, created_at INTEGER NOT NULL,
  content BLOB NOT NULL               -- TLV: days → blocks → items
  -- sync columns
) STRICT;
```

Days, blocks and items live inside the immutable `content`, so a version
never conflicts; editing creates a new version and moves
`current_version_id`. A client that edits a professional's routine forks it
(`upstream_id`) and is offered upstream updates as a rebase. Query-time
access to items (progression, adherence) goes through `derived.db`.

### 4.7 Plan and calibration

```sql
CREATE TABLE plan_phase (
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  starts_on INTEGER NOT NULL, ends_on INTEGER NOT NULL,
  kind INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 255),
  volume_mult_bp INTEGER NOT NULL DEFAULT 10000 CHECK (volume_mult_bp BETWEEN 0 AND 30000),
  intensity_mult_bp INTEGER NOT NULL DEFAULT 10000 CHECK (intensity_mult_bp BETWEEN 0 AND 30000),
  set_by_user_id BLOB,
  CHECK (ends_on >= starts_on)
  -- sync columns
) STRICT;

CREATE TABLE plan_event (
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  on_day INTEGER NOT NULL, kind INTEGER NOT NULL, priority INTEGER NOT NULL,
  name TEXT NOT NULL CHECK (length(name) <= 120),
  ends_on INTEGER                       -- 0010: last day of a several-day event (a trip)
  -- sync columns
) STRICT;

CREATE TABLE calibration_result (     -- what was declared / measured, never a computed e1RM
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  set_id BLOB, exercise_id BLOB NOT NULL,
  protocol INTEGER NOT NULL, kind INTEGER NOT NULL,
  value INTEGER NOT NULL, unit INTEGER NOT NULL, rir_declared INTEGER
  -- sync columns
) STRICT;

CREATE TABLE volume_range_override (  -- id = HMAC(user_key, muscle ‖ goal ‖ level), codes as u16 BE
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  muscle INTEGER NOT NULL, goal INTEGER NOT NULL, level INTEGER NOT NULL,
  min_milli INTEGER NOT NULL, max_milli INTEGER NOT NULL,   -- max = the range's upper bound
  target_milli INTEGER,                                     -- NULL: midpoint of min and max
  set_by_user_id BLOB, set_at INTEGER NOT NULL,             -- NULL author: the user
  UNIQUE (muscle, goal, level),
  CHECK (max_milli >= min_milli)
  -- sync columns
) STRICT;
```

### 4.8 Diet

```sql
CREATE TABLE meal (                   -- sync root, per-field LWW
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  eaten_at      INTEGER NOT NULL,
  day           INTEGER NOT NULL,
  tz_offset_min INTEGER NOT NULL,
  slot          INTEGER CHECK (slot BETWEEN 0 AND 255),
  mode          INTEGER NOT NULL CHECK (mode BETWEEN 0 AND 255),
  plan_meal_id  BLOB,
  quick_size    INTEGER CHECK (quick_size BETWEEN 0 AND 255),
  quick_protein INTEGER CHECK (quick_protein BETWEEN 0 AND 255),
  import_batch_id BLOB,
  note          TEXT CHECK (length(note) <= 500)
  -- sync columns + field_hlc
) STRICT;
CREATE INDEX meal_day ON meal(day) WHERE deleted_at IS NULL;

CREATE TABLE meal_item (              -- sync root, per-row LWW
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  meal_id       BLOB NOT NULL CHECK (length(meal_id) = 16),
  position      INTEGER NOT NULL,
  food_src      INTEGER NOT NULL CHECK (food_src BETWEEN 1 AND 4),  -- catalog, off, custom, recipe
  food_id       BLOB,
  barcode       TEXT CHECK (length(barcode) <= 32),
  grams_mg      INTEGER NOT NULL CHECK (grams_mg > 0),
  portion_id    BLOB,
  portion_qty_milli INTEGER,
  name_snapshot TEXT NOT NULL CHECK (length(name_snapshot) <= 200),
  brand_snapshot TEXT CHECK (length(brand_snapshot) <= 120),
  source_version INTEGER,                            -- catalog / OFF version of the snapshot
  nutrients     BLOB NOT NULL,                       -- TLV nutrient code → amount per 100 g (unit per nutrient)
  CHECK ((food_src = 2) = (barcode IS NOT NULL)),
  CHECK ((food_src = 2) = (food_id IS NULL))
  -- sync columns
) STRICT, WITHOUT ROWID;
CREATE INDEX meal_item_meal ON meal_item(meal_id, position) WHERE deleted_at IS NULL;
```

Totals are always `grams × density`, so editing grams never leaves stale
nutrients. `meal_item.portion_label` (0002) replaces the `portion_id` /
`portion_qty_milli` pair sketched above and `nutrition_plan.owner_name`
(0011) keeps the professional's name (§10). Custom foods (+ portions) and recipes (+ items) are aggregate
roots with members, like custom exercises. Nutrition plans follow the routine
shape (head + immutable versions; per-day-type targets inside the version).

### 4.9 Suggestions

```sql
CREATE TABLE suggestion (             -- immutable after creation
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  created_at INTEGER NOT NULL,
  rule INTEGER NOT NULL, rule_version INTEGER NOT NULL, model INTEGER NOT NULL,
  muscle INTEGER, kind INTEGER NOT NULL,
  confidence_bp INTEGER NOT NULL CHECK (confidence_bp BETWEEN 0 AND 10000),
  inputs BLOB NOT NULL,               -- TLV: template, basis, confidence, numbers (§10)
  -- analysis context, NULL for suggestions not made by the weekly analysis:
  subject BLOB,                       -- kind byte + muscle / pair code (u16 BE) | exercise id | nothing
  week_day INTEGER,                   -- Monday of the evaluated week
  goal INTEGER, level INTEGER, phase INTEGER, band INTEGER, range_model INTEGER,
  notify INTEGER NOT NULL DEFAULT 0, estimated INTEGER NOT NULL DEFAULT 0
  -- sync columns
) STRICT;
CREATE INDEX suggestion_rule_subject ON suggestion (rule, subject, created_at) WHERE deleted_at IS NULL;

CREATE TABLE suggestion_response (    -- append-only; latest wins for display
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  suggestion_id BLOB NOT NULL,
  response INTEGER NOT NULL, reason INTEGER, at INTEGER NOT NULL,
  snooze_until INTEGER,               -- set exactly when response = snoozed
  context BLOB                        -- TLV of the state when answered (§10)
  -- sync columns
) STRICT;
```

`rule` is an `analysis::Rule` code, `kind` a `SuggestionKind` (deficit,
excess, imbalance, deload, exercise, spike, frequency, intensity),
`response` accepted, ignored, not applicable or snoozed.

### 4.10 Attachments, reminders

`attachment(id, owner_entity, owner_id, kind, mime, sha256, size, state,
created_at)` — blobs stored as files encrypted with a key derived from the DB
key, excluded from backup. `reminder(id, kind, rrule, enabled)` local only.

### 4.11 Daily check-in and menstrual cycle

Two separate groups, because they fall under different consent categories and
are exported and deleted separately:

- `daily_checkin` is for every user: how the day feels. It feeds the daily
  availability used by suggestions.
- `cycle_*` exists only when `profile.sex` is female and
  `cycle_settings.tracking` is on. The app never writes these tables otherwise.

The tables hold everything the learned personal pattern (cycle day × real
performance) needs, so that stage adds only derived tables. Sessions and sets
join by `day`; they carry no cycle column.

```sql
CREATE TABLE daily_checkin (          -- sync root, per-field LWW; id from day
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  day           INTEGER NOT NULL UNIQUE CHECK (day BETWEEN 0 AND 73000),
  energy        INTEGER CHECK (energy BETWEEN 1 AND 5),
  mood          INTEGER CHECK (mood BETWEEN 1 AND 5),
  stress        INTEGER CHECK (stress BETWEEN 1 AND 5),
  soreness      INTEGER CHECK (soreness BETWEEN 1 AND 5),
  sleep_quality INTEGER CHECK (sleep_quality BETWEEN 1 AND 5),
  sleep_min     INTEGER CHECK (sleep_min BETWEEN 0 AND 1440),
  source        INTEGER NOT NULL DEFAULT 0 CHECK (source BETWEEN 0 AND 255),
  note          TEXT CHECK (length(note) <= 500)
  -- sync columns + field_hlc
) STRICT, WITHOUT ROWID;

CREATE TABLE cycle_settings (         -- singleton, per-field LWW
  id                  BLOB PRIMARY KEY CHECK (length(id) = 16),
  tracking            INTEGER NOT NULL DEFAULT 0 CHECK (tracking BETWEEN 0 AND 255),  -- unset / on / off
  typical_cycle_days  INTEGER CHECK (typical_cycle_days BETWEEN 10 AND 120),  -- declared at setup; seeds the forecast
  typical_period_days INTEGER CHECK (typical_period_days BETWEEN 1 AND 30),
  notify_lead_days    INTEGER CHECK (notify_lead_days BETWEEN 0 AND 14),      -- NULL = no notice
  adjust_training     INTEGER NOT NULL DEFAULT 0 CHECK (adjust_training BETWEEN 0 AND 255)  -- unset / on / off
  -- sync columns + field_hlc
) STRICT;

CREATE TABLE cycle_context (          -- time series like profile_goal; id from from_day
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  from_day      INTEGER NOT NULL CHECK (from_day BETWEEN 0 AND 73000),
  contraception INTEGER NOT NULL DEFAULT 0 CHECK (contraception BETWEEN 0 AND 255),  -- none, pill, hormonal IUD, copper IUD, implant, ...
  regularity    INTEGER NOT NULL DEFAULT 0 CHECK (regularity BETWEEN 0 AND 255),     -- regular, irregular, absent
  life_stage    INTEGER NOT NULL DEFAULT 0 CHECK (life_stage BETWEEN 0 AND 255)      -- none, pregnant, postpartum, perimenopause, menopause
  -- sync columns
) STRICT;

CREATE TABLE cycle_period (           -- sync root, per-row LWW; id from start_day
  id         BLOB PRIMARY KEY CHECK (length(id) = 16),
  start_day  INTEGER NOT NULL CHECK (start_day BETWEEN 0 AND 73000),
  end_day    INTEGER CHECK (end_day BETWEEN start_day AND start_day + 60),  -- NULL while ongoing
  source     INTEGER NOT NULL DEFAULT 0 CHECK (source BETWEEN 0 AND 255),   -- manual, backfilled at setup, imported
  external_ref TEXT CHECK (length(external_ref) <= 200),
  note       TEXT CHECK (length(note) <= 500)
  -- sync columns
) STRICT, WITHOUT ROWID;
CREATE INDEX cycle_period_start ON cycle_period(start_day) WHERE deleted_at IS NULL;

CREATE TABLE cycle_day (              -- sync root, per-field LWW; id from day
  id        BLOB PRIMARY KEY CHECK (length(id) = 16),
  day       INTEGER NOT NULL UNIQUE CHECK (day BETWEEN 0 AND 73000),
  flow      INTEGER CHECK (flow BETWEEN 0 AND 255),       -- none, spotting, light, medium, heavy
  pain      INTEGER CHECK (pain BETWEEN 1 AND 5),
  symptoms  BLOB CHECK (length(symptoms) <= 256),         -- TLV list of symptom codes
  note      TEXT CHECK (length(note) <= 500)
  -- sync columns + field_hlc
) STRICT, WITHOUT ROWID;

CREATE TABLE cycle_status (           -- sync root, per-row LWW; id from day; written by the device
  id        BLOB PRIMARY KEY CHECK (length(id) = 16),
  day       INTEGER NOT NULL UNIQUE CHECK (day BETWEEN 0 AND 73000),
  state     INTEGER NOT NULL CHECK (state BETWEEN 0 AND 255),     -- usual, period, period expected
  capacity  INTEGER NOT NULL CHECK (capacity BETWEEN 0 AND 255),  -- usual, reduced, low
  rule_version INTEGER NOT NULL
  -- sync columns
) STRICT, WITHOUT ROWID;
```

- `cycle_context` is a series, not a flag set: each cycle is read with the
  context that applied on its days (a cycle on the pill is not compared with
  one without it).
- `cycle_period` keeps one row per bleed; cycle length is the distance between
  consecutive `start_day`s and is never stored.
- `cycle_status` is the only cycle table a professional with *limited*
  consent can read: the state of the day and how much it weighs on training,
  nothing about flow, symptoms or dates. The device writes it for today and
  the forecast window only while a cycle grant exists, and tombstones the rows
  when the last grant ends.
- What the engine showed and what the user did with it is already in
  `suggestion` (`inputs` carries the week's low and reduced capacity day
  counts, never their cause, so a suggestion reveals no cycle data) and
  `suggestion_response`; the cycle day of any date is a join on `day`.
- Symptom codes are a `Code` domain; new symptoms are appended, unknown ones
  survive in the TLV.
- The estimated ovulation day and fertile window (cycle rules v3,
  `docs/science/cycle.md` §4) are computed on the device from these tables
  and never stored. `cycle_status` has no fertile state, so a professional
  with *limited* consent never learns them; *full* consent reads the
  `cycle_*` rows they come from.
- Reminders for the coming period are local (`reminder`), with neutral text on
  the lock screen.
- "Delete my cycle data" tombstones every `cycle_*` row and clears the derived
  tables; it does not touch `daily_checkin`.

## 5. `derived.db`

```sql
CREATE TABLE derived_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT;  -- schema, model, formula, watermark
CREATE TABLE dirty (entity INTEGER NOT NULL, row_id BLOB NOT NULL, PRIMARY KEY (entity, row_id)) STRICT, WITHOUT ROWID;
CREATE TABLE set_load (set_id BLOB, model INTEGER, muscle INTEGER, value_milli INTEGER, flags INTEGER,
  PRIMARY KEY (set_id, model, muscle)) STRICT, WITHOUT ROWID;
CREATE TABLE e1rm (exercise_id BLOB, day INTEGER, formula INTEGER, value_g INTEGER, set_id BLOB, flags INTEGER,
  PRIMARY KEY (exercise_id, day, formula)) STRICT, WITHOUT ROWID;
CREATE TABLE week_volume (week_day INTEGER, model INTEGER, muscle INTEGER, left_milli INTEGER, right_milli INTEGER,
  est_left_milli INTEGER, est_right_milli INTEGER,           -- part estimated from cardio / swimming
  PRIMARY KEY (week_day, model, muscle)) STRICT, WITHOUT ROWID;
CREATE TABLE week_summary (week_day INTEGER, model INTEGER, counted INTEGER, estimated INTEGER, effort_assumed INTEGER,
  intensity_unknown INTEGER, pace_assumed INTEGER, stroke_assumed INTEGER,
  hr_max_assumed INTEGER,                                    -- intensity from an age-predicted HRmax
  skipped_warmup INTEGER, skipped_cardio INTEGER, skipped_swimming INTEGER, skipped_no_volume INTEGER,
  unknown_exercise INTEGER, PRIMARY KEY (week_day, model)) STRICT, WITHOUT ROWID;
CREATE TABLE record_progress (exercise_id BLOB, kind INTEGER, side INTEGER, key INTEGER, model INTEGER, value INTEGER,
  set_id BLOB, session_id BLOB, day INTEGER, estimated INTEGER,
  PRIMARY KEY (exercise_id, kind, side, key, model, day, set_id)) STRICT, WITHOUT ROWID;   -- every improvement
CREATE TABLE personal_record (... same columns ..., PRIMARY KEY (exercise_id, kind, side, key, model)) STRICT, WITHOUT ROWID;
CREATE TABLE day_availability (day INTEGER PRIMARY KEY, model INTEGER, capacity INTEGER, reasons INTEGER) STRICT, WITHOUT ROWID;
CREATE TABLE weight_trend (day INTEGER PRIMARY KEY, model INTEGER, weight_g INTEGER, trend_g INTEGER) STRICT, WITHOUT ROWID;
CREATE TABLE routine_item_index (version_id BLOB, item_id BLOB, exercise_id BLOB, PRIMARY KEY (version_id, item_id)) STRICT, WITHOUT ROWID;
CREATE TABLE cycle_index (day INTEGER PRIMARY KEY, start_day INTEGER, cycle_day INTEGER, context_from INTEGER) STRICT, WITHOUT ROWID;
```

The next-period forecast is not cached: it depends on the day it is asked
on (the context in force, how late the period is), and it is cheap to
compute from `cycle_period` and `cycle_context` (`Store::cycle_outlook`).
The weight projection is computed on demand the same way; only the
smoothed trend is cached.

`cycle_index` maps each day to its cycle and position, so performance by
cycle day is a join on `day`. The learned personal pattern will be one more
table here; `derived.db` is rebuilt from `user.db`, so it needs no migration.

`dirty` is filled from `user.db`'s `local_seq` watermark, never from HLC.

## 6. `catalog.db` (*sketch*, built in CI)

- `catalog_meta(key, value)`: version, schema_version, built_at, signature.
- `source(id, name, license, attribution, url, version, sha256)`.
- `muscle(code PK, parent_code, region, lateral)` — wire codes, independent of
  the Rust array index; subzones are children.
- `exercise(id PK = UUIDv5(slug), slug UNIQUE, modality, cardio_activity,
  movement_mask, equipment_mask, level, status, replaced_by)`; never
  deleted, retired rows point to `replaced_by` (acyclic). `cardio_activity`
  is a `CardioActivity` code, set on cardio rows only; `movement_mask` and
  `equipment_mask` hold `MovementPattern` / `Equipment` codes as bits
  (bit `code − 1`; equipment = everything needed, 0 = body weight);
  `level` a `Level` code.
- `exercise_name(rid INTEGER PRIMARY KEY, exercise_id, lang, name, aliases,
  UNIQUE(exercise_id, lang))` + `exercise_search` FTS5
  (`content_rowid='rid'`, `unicode61 remove_diacritics 2`, `prefix='2 3'`,
  `lang UNINDEXED`), optimized in CI.
  Every exercise has an `en` name (the source's) and an `es` name
  (curated, see §10 "Catalog translations").
- `exercise_target(exercise_id, muscle, role)`: `Muscle` / `MuscleRole`
  codes (curation in §10 "Catalog targets"), `exercise_alternative`,
  `exercise_media`, `exercise_provenance(exercise_id, source_id,
  external_id)`.
- `exercise_step(exercise_id, lang, position 1–255, text, origin, source →
  source.id, PRIMARY KEY (exercise_id, lang, position))` (schema 4): how
  the exercise is done, step by step. `en` rows are the source's own text
  (`origin` `source`); other languages are translations of them,
  `human` (by hand) or `machine` (offline machine translation: allowed by
  the schema, not built, see §10 "Catalog steps"). A language is there for
  an exercise with every step or not at all. No images: the source's are
  not licensed for this use.
- `measurement_kind(code, unit, lateral, min, max, scale)`. Reference
  volume ranges are not a catalog table: they are versioned in code
  (`RangeModel`, `docs/science/volume-ranges.md`) so a catalog update never
  changes why an earlier suggestion fired.
- `food(id, kind, status, replaced_by)` + `food_nutrient(food_id, nutrient,
  amount_100g)` as the only nutrient source; `nutrient(code, unit, name)`;
  `food_name` + `food_search` (same FTS shape), `food_portion`,
  `food_ingredient`, `food_provenance`.
- `off-<cc>.db`: `product(barcode PK, name, brand, quantity, nutrients TLV,
  off_last_modified)` + FTS; license and attribution in `meta`.

## 7. Server (PostgreSQL) (*sketch*)

- Synced tables mirror the device rows with `user_id uuid NOT NULL`,
  **PK `(user_id, id)`**, `server_rev bigint`, `hlc bigint`, `node int`,
  `received_at timestamptz`, `deleted_at timestamptz`, `extra bytea`;
  `day` as `date`; codes `smallint CHECK (x BETWEEN 0 AND 255)` with
  `code_label(domain, code, label)` for analytics; no native ENUMs; no FKs
  between sync roots; composite `(user_id, …)` keys everywhere.
- Revisions: `user_rev(user_id PK, rev bigint, tombstone_horizon bigint)`
  locked by `UPDATE … RETURNING` inside each push transaction — commit-ordered,
  gap-free per user (a global sequence silently drops rows from feeds).
- Own data is pulled per table with `(user_id, server_rev)` indexes, merged
  by rev. Cross-user deliveries (assigned routines / plans, consent mirror)
  go through a small `delivery_feed(recipient, stream, rev, entity, owner, row_id)`.
- LWW enforced in the upsert:
  `ON CONFLICT (user_id, id) DO UPDATE … WHERE (excluded.hlc, excluded.node) > (t.hlc, t.node)`;
  deletes sticky; pushes with `hlc` physical part > `now + 60 s` rejected;
  `push_receipt(user_id, op_id)` (30-day TTL) for idempotency; `user_id`
  only from the auth token; revoked devices refused; per-user rate limit,
  ≤ 500 ops / 256 KB per batch.
- `set_entry_revision(user_id, set_id, hlc, payload, at)` append-only.
- Partitioning from day one: `HASH (user_id)`, 128 partitions, same modulus on
  `set_entry`, `workout_session`, `meal`, `meal_item`, `body_measurement`,
  `suggestion*`; `enable_partitionwise_join`; parents ANALYZEd by cron;
  audit / consent events range-partitioned by month.
- RLS: app role non-owner `NOBYPASSRLS`; `FORCE ROW LEVEL SECURITY`
  everywhere; partitions revoked; views `security_invoker`; every request is
  an explicit transaction starting with
  `set_config('app.user_id', $1, true)`; policies are plain equalities on
  `current_setting(..., true)` (missing = no rows). Professional reads go
  through `SECURITY DEFINER` functions (pinned `search_path`) that check
  consent, write `access_audit`, then set `app.subject_id`. CI test asserts
  every table has policies + FORCE.
- Consent: server command, never LWW. `consent_grant(client_id,
  professional_id, org_id, category, access, data_from, expires_at,
  terms_version, granted_at, revoked_at)` + append-only `consent_event`;
  static category → table map, default deny; read from the primary.
  Categories: training, body, diet, wellbeing (`daily_checkin`), cycle;
  settings and practice (a professional's own notes) are never granted.
  `access` on a cycle grant is *limited* (`cycle_status` only) or *full*
  (every `cycle_*` table); the other categories have a single level.
  Cycle is never included in a "share everything" grant: it is asked on its
  own screen.
  Professional client data is read server-side only, never synced to the
  professional's device. Implemented in migrations `0002_consent.sql`,
  `0003_roles_consent.sql` and `0005_professional.sql`: grants ride on a
  client ↔ professional link the client accepts (§10, `docs/api.md`).
- `client_summary(user_id PK, last_session_at, week_adherence_bp,
  alert_flags, updated_rev)` maintained by an ingest worker for dashboards.
- Field encryption: per-user DEK wrapped by a KMS KEK for free text
  (`note`, names, `suggestion.inputs`), email (`email_enc` + KMS-peppered
  HMAC lookup); destroying the DEK on erasure crypto-shreds backups.
- Erasure: request freezes sync, revokes consents, links and dataset
  inclusion at once; after the grace period, batched deletes per table +
  DEK destruction; documented backup retention window.
- Analytics: separate cluster fed by an export job; random per-user
  pseudonym in a deletable `analytics_subject` table; dates shifted per
  subject, coarsened, free text and external ids dropped; k ≥ 10 per release.
  `cycle_*` tables and cycle fields inside `suggestion.inputs` are never
  exported.

## 8. Sync protocol

1. Push: `POST /sync/push {device_id, proto, hlc_now, ops[op_id, seq, entity,
   row_id, op, hlc, node, payload_ver, tlv]}` in `seq` order.
2. Server: one transaction per batch — receipts, LWW (per row or per field
   group), sticky deletes, bump `user_rev`, write rows + receipts.
3. Response per op: `applied(rev)` | `superseded(rev)` | `rejected(code)`.
   Device deletes by `op_id`; sets `server_rev` only if the row's hlc still
   equals the pushed one; `superseded` triggers a pull first.
4. Pull: `GET /sync/pull?stream&after&limit` →
   `{rows, next, horizon, server_time, min_proto}`; applied in one
   transaction with deferred FKs; remote wins when `(hlc, node)` is greater;
   HLC receive rule advances the local clock; a remote win drops the pending
   outbox entry.
5. Payload: TLV `(tag varint · length varint · bytes)*`, LEB128 varints,
   tags strictly increasing (`crates/store/src/tlv.rs`); tags
   append-only; unknown tags kept in `extra` and sent back unchanged.
   Below `min_proto` a client is read-only until it updates.
6. Bootstrap: on first sign-in the server returns the account key
   (`GET /v1/account`); natural-key ids are rewritten once
   (`attach_account`), then the device pushes its pre-login data and pulls
   from revision 0. Tombstones older than the retention are purged and
   `user_rev.horizon` rises to the newest purged revision; a pull with
   `0 < after < horizon` answers an empty page carrying the horizon and the
   device starts over from 0, erasing its synced rows at or below the
   horizon that did not come back (§10).
7. `failed` outbox rows are permanent and shown to the user; the rest of the
   queue keeps flowing; transient errors back off with jitter.
8. Account deleted → every authenticated request (sync included) and the
   token refresh answer 410 → device wipes. While a deletion is pending
   (30 days) writes answer 423.

## 9. Product rules that shape the data

- Accounts are optional. Without one, data lives only on the device; the app
  offers an encrypted export file (`.myos`, password-derived key, Argon2id)
  that the user stores anywhere and can import on a new device. With an
  account, a new device restores from the server.
- Minimum age 16; no parental-consent flow.
- Professionals read client data online only (server-side, audited); their
  own notes, routines and plans work offline.

## 10. Implementation notes (v1)

Where `crates/store` refines or departs from the sections above.

- **Migrations stay editable until the first release.** Nothing ships yet, so
  `0001`/`0002` are amended in place; after release they are frozen and only
  appended to.
- **Merge granularity.** Header tables (`profile`, `preferences`,
  `workout_session`, `meal`, `routine`, `nutrition_plan`) merge per field:
  every local write restamps `field_hlc` (tag → `(hlc, node, value hash)`)
  for every column of the table, absent ones included, so a cleared field
  beats an older value. Each tag, `deleted_at` included, is an LWW register
  (ties broken by the value bytes): a restore clears `deleted_at` with a
  newer clock and a stale tombstone cannot re-delete it. Other tables merge
  whole rows; a restored row keeps `op = restore` through later upserts
  (`merge::op_after`) so an older tombstone still loses. Rules live in
  `crates/sync-wire` (`merge::resolve`), shared by devices and server.
- **Outbox order.** A coalesced write moves its entry to the end of the queue
  (`seq INTEGER PRIMARY KEY AUTOINCREMENT`, never reused) with a fresh
  `op_id`; writers enqueue a parent after the children it references (meal
  header after its items, routine head after its new version).
- **Restores.** An explicit write to a tombstoned natural-key row
  (`profile`, `preferences`, `profile_goal`) clears `deleted_at` and queues
  `op = restore`.
- **Strict structured columns.** TLV decoders of nutrients and routine
  content reject tags or codes they do not know: the row reads as
  undecodable (or the routine fails to open) instead of losing data when an
  older build rewrites it. TLV varints must be canonical and tag 0 is
  reserved.
- **Meal item generations.** `meal.items_gen` / `meal_item.generation`
  (a replace with the same items keeps the generation and the items, so a
  header-only edit never beats a concurrent item edit)
  (16-byte ids): replacing a meal's items mints a new generation and only
  items of the header's current generation count, so concurrent replacements
  from two devices end with one list, not both. `meal_item.portion_label`
  replaces `portion_id` / `portion_qty_milli`.
- **Extra tables in 0002.** `custom_food` (+ `custom_food_portion`),
  `recipe` (+ `recipe_item`), `nutrition_plan` + `nutrition_plan_version`
  (head + immutable TLV content, like routines), `equipment_profile`
  (+ item, no unique default), `attachment`, `reminder`. No unique index on
  `volume_range_override` or `external_activity`: rows minted under
  different pre-login keys coexist until the login rewrite; reads take the
  newest by `(hlc, node)`.
- **Routine versions.** `routine_version.n` is not unique across devices;
  order by `(n, hlc, node)`. A head whose current version has not synced yet
  reads the newest version present. `Copy` keeps `upstream_id` but no
  `followed_version_id`; only `Follow` tracks the upstream version.
- **Calibration.** `calibration_result` stores `protocol`, `value` and
  `unit` (grams, reps, ms, meters); there is no separate `kind`.
- **`derived.db` (schema 3).** `derived_meta` (schema, watermark on
  `local_seq`, load model, catalog version, heart-rate fingerprint of
  birth year + entered maximum + resting rate), `e1rm(exercise_id, day,
  formula, value_g, session_id, flags)`, `week_volume(week_day, model,
  muscle, left_milli, right_milli, est_left_milli, est_right_milli)` (the
  `est_*` part comes from cardio and swimming, which the UI labels
  "≈ estimado") and `week_summary` (counted and estimated sets; sets with
  assumed effort, unknown 1RM, distance-only timing, no stroke or an
  age-predicted maximum heart rate; sets
  skipped as warm-up, cardio, swimming, no volume or unknown exercise). Refresh recomputes the days touched since the
  watermark (sets, sessions, and every day using a changed user exercise)
  and every week from the earliest of them on, since a new estimate moves
  later intensity references. A different load model, catalog version or
  heart-rate fingerprint, or an unreadable file, rebuilds everything.
- **Weighted load v2 (`LoadModel::WeightedV2`, code 2).**
  Sets of reps and holds are counted exactly as v1 (code 1). Cardio and
  swimming, skipped by v1, get an estimated load:
  `minutes × intensity / 15 × share(activity or stroke, muscle)`.
  Minutes come from `duration_ms`, else the time in `hr_zones`, else
  `distance_m` at the activity's reference pace; intensity from the
  zone weights (0.15, 0.25, 0.35, 0.8, 1.0), else the effort rating
  banded into zones, else 0.3. Muscle shares come from fixed tables per
  `CardioActivity` (`custom_exercise.cardio_activity` and
  `catalog.exercise.cardio_activity`, codes 1 walking … 9 skating) or per
  `stroke` (no stroke = freestyle); a cardio exercise without an activity
  uses its targets. Warm-ups and sets with nothing to measure are
  skipped. Every number is cited and derived in
  `docs/science/cardio-load.md`; changing one is a new model version, and
  the cache rebuilds on a model change. The factors live in code
  (`myos_core::cardio`), versioned with the model, not in a catalog
  `cardio_factor` table: a catalog update must never change history. `SetLoad::is_estimate` and
  `VolumeReport::estimated` carry the "estimate" flag to the UI.
- **Weighted load v3 (`LoadModel::WeightedV3`, code 3).** v2
  plus the average heart rate (`hr_avg_bpm`) of a cardio or swimming set
  without zones, read as a zone against the maximum heart rate: the
  entered `profile.hr_max_bpm`, else Tanaka's `208 − 0.7 × age` from the
  birth year (flagged `heart_rate_max`). With `profile.hr_rest_bpm` the
  average is read on the heart-rate reserve. Precedence: zones, average
  heart rate, effort rating, default. Only sets with an average and no
  zones change from v2, which is why it is a new version. Derivation and
  sources in `docs/science/cardio-load.md` §3.1; references reach the
  engine through `ReferenceLookup::heart_rate_max` (`WithHeartRate`).
- **Weighted load v4 (`LoadModel::WeightedV4`, code 4, the default).** v3
  with a zero `duration_ms` read as no duration: a cardio or swimming set
  with zones and a zero duration loads its time in the zones instead of
  being skipped (`docs/science/cardio-load.md` §3.2). The derived cache
  rebuilds on the model change.
- **Catalog schema 2.** `catalog.db` `schema_version` 2 adds
  `exercise.cardio_activity`; the food-facts files stay at 1 (each file has
  its own `Reference::schema_version`). The pipeline maps the
  free-exercise-db cardio entries to activities (the prowler sprint keeps
  its targets) and adds Myos rows the source lacks: `myos-running`,
  `myos-walking`, `myos-hiking`, `myos-swimming` (Spanish names as
  `human` rows in `es.tsv`).
- **User exercises.** `create_custom_exercise` / `update_custom_exercise`
  take an `ExerciseDraft` (name, modality, cardio activity, targets,
  movement patterns, equipment, level); the activity is refused on
  non-cardio modalities; an unknown activity or level code reads as none,
  unknown mask bits are kept as they are.
- **Catalog schema 3.** `exercise.movement_mask`, `equipment_mask` and
  `level` (`CATALOG_SCHEMA_VERSION` 3; older files are refused). The
  pipeline (`tools/catalog-build/src/tags.rs`) classifies free-exercise-db
  entries: patterns from the name first (lift names say what the lift is:
  "row", "pulldown", "overhead press", "lunge"…), then from `force`,
  `mechanic` and the primary muscles, and a curated table by source id for
  the 42 entries the rules misread or leave unclassified; cardio entries
  are locomotion. Name rules match whole words with an optional plural
  (`row` matches "Rows", not "Narrow"; `hop` not "Wood Chop");
  "close-grip" names a press only when the name is not a curl or an
  extension; "chin" is a vertical pull; side bends and heel touches are
  trunk flexion (lateral); shoulder rotations are isolation. Conditioning
  drills (battling ropes, sledgehammer strikes, mountain climbers,
  burpees) are `MovementPattern::Conditioning` (code 15, appended) and
  nothing else: a sledgehammer swing is no hinge; sled drags stay carries. Dips stay
  horizontal pushes: they train chest and triceps like a decline press,
  and substitutes for a dip should be presses, not overhead work.
  Equipment from the source field (`body only` = none, `other` = Other),
  plus a pull-up bar when the name says pull-up / chin-up / hanging /
  muscle-up, and a bench for free-weight entries named bench, incline,
  decline, lying, preacher or prone. Level: beginner, intermediate,
  expert → advanced. Myos rows: locomotion, beginner, swimming needs a
  pool. `Catalog::active()` lists the non-retired rows.
- **Equipment profiles.** `create_equipment_profile`,
  `update_equipment_profile`, `delete_equipment_profile`,
  `equipment_profiles` (default first), `default_equipment` (`None` until
  the user says what they have: suggestions then do not filter). Synced as
  entity 24 with its items as members.
- **Migration 0003 (`0003_analysis.sql`).** Adds the columns of this
  section to `custom_exercise`, `profile`, `volume_range_override`,
  `suggestion` and `suggestion_response`, and the
  `suggestion_rule_subject` index; payload tags appended
  (`tests/golden/payload_tags.txt`).
- **Reference ranges and analysis.** `myos_core::ranges` (versioned
  `RangeModel::ReferenceV1`: goal × level table, tiers A–D, age ≥ 65,
  overrides, phases incl. the maintenance floor and implicit tapers before
  high / medium priority events) and `myos_core::analysis` (19 rules with
  codes and versions, evidence basis, confidence, estimate flag,
  notification policy, severity band, explanation templates with typed
  parameters, cold start). Every number and threshold is derived in
  `docs/science/volume-ranges.md`. `PhaseKind::Maintenance` (code 6) was
  added for the maintenance floor. `Store::analyze_week(day, today,
  catalog)` reads the cached weeks (call `refresh_derived` first; a week
  missing from the cache counts as untrained), the sessions of the week and
  the four before, `goal_on` the week's last day, the profile, phases and
  events up to two weeks past the week, and the overrides.
- **Recomposition goal and range model v2.** `Goal::Recomposition` takes
  code 7 (`profile_goal.goal`, `suggestion.goal`, `week_range.goal` and the
  `Goal` analysis input are plain codes: no migration, the server only
  relays payloads). A build that predates it reads code 7 as unknown:
  `goal_on` returns no goal (the "no goal" state, never an older goal or a
  crash), and suggestion contexts keep the raw value. `RangeModel::ReferenceV2`
  (code 2) is the default: version 1 plus Recomposition on the Hypertrophy
  rows (`docs/science/volume-ranges.md` §3.6). `week_range.range_model`
  changes for every week on the first refresh after the update, which
  re-derives the cached ranges (same numbers for the six older goals);
  suggestions keep the model they were made with, and the dedupe compares
  `RangeModel::numbers()` (version 2 counts as version 1, whose numbers it
  keeps), so the update alone brings back no answered suggestion.
  `RangeNote::Recomposition`
  (16). Energy and protein guidance per goal is data in
  `myos_core::guidance` (`GuidanceModel::V1`, code 1), computed on demand
  and never stored.
- **Starter routine.** `Store::create_starter_routine(name, content)`
  saves the starter routine of the first day under a natural-key id
  (`ids::natural(user_key, Entity::Routine, ["starter"])`): asking again
  returns the live routine, a deleted one is refused (`NotFound`) and
  `starter_routine()` reports `Absent` / `Live(id)` / `Deleted`. It is an
  ordinary routine otherwise (versions, shares, sessions). `attach_account`
  moves it, its versions, shares and copies' `upstream_id` to the
  account-key id, so every device of the account mints the same routine
  and syncing two of them keeps one. No migration. The plan comes from
  `myos_core::starter` (`docs/science/starter-routine.md`).
- **Range overrides.** `set_range_override` / `delete_range_override` /
  `range_overrides`: one row per muscle, goal and level (natural key, so
  every device and the account rewrite on `attach_account` agree; the
  rewrite now also covers `volume_range_override`). `set_by_user_id` NULL
  = the user, else the professional's account id.
- **Suggestion lifecycle.** `record_findings(analysis, now)` writes one
  suggestion per finding unless the latest live suggestion of the same
  rule and subject still covers it: another goal, level, phase, rule
  version or range model always suggests again; unanswered covers 14 days
  of weeks; accepted waits 14 days; ignored waits 28 days unless the band
  rose; not applicable waits for a new context; snoozed waits for
  `snooze_until`. Only synced rows are read, so devices agree.
  `open_suggestions(now, today)` lists the newest per rule and subject
  that are unanswered or whose snooze ended, for weeks at most 14 days
  back, with the explanation rebuilt from what was stored.
  `answer_suggestion` refuses a snooze without an end (or an end on
  another answer) and stores `context`. `suggestion_answers` reads them
  back.
- **`suggestion.inputs` TLV.** Tag 1 template (`analysis::Template`), 2
  basis, 3 confidence, `100 + InputKey` code for each number (zigzag
  varint: volumes in thousandths, ratios in basis points, loads in grams,
  codes as codes). `Explanation::from_parts(template, subject, inputs)`
  rebuilds the explanation; `store::insights::{encode_inputs,
  decode_inputs}`.
- **`suggestion_response.context` TLV.** Tag 1 Monday of the week of the
  answer (days; the day of `at` on the user's clock, the offset passed to
  `answer_suggestion`), 2 goal, 3 level, 4 phase kind, 5 the
  suggestion's muscle volume that week from the cache (thousandths).
- **Exercise candidates.** `exercise_candidates(analysis, finding,
  catalog.active(), limit)`: the request the finding calls for
  (`suggest::Request::for_finding`), muscles with excess findings added to
  the ones to spare, the default equipment profile, the goal's level, and
  the sessions of the four weeks as familiarity; scoring in
  `myos_core::suggest`.
- **Migration 0004 (`0004_wellbeing_cycle.sql`).** `daily_checkin`,
  `cycle_settings`, `cycle_context`, `cycle_period`, `cycle_day`,
  `cycle_status`, `body_goal` and `profile.somatotype`; entities 25–31,
  payload tags appended. Day-keyed rows use natural ids (`HMAC(user_key,
  entity ‖ day)`, i64 BE like goals; `body_goal` = kind u16 BE ‖ from_day)
  and, like the other natural keys, have no `UNIQUE` index on the day:
  rows minted under two pre-login keys coexist until `attach_account`
  rewrites them (the rewrite covers every table above); reads take the
  newest by `(hlc, node)`. `cycle_settings` has a fixed v8 id. Notes are
  ≤ 500 characters. `cycle_day.symptoms` is a TLV list (tag n = n-th code,
  sorted, deduplicated); codes this build does not know are kept.
- **Check-in and cycle API (`wellbeing.rs`).** `set_check_in`,
  `check_in(s)`, `delete_check_in`; `cycle_settings` / `set_cycle_settings`
  (refused unless the profile is female); `set_cycle_context`,
  `record_period`, `delete_period`, `set_cycle_day`, `delete_cycle_day`
  (refused unless female and tracking on: `Error::CycleUnavailable
  { NotFemale | TrackingOff }`); reads always work. `cycle_outlook(today)`,
  `day_in_cycle`, `cycle_statuses`. `publish_cycle_status(today, days ≤ 45)`
  writes the shareable rows (only changed ones) while a cycle grant exists;
  `withdraw_cycle_status` tombstones them when the last grant ends.
  `delete_cycle_data` tombstones every `cycle_*` row (settings included)
  and clears `cycle_index` at once; check-ins stay. Rules and numbers:
  `docs/science/cycle.md` (`CycleRules::V3`; v1/v2 still computable).
  `Forecast::fertile` / `Outlook::fertile()` carry the estimated ovulation
  day and fertile window (`FertileOutlook::Estimate(FertileWindow)` with
  `estimate = true` and `FertileExplanation::CalendarEstimate`, or
  `Unavailable(NoFertileWindow)`); v3 statuses equal v2's, only
  `rule_version` changes. `shared_cycle_outlook(today)` computes the
  forecast of a client copy without the profile check; the app shows it
  to a professional only under a full cycle grant (`ClientDetail::
  cycle_forecast`).
- **Availability.** `Store::availability(span)` = `AvailabilityModel::V1`
  over check-ins and, for a female profile tracking with "adjust training"
  on, the capacity of logged symptoms (`docs/science/wellbeing.md`).
  `analyze_week` passes the week's check-in availability
  (`check_in_availability`, nothing from the cycle) to the analysis, since
  its findings are stored and synced as training data; the cycle part is
  applied on the device only (`device_findings`, and `open_suggestions`
  hides or softens what it shows; `analysis::adjust_for_capacity`): deficit
  and frequency rules (version 2) soften from 2 low-capacity
  day-equivalents and are dropped from 4. New rule `EffortRising` (20,
  template 18, input keys 35–37); capacity input keys 33–34.
- **Answered suggestions.** `Store::answered_suggestions(now, since)`
  reads the same rows as `open_suggestions` (the newest suggestion of each
  rule and subject since `since`, its latest live answer) and keeps the
  answered ones, a snooze only while it runs, with the explanation rebuilt
  from the stored inputs. No schema change: answers stay in
  `suggestion_response`, appended, one row per answer.
- **Check-in and cycle reads for the screens.** The check-in history and
  the cycle calendar read existing tables (`daily_checkin`,
  `cycle_period`, `cycle_day`, `cycle_context`); moving a period's first
  day tombstones the old natural-key row and writes the new one in one
  transaction (`delete_period` + `record_period`). No schema change.
- **Data categories (`myos_sync_wire::category`).** Every entity belongs to
  one consent / export / deletion group: training, body, diet, wellbeing
  (`daily_checkin`), cycle (`cycle_*`), settings (`preferences`, never
  shared). A limited cycle grant reads only `cycle_status` (entity 30).
  `Store::export_category` returns one RFC 4180 CSV per table and member
  table (live rows, blobs hex, codes as stored); `Store::delete_category`
  tombstones every live row of the group (synced like any delete). The
  export also lists the files attached to live rows (`attachment` table,
  `CategoryExport::attachments` with their bytes); text a spreadsheet
  would run as a formula (`=`, `+`, `-`, `@`, tab, CR first) gets a
  leading `'`. Every CSV the app writes (category export, the private
  notes export, a delivered report) goes through `myos_core::csv`: text
  cells are neutralised that way, values the app formats from numbers
  (a signed change such as `+6 %`) are written as they are.
- **Erasure.** A delete erases the row on the device (`sync::enqueue` with
  `Op::Delete`): data columns become NULL, their default or a neutral
  placeholder that satisfies the checks (`payload::scrub_row`; a test
  inserts a placeholder row into every table), `extra` and members go, the
  natural-key columns stay (the id already says the same to whoever holds
  the key, and the login rewrite reads them), the day it was on goes to
  `derived_touched_day`, its local attachments and unused blob bytes are
  deleted, and the rows that belong to it are tombstoned too
  (`sync::CHILDREN`: a session's sets and external activities, a meal's
  items, a routine's shares and versions no live session or following
  routine uses, a plan's versions, a suggestion's answers). A tombstone
  payload is `deleted_at` and its field clocks with "absent" hashes only
  (`merge::scrub`); a pulled tombstone erases the local copy and is not
  created when the row was never here. A per-field merge whose
  `deleted_at` stays set drops every other field, so a newer edit of one
  field cannot bring deleted data back. A user exercise that live sets use
  is archived instead (`custom_exercise.archived_at`, migration 0008,
  payload tag appended): it leaves the pickers, history keeps resolving it;
  `delete_custom_exercise` returns whether it was erased. Changing the
  profile away from female withdraws the published `cycle_status` rows.
- **Server consent (`crates/server/migrations/0002_consent.sql`).**
  `data_category` and `entity_category` mirror the wire table (unit test
  compares them); `consent_grant` (one live grant per client,
  professional and category; `access` only and always on cycle grants,
  1 limited / 2 full; settings never granted) and append-only
  `consent_event`; `entity_readable(entity, category, access)` mirrors
  `category::readable`. RLS forced. Migration 0003: grants are
  written only through `SECURITY DEFINER` functions owned by the
  migration role, which take the caller from `app.user_id` and the time
  from the database: `consent_grant_create`, `consent_grant_set_access`
  (cycle grants), `consent_grant_revoke` (client or professional),
  `consent_revoke_all` (account erasure); each appends its
  `consent_event`. Triggers refuse deleting a grant, changing anything but
  the access level and a first revocation, any change to a revoked grant,
  and any update, delete or truncate of `consent_event`, the owner
  included. Client and professional read the grants; events are read by
  their client and their actor. Professional reads (service work) must
  check `revoked_at`, `expires_at` and `data_from` of a live grant and
  skip tombstones.
- **`derived.db` (schema 4).** Adds `record_progress` / `personal_record`
  (`RecordModel::V1`, `docs/science/records.md`), `day_availability`,
  `cycle_index` (from each period start to the next, the last one 60 days
  ahead; empty unless the profile tracks) and `weight_trend`. These are
  recomputed whole on every refresh that sees a change (a few rows per
  day; records read every live set once). `derived_meta` also keeps
  `records`, `availability`, `cycle` and `trend` versions: any version that
  differs from the build's rebuilds every table, which then equals a fresh
  build (unit test bumps each key). Suggestions live in `user.db` and keep
  the rule, load, range and model versions they were made with.
- **Records API.** `personal_records(exercise)`, `record_progress(exercise)`,
  `records_of_session(session)` (the "new record" marks).
- **Body goals and weight projection.** `set_body_goal`, `body_goal_on`,
  `delete_body_goal`; `weight_outlook(today)` = `TrendModel::EwmaV1` over
  the weigh-ins of the last 180 days, the weight goal in force and the mean
  energy of days with only detailed meals (≥ 7 days); typed outcomes
  (`NoData`, `TooFewPoints`, `Stale`, goal `Reached` / `Stalled` /
  `WrongDirection` / `OutOfReach` / `Eta`); `weight_trend(span)` reads the
  cache. Method: `docs/science/weight-projection.md`.
- **Nutrition plans and recipes (`nutrition.rs`).** `create_nutrition_plan`
  (header: name, dates, default logging mode; `owner` = the professional,
  `None` = the user), `save_nutrition_plan_version`,
  `update_nutrition_plan`, `delete_nutrition_plan`, `nutrition_plans`,
  `nutrition_plan_on(day)` (live plan whose dates contain the day, latest
  start first). Content TLV (`content.rs`): `1 days[], 2 swaps[], 3 week
  schedule` (seven bytes, Monday first: the day type's `DayKind` code, `0`
  a free day; absent = the day type follows whether a session was logged;
  a schedule naming a day type the plan lacks is refused,
  `PlanError::Schedule`; added after the first plans, so older apps
  refuse such a version whole like any unknown tag); day
  `1 kind (DayKind: training, rest, any), 2 energy_kcal, 3 protein_g,
  4 carbohydrate_g, 5 fat_g, 6 meals[]`; meal `1 id, 2 slot, 3 name,
  4 foods[]`; food `1 source, 2 id, 3 barcode, 4 grams_mg, 5 name`; swap
  group `1 name, 2 foods[]`; unknown tags fail the decode. Planned meal ids
  stay stable across versions; `meal.plan_meal_id` (`Meal::plan_meal`)
  links a logged meal. `diet_adherence(day)`: `PlanContent::day_on(day,
  trained)` — the schedule's day type for the weekday (none on a free
  day), else the training-day or rest-day plan by whether a session was
  logged — targets ±10 % and per-meal outcome
  (`docs/science/nutrition-adherence.md`). Recipes: `create_recipe`,
  `update_recipe`, `recipe`, `delete_recipe`; `RecipeContent::density` =
  ingredient totals over the cooked yield.
- **Migration 0005 (`0005_shares_local.sql`).** `preferences.notifications`
  (`NotificationKind` bits, NULL = every kind, unknown bits kept) and
  `preferences.gym_mode`; `routine_share` (entity 32, training category):
  routine, mode (copy / follow), whether loads travel, SHA-256 of the
  token, created / expires / revoked instants. `share_routine` returns the
  16-byte token once (`ShareToken`, never printed), `revoke_share`,
  `routine_shares`, `shared_content` (current content, loads and load steps
  stripped unless included; never history or body data). Redeeming a token
  is server work.
- **Received routines and transfer bytes.** `receive_routine` stores a
  routine from a redeemed share or a professional's delivery (`Copy` or
  `Follow`, no upstream id, `followed_version_id` = the sender's version);
  `follow_routine_version` saves newer upstream content as the next version
  and moves `followed_version_id` in the same transaction; own edits keep
  it. `StoredRoutine::followed_version` exposes it. `myos_store::transfer`
  encodes and decodes what leaves the database whole: routine content and
  nutrition plan content (the stored version encodings) and a
  periodization (member `n` = phase `n`: start day, end day, kind code,
  volume and intensity multipliers in basis points; unknown fields or
  kinds refuse the whole plan, at most 256 phases). `exercise_names(ids,
  lang)` names custom exercises by their own name and catalog ones in
  `lang`, English when `lang` has none.
- **Reminders (local).** `reminder.rrule` holds an RFC 5545 `RRULE` subset
  written by `myos_core::reminder::Schedule` (`FREQ=DAILY` or
  `FREQ=WEEKLY;BYDAY=…`, with `BYHOUR` / `BYMINUTE`; period reminders as
  the extension part `X-MYOS-BEFORE-PERIOD=<days>`). `add_reminder`,
  `update_reminder`, `delete_reminder`, `reminders`. Never synced.
- **Attachments (local).** Departs from §4.10: the bytes are not separate
  files but `attachment_blob(sha256, bytes)` inside `user.db` (one
  encrypted container under the same key, excluded from backups, carried by
  `.myos` exports; no second key or cipher to manage). ≤ 8 MiB each,
  deduplicated by hash, verified on read. `add_attachment(owner, mime,
  bytes)`, `attachments_of`, `attachment_bytes`, `delete_attachment` (bytes
  dropped with the last reference). Meal photos attach to `meal` rows.
  Deleting the owner row (or its category) deletes its attachments.
- **CSV imports (`myos_core::import`, `imports.rs`).** `parse(text, map,
  units)` reads RFC 4180 CSV (comma, semicolon or tab, BOM tolerated,
  ≤ 200 000 rows, ≤ 64 MiB, ≤ 64 fields per row, ≤ 4 096 characters per
  field) and finds columns by header name (Strong's `Date,
  Workout Name, Duration, Exercise Name, Set Order, Weight, Reps, Distance,
  Seconds, Notes, Workout Notes, RPE`; Hevy-style `start_time,
  exercise_title, set_type, weight_kg, distance_km, duration_seconds`;
  Spanish spreadsheet names), or by a hand-made `ColumnMap` when the
  headers are not recognized. Unit-less weight and distance columns take
  the user's units; decimal commas are read. Rows grouped by start and
  workout name; skipped rows keep their line and problem (date, exercise,
  value, empty, not a set); lines are the file's own, multi-line quoted
  fields and blank lines included. Strong's `Set Order` letters name the
  set kind (`W` warm-up, `D` drop, `F` failure) and its `Rest Timer` rows
  are skipped; a row whose weight, reps, distance and time are all zero is
  empty. Overflowing durations leave the end unknown instead of panicking;
  grouping is linear (hash by start and name). Review: `exercise_candidates_for(names, lang, limit)`
  (user exercises with the same name, then catalog FTS matches).
  `import_workouts(preview, matches, source, file, tz_offset_min)` writes
  in one transaction an `import_batch` (`ImportSource`, file SHA-256,
  status committed) and one session per workout (origin import,
  `import_batch_id`) with the matched sets; unmatched sets are counted,
  sets a session cannot hold (a value out of range) are left out by line
  (`ImportReport::invalid_lines`),
  a workout starting at the same instant as a live session is skipped, the
  same file twice is `Error::AlreadyImported` until `revert_import`
  (sessions tombstoned, batch reverted).
- **Wearable activities.** `record_external_activity` keys
  `external_activity` by `HMAC(user_key, source u16 BE ‖ external id)`
  (rewritten by `attach_account`): the same platform id again returns its
  session; an activity from another platform whose time range overlaps a
  wearable session by at least half of the shorter one
  (`import::SAME_ACTIVITY_OVERLAP`, a convention) is linked to that session
  instead of creating another; otherwise a session (origin wearable, with
  its end) and its sets are created.
- **Routine sessions and adherence.** `start_routine_session(draft,
  version, day)` (origin routine, `routine_version_id`, and the followed
  day's id in `routine_day_id`, the synced column the schema already had),
  `log_routine_set(session, set, item)` (`routine_item_id`),
  `session_routine(session)` (version and day a session follows),
  `live_session` returns `routine_day` too, `routine_adherence(version,
  span)` = `RoutineAdherence::compute`: working sets per item against the
  planned sets (capped per item), days of the routine with any item logged.
  `routine_activity()` per live routine trained: first and latest day, the
  latest session's version and day, session count (the routine list's
  "active" routine and the day that comes next).
- **Routine content: day ids and item notes.** Day records gain tag 3 (the
  day's id, 16 bytes, stable across versions like item ids) and item
  records tag 12 (`note`, text, at most 500 characters). Content written
  before day ids reads each day with `legacy_day_id(index)` (UUID v5 of
  `myos-routine-day-<index>`: the same on every read and device, unique
  inside a routine); the editor's next save writes it out. Duplicate day
  ids are refused like duplicate item ids. The content stays an opaque
  blob to the server (`strip_loads` keeps unknown tags), so no server
  change and no migration. `RoutineContent::problems(name)` (core) names
  what blocks a save (no name, no days, a day without exercises, long
  names and notes, no sets, a reversed rep range); `RoutineDay` holds the
  editor's operations (`push`, `remove`, `move_item` up / down across and
  out of supersets, `move_block` for drags, `group_with_next`, `ungroup`)
  and `planned_volume(lookup)` (set equivalents per muscle the day's
  working sets give, stabilizers excluded: the editor's estimated impact).
- **Routine content: planned weekdays.** Day records gain tag 4
  (`RoutineDay::weekdays`, `core::routine::Weekdays`: Monday bit 0 to
  Sunday bit 6, written only when some day is set, a bit past Sunday is
  refused). Content without it reads as no fixed weekdays (days follow in
  order). The editor (R2) sets them; `RoutineContent::planned_weekdays`
  and `day_on(weekday)` read them; the routine list's active routine takes
  today's planned day first. Opaque to the server (`strip_loads` keeps the
  tag), so no server change and no migration; `tests/sync.rs` carries a
  scheduled routine to another device.
- **Routines a professional sent.** `receive_delivered_routine(name,
  professional, delivery, content)` stores an accepted routine delivery as
  a copy with `owner_user_id` = the professional (a synced column of
  `routine` that was unused); `RoutineSummary::from_professional` reads it,
  so lists tell them from the user's own and from shared links.
- **Migration 0006 (`0006_week_range.sql`).** `week_range` (entity 33,
  training category, natural id `HMAC(user_key, week_day ‖ muscle)`): per
  complete analysed week and muscle, the range in force (range and load
  model, goal, level, phase, source and the professional behind an
  override, min / target / upper) and the volume reached (and its
  estimated part). Written by `record_week_ranges(analysis)` (unchanged
  rows untouched): the outcome next to the range that applied, kept as
  data so personal ranges can be learned even after overrides change.
  While the user has chosen a first day (`Preferences::week_start`, shared
  by every device), recording a week tombstones the rows of overlapping
  weeks that start on another day (`week_day` within ±6 days), so no day
  is counted in two weeks. A first day that follows the region may differ
  between devices: then overlapping weeks are kept, never tombstoned (each
  device would otherwise keep deleting the other's), and readers tell
  them apart by `week_day`.
- **Alerts and substitutes.** `client_alerts(today, catalog)`
  (`AlertModel::V1`: no training, imbalance, weight off track, effort
  rising, diet off plan) and `substitutes_for(exercise, equipment, catalog,
  today, limit)`; rules in `docs/science/alerts.md`.
- **Migration 0007 (`0007_client_note.sql`).** `client_note` (entity 34):
  a professional's own notes about a client, optionally about one of the
  client's rows (`about_entity`, `about_id`). Category `practice` (code 7):
  the professional's own work, never granted, never part of the client's
  data; kept when a client revokes consent. `add_client_note`,
  `update_client_note`, `delete_client_note`, `client_notes(client)`.
- **Proposed periodization.** `myos_core::plan::propose_phases(start,
  event)`: blocks of 4 accumulation weeks and a deload week, 2
  intensification weeks before a high-priority event and the taper the
  ranges apply (14 days high, 7 medium, none low); contiguous, nothing
  stored until the user or professional saves the phases they keep.
- **Reads.** Multi-statement reads (`sessions_in`, `meals_in`) run in one
  read transaction. Rows with unknown codes, out-of-range values or invalid
  instants are counted as undecodable, never fatal; body measurements are
  re-validated on read.
- **Sync client (protocol 1, payload layout 1).**
  - Payload tags: 1 `deleted_at`, 10.. data columns in `crates/store/src/spec.rs`
    order (pinned by `tests/golden/payload_tags.txt`, append-only), 999
    reserved for `field_hlc`, 1000 aggregate members (list of member TLVs,
    unknown member tags kept in the member's `extra`), > 1000 reserved. An
    absent tag on a `NOT NULL DEFAULT` column means the default.
  - Nothing is pushed before `attach_account`, which rewrites natural-key ids
    with the account key and bumps `id_epoch`. On that first attach to an
    existing account (`AccountOrigin::Existing`) the profile and
    preferences written before it (onboarding on a new device, defaults)
    get zero field clocks: every field the account already holds wins the
    per-field merge and fields it never had keep this device's value. An
    account the sign-in created (`AccountOrigin::Created`, from
    `SignedIn.created`) keeps the device's clocks: those values are the
    account's first and beat the defaults of devices that sign in later. Day logs (`daily_checkin`,
    `cycle_day`) and goals keep ordinary last-writer-wins: an entry logged
    on the new device before signing in is a real, later edit.
  - The first write of a natural-key or singleton row is a `restore` (it may
    exist tombstoned on the server).
  - Pull: the server is the authority. A row without an unpushed local change
    is applied as is; with one, deletes win unless restored, otherwise the
    greater `(hlc, node)`; the winner drops the local outbox entry. A pulled
    row equal to the local one only records `server_rev`. A per-field merge
    that keeps local values re-queues the merged row under a fresh `op_id`
    (outbox hlc never goes back); one with the remote's values takes the
    remote row.
  - Push answers: `applied` records `server_rev` (the server stored the op
    as sent); `merged` (stored after merging other devices' fields) and
    `superseded` do not, the stored version arrives by pull. `rejected`
    codes (`myos_sync_wire::protocol::reject`): `FUTURE_CLOCK` (at least
    60 s; at the third refusal of an op its row clock and the field clocks
    ahead of the server take a fresh clock from the server's time, the
    device's `hlc_last` comes back too when it is ahead, and the op goes
    again at once: `SyncReport::restamped`) and `STORED_UNREADABLE` are
    queued again with backoff,
    `REPLAYED` goes again at once under a fresh `op_id`, `QUOTA` (the
    account's storage is full) is queued again and shown
    (`Store::outbox_over_quota`, `SyncStatus::storage_full`); any other code
    keeps the entry as failed (`state = 2`), counted by
    `Store::failed_outbox` and shown with the pending ones before an
    erase.
  - Each pulled row is applied in a savepoint; unknown entity, undecodable
    payload or a failed constraint sends it to `sync_quarantine` (with op,
    hlc, node) and marks local changes of that row as failed "needs update";
    the cursor still advances. Every `sync_once` first replays the
    quarantine in revision order (an updated build reads what an older one
    set aside); applying a row this build reads, by replay or by pull,
    returns that row's "needs update" entries to the queue so they compete
    in the merge, and such entries whose row is no longer set aside are
    queued again (or dropped when a newer pending entry carries the row).
  - Server restored from a backup: push and pull answers carry the data
    epoch (`x-myos-epoch`, kept in `sync_state.server_epoch`, migration
    0015) and a pull whose cursor is above the account's revision carries
    `x-myos-cursor-ahead` (`Transport::marks` → `ServerMarks`). A changed
    epoch or a cursor ahead queues every row again (live rows as upserts,
    tombstones as deletes, so a delete the server kept still wins), clears
    `server_rev`, reads the feed from 0 without erasing rows that do not
    come back, and pushes again in the same `sync_once`
    (`SyncReport::rolled_back`). The first epoch seen is only recorded; a
    changed one is recorded in the same transaction as the requeue, so a
    requeue that fails is detected again next round.
  - Remote applies bump `local_seq`; a row leaving a `day` records it in the
    local `derived_touched_day` so the derived cache recomputes it.
  - Clock: offset to the server clamped to ±24 h; remote clocks more than
    5 min ahead are not adopted. `min_proto > PROTO` sets `read_only` and
    stops applying pulls until an update clears it.
  - Transport failures requeue in-flight entries with exponential backoff and
    jitter (an explicit restore survives the requeue); entries left in flight
    by a crash are requeued at open.
- **Key storage.** The app keeps the 32 raw key bytes in istmo-secure-storage
  (namespace `myos`, key `database-key`: Android Keystore AES-GCM files under
  `noBackupFilesDir`, iOS / macOS data-protection keychain
  `after-first-unlock-this-device-only`, DPAPI files on Windows, Secret
  Service on Linux; `src/shell/secrets.rs`). A key found only in the
  credential store of earlier builds (`crates/vault`, below) is moved on
  the first open: stored, read back, then deleted there. A value that
  cannot be decrypted (`Corrupted`) or is not 32 bytes counts as lost. Where
  the plugin reports itself unavailable (unsigned macOS build, no Secret
  Service collection) the vault keeps serving.
- **Earlier key storage (`crates/vault`).** `keyring-core` with one store per target:
  Secret Service (zbus) on Linux/BSD, legacy Keychain on macOS (needs a
  stable signing identity, or each update prompts), data-protection Keychain
  with `after-first-unlock-this-device-only` on iOS, Credential Manager with
  `persistence = Local` on Windows, Android `SharedPreferences` encrypted by
  a Keystore key (no StrongBox request, no user auth; needs `ndk-context`,
  so processes without an activity must not open it). The key is stored as
  hex (some stores keep only UTF-8). A stored value that cannot be decrypted
  or decoded counts as lost.
- **Opening without losing data (`src/storage.rs`).** The key decision runs
  under an exclusive lock on `database/.open.lock`, so two processes
  starting at once cannot both create a key. Database files are never
  deleted on a key signal: a lost or missing key with files present, or a
  stored key that does not open the file, moves the files (and
  `user.db.key-id`) to `database/lost-<unix ms>/` (journals before
  their database; a move that fails puts the moved files back and fails
  the open) and starts a new database (`Reset::KeyLost`; `Reset::Unreadable` when the recorded
  fingerprint says the key is the file's own, i.e. the file is damaged).
  `user.db.key-id` holds `DatabaseKey::fingerprint` (16 hex digits of a
  domain-separated SHA-256 of the key) and is rewritten after every
  successful open. An empty secure store with an unreachable vault
  (`StoredKey::Unconfirmed`) and an existing file is
  `StorageError::KeyUnreachable`; secret stores that fail or are
  unavailable are errors too. In every error case nothing is touched: the
  app starts with the database closed, every screen is replaced by the
  "Your data can't be opened" state, and "Try again" calls
  `App::reopen_database` (`StoreOpener::open_primary`), which also starts
  syncing a signed-in account.
- **Database location.** Android `istmo::path::state_dir()` (=
  `noBackupFilesDir`), elsewhere `data_local_dir()`, under `database/`.
  Backups: Android `res/xml/data_extraction_rules.xml` + `backup_rules.xml`
  exclude the wrapped key (`sharedpref/keyring-default.xml`); iOS / macOS
  flag `database/` with `NSURLIsExcludedFromBackupKey` on every open
  (`crates/backup`).
- **Reference files (`catalog.rs`).** `catalog.db` and one `off-<cc>.db`
  attach as `catalog` / `off` through a percent-encoded
  `file:…?mode=ro&immutable=1` URI with `KEY ''`; both carry
  `schema_version` and `version` in their meta table; a file whose schema
  this build does not read (`Reference::reads`: catalog 3–4, food facts 1)
  is refused and left detached. Detach flushes the statement
  cache first; `replace_reference` = detach, `rename`, attach (signature
  checks belong to the downloader). Schemas ship as `CATALOG_SCHEMA` /
  `FOOD_FACTS_SCHEMA` for the pipeline. `Store::catalog()` loads every
  exercise (retired too) into a `Catalog: ExerciseLookup` for
  `refresh_derived`; searches are FTS5 prefix matches per word (quoted, so
  user input never reaches FTS syntax), active rows only, bm25 order.
- **Catalog pipeline (`tools/catalog-build`, workflow `catalog`).** Pinned
  sources checked by SHA-256: free-exercise-db (commit f00c92c, Unlicense;
  images never used), USDA FDC Foundation 2026-10-29 + SR Legacy (CC0;
  Foundation wins on equal names), Open Food Facts daily export (ODbL /
  DbCL, one `off-<cc>.db` per country, one streaming pass). Ids: UUIDv5 of
  `https://myos.app/catalog/exercise:<slug>` / `food:fdc:<fdcId>`. Names:
  the source's English plus the translations below (the store falls back
  to English). Version = UTC `YYYYMMDDHH`. Output files are
  journal-less, FTS-optimized, integrity- and FK-checked, then opened by
  the app's store in a smoke test. `manifest` (file, schema, version,
  size, SHA-256) is signed with ed25519. Jobs: `build` (cargo, read-only
  token, no secrets) → `sign` (OpenSSL only, `catalog-signing` environment
  holding `CATALOG_SIGNING_KEY`, main only; the key must match the app's
  `PUBLIC_KEY`) → `publish` (write token): `catalog-v<version>` and the
  moving `catalog` release (files before manifest). Food facts kept from a
  previous run are re-verified against its signed manifest before
  re-signing. Actions in this workflow are pinned by SHA.
- **Catalog translations (`tools/catalog-build/translations/`).**
  `<lang>.tsv` rows `id, English source, translation, origin`; the build
  inserts them as names of that language with the English name as alias
  (English searches still match), only while the English source is
  unchanged. Origins: `glossary` = composed from a curated glossary,
  recomputed every run. Exercises come from `glossary-<lang>.tsv` (move
  + target + adjectives inflected for the move's gender/number +
  postures, never inflected because they describe the person: "Curl
  femoral acostado" + equipment; a modifier or equipment the move already
  says is not repeated). A name
  the glossary cannot say is left to a `human` row: an uncovered word, two
  moves not joined by "and" ("Clean Deadlift" is a deadlift, not "clean
  and deadlift"), or two targets. General MT mangled gym jargon ("Dumbbell
  Lunges" → "Tonta los pulmones"), so exercises never use it. Foods are
  composed segment by segment (USDA names are comma-separated segments
  from a closed vocabulary) from `glossary-food-<lang>.tsv`: `noun`
  (sets gender/number), `adj` (masculine singular, first word inflected
  for the latest noun: "Carne de res, molida, cruda", "Manzanas, crudas,
  con piel"), `fix` (never inflected: "sin sal", brands, US cut names in
  parentheses), `drop` (USDA bookkeeping such as "Includes foods for
  USDA's Food Distribution Program"), `pattern` (regular expression for a
  whole segment); keys may span segments ("cheese, cottage"), a trailing
  parenthetical is looked up on its own, segments in capitals (brands)
  stay, commas inside parentheses do not split. Units become metric and
  Spanish notation ("trimmed to 1/8\" fat" → "con 3 mm de grasa", "80
  proof" → "40 % vol.", "1,5 %"). A food whose every segment is covered
  is `glossary`; otherwise the missing segments go through offline Argos
  Translate en→es (OPUS data, CTranslate2, pinned by SHA-256, no network
  API) and the row is `machine` (segments an earlier run translated are
  reused, so the model only sees new ones). General MT turned "gin" into
  "principio", "shortening" into "acortamiento" and "proof" into
  "pruebas", so the glossary covers every segment of the current catalog
  and MT is only a fallback for new source names. `human` = never
  overwritten (not by a rerun, a glossary change or a changed English
  source; the build skips a human row whose source changed until someone
  updates it): every exercise the glossary cannot compose (and the ones it
  composes badly) has one, so every exercise has a Spanish name (smoke
  test `every_exercise_has_a_spanish_name`), and so do the foods people
  log most (staples, meats, fish, eggs, dairy, grains, legumes, fruit,
  vegetables, nuts, oils, drinks, supplements), written as natural names
  ("Pechuga de pollo, sin piel, asada al horno"). Vocabulary is the
  neutral one: Latin America first, still clear in Spain; the term most of
  Latin America shares, or the general one when it has none, and always
  the same one. Exercises: "acostado" (not "tumbado"), "arranque" (not
  "arrancada"), "mancuerna", "polea", "jalón", "kettlebell", "en prono" /
  "en supino". Foods: jugo (not zumo), papa, frijol, maní, aguacate,
  fresa, piña, durazno, albaricoque, arveja, camote, calabaza, tocino,
  crema de leche, mantequilla, manteca vegetal (shortening), leche
  descremada / semidescremada, carne de res, camarón, pastel (cake), tarta
  (pie), galletas saladas (crackers), palomitas de maíz, soya, golosinas,
  marañón (cashew), remolacha, plátano (banana) / plátano macho (plantain);
  US meat cuts keep their US name in parentheses when Spanish has no
  shared one ("pierna (round)", "bife ancho (rib eye)"). Languages:
  English and Spanish
  (the product spec lists no other). `translate.py` writes them; workflow `catalog translations`
  (dispatch, monthly, push on pipeline, glossary or translation changes)
  regenerates its PR branch from the current main (a run with nothing to
  propose closes a leftover PR, so an old branch cannot bring old output
  back), and `translate.py check` refuses a table that drops or rewrites a
  human row of main as it is at push time; merging it rebuilds the
  catalog.
- **Catalog steps (schema 4).** `CATALOG_SCHEMA_VERSION` 4 appends the
  `exercise_step` table and nothing else, so `CATALOG_MIN_SCHEMA_VERSION`
  stays 3: a schema 3 file (the published one before this change, or a
  bundled one) still attaches and `Store::exercise_steps` answers `None`
  for it (the UI says the steps come with an update); the updater
  (`src/reference.rs`) takes any readable schema that is newer by version.
  `exercise_steps(id, lang)` returns the steps in `lang` or, when it has
  none for that exercise, in English (`Instructions { lang, steps }`,
  empty steps = none for the exercise; steps of an origin this build does
  not know are left out). The pipeline reads free-exercise-db
  `instructions` (never its images): whitespace collapsed, a typed-in
  step number ("6. ") removed, the only image reference ("as pictured",
  `Side_Wrist_Pull`) edited out, and steps that only say to repeat for the
  prescribed repetitions dropped (they carry no technique; "switch arms
  and repeat" stays). Myos' own rows (`myos-running`…) have no steps: the
  pipeline writes none rather than invent them. 3112 English steps for 748
  of the 757 exercises (the rest have no source steps); the source has no separate cues or common-error fields, so
  steps are the only content (no cue is derived).
  Spanish: `translations/steps-es.tsv` rows `exercise id, position, English
  source, translation, human`; the build gives an exercise its Spanish
  steps only when every English step has a row with its current text (a
  changed or grown source shows English until the rows are updated). 81
  exercises (326 steps) are written by hand, tuteo and imperative, faithful
  to the source including its tips: the staple lifts of common beginner
  and intermediate programs (barbell, dumbbell, machine and body-weight
  squats, lunges, step-ups, leg press and hack squat, leg extension and
  curls, calf raises, deadlift variants, hip thrust and bridges, back
  extension, flat / incline / close-grip presses, flyes, pec deck,
  push-ups, dips, overhead presses, lateral / front / rear raises, face
  pull, upright row, shrugs, pull-ups, chin-ups, pulldowns, barbell /
  dumbbell / cable / T-bar / inverted rows, straight-arm pulldown, curls,
  triceps pushdowns and extensions, kickbacks, plank, crunches, hanging
  leg raise, cable crunch, ab wheel, Russian twist, Pallof press,
  mountain climbers) and every exercise the Penpot screens name. Treadmill
  and machine cardio entries are left in English: their source text is
  mostly calorie claims, not technique. The pinned offline model (Argos
  en→es, the one foods use) was tried on every remaining step and
  rejected: it mixed usted and tú and mistranslated gym terms into wrong
  or offensive Spanish ("shoulder blades" → "cuchillas del hombro",
  "jerking" → an obscenity, "kettlebell" → "hervidor"), so no `machine`
  step is built and the rest stays English with a note in the app. Smoke
  test `steps_come_in_english_and_by_hand_in_spanish`.
- **Resumable downloads.** `Source::download` keeps received bytes in
  `<dest>.download` with `<dest>.download-sha256` naming the entry; the
  next call sends `Range` (a `206` with the matching `Content-Range`
  appends, a `200` restarts), per-read 60 s timeout instead of a global
  one, whole-file size + SHA-256 before acceptance (mismatch starts over).
  The app retries 15 min after an interrupted download, 24 h otherwise.
- **Catalog triggers.** `catalog` runs on dispatch, weekly (Mon 05:00
  UTC, OFF refresh) and on pushes to main touching the pipeline,
  translations or catalog schema.
- **Catalog targets.** free-exercise-db muscles map to `Muscle`:
  "shoulders" is the front deltoid unless the name says rear-delt work
  (rear, reverse fly, face pull, back fly, pull apart, row to neck, bent
  over lateral); "abdominals" are the obliques in side and rotational
  trunk work (side bend, oblique, twist, wood chop, cable lift, heel
  touch, side bridge, windmill, …), with the abs added as secondary.
  `ROLE_FIXES` corrects source roles that are plainly wrong, by source id:
  presses filed under triceps (powerlifting / reverse-band bench, floor
  presses, supine chest throw) are chest-primary, triceps-secondary;
  jumps filed under hamstrings are quadriceps-primary; the cable hip
  adduction targets the adductors. A fix naming an id the source lacks
  fails the build. Side raises and upright rows ("lateral raise", "side
  lateral", "upright", "low-pulley deltoid raise", after the rear-delt
  hints) credit the lateral deltoid (`Muscle::LateralDeltoids`, code 2000,
  appended after the 19 map regions, tier B; the body map still draws one
  deltoid outline per view, so the lateral head has no outline of its
  own).
- **First catalog (bundled).** `assets/catalog/` (`[[assets]]` in
  `istmo.toml`, not committed) is filled before each release build by
  `.github/scripts/fetch-catalog.sh`: the newest `catalog-v<version>`
  release whose catalog schema equals `CATALOG_SCHEMA_VERSION`; while none
  of that schema is published yet, the newest one the build still reads
  (`CATALOG_MIN_SCHEMA_VERSION` up to it, read without what the newer
  schema added, with a warning in the job log), so raising the schema does
  not block a release until the catalog workflow runs
  (`.github/scripts/catalog-pick.sh`, pinned by
  `crates/store/tests/release_catalog.rs`). The moving release may carry a
  newer or older schema and is never taken. Signature and hashes are
  verified (`.github/scripts/catalog-sig.sh`, same bytes as the Rust
  verifier, pinned by a test). No readable catalog or no `PUBLIC_KEY` fails
  the release. `just catalog` builds one locally from the pinned sources
  with an unsigned manifest for development. About 7 MB uncompressed
  (8 070 foods, 757 exercises).
- **App reference files (`src/reference.rs`).** On start the bundled
  `catalog.db` replaces the installed one when its manifest verifies
  against `PUBLIC_KEY` (release builds refuse an unsigned or forged
  manifest; debug builds accept it, for `just catalog`), the file matches
  the manifest's size and SHA-256, its schema is the one this build
  reads, and it is newer. A background thread fetches the signed manifest and downloads
  newer files (size + SHA-256 checked, `.part` then rename); the UI loop
  calls `App::poll` to swap them in on its own connection; a file that
  does not attach (newer schema, damage), or a catalog missing an exercise
  the history uses (`exercise_ref`, sets' catalog ids), is dropped and the
  current one stays (with no current file such a catalog is still taken:
  one that misses a few exercises beats none); a rename that fails
  re-attaches the current file. A sync connection whose reference files do
  not attach logs it and syncs anyway (the summary, which needs the
  derived caches, is skipped); derived caches built with a catalog that is
  gone stay as they are and screens show their no-catalog state. Entries of another schema are skipped. `poll` re-checks every
  24 h and after a country change during a check. An empty `PUBLIC_KEY`
  turns remote updates off.
  Food facts follow `App::set_food_facts_country`.
- **App sync (`src/sync.rs`).** The account (server, user, token, account
  key) lives in the credential store (`sync-account`); `MYOS_SYNC_ACCOUNT`
  (`server|user|token|key-hex`) is a development fallback. A `myos-sync`
  thread opens its own connection (`storage::open_secondary`, with the
  catalog attached and the region's week start re-applied before each
  round; `Store::refresh_derived` refuses a catalog-less rebuild of a cache
  built with a catalog) and runs
  `sync_once` every 5 min or on `App::request_sync`, backing off 30 s → 30
  min on failure; a refused token stops it with `SignInRequired`.
- **Sync server (`crates/server`).** axum + `tokio-postgres` / deadpool.
  Opaque store: `sync_row(user_id, entity, row_id, op, hlc, node, rev,
  payload_ver, payload)`, gap-free per-user `rev` from `user_rev` taken in
  the push transaction and locked before any row (pushes of one user run
  one at a time: no lost update on new rows, no deadlock, revisions commit
  in order; `UNIQUE (user_id, rev)`), `push_receipt` per op id with a
  digest of the op (a reused id with other content is rejected as
  `replayed`; `future_clock` answers are not remembered), purged after 30
  days under `app.maintenance` policies (read + delete: a `DELETE … WHERE`
  needs the rows visible). Row-level security forced on every table, keyed
  by `app.user_id` set per transaction with statement / lock / idle
  timeouts; the server role is not a superuser. Everything stored must stay
  mergeable: entity and payload version in range, TLV and field clocks
  decodable, row and field clocks ≤ 60 s ahead, payloads ≤ 1 MiB; a merge
  error rejects the op instead of failing the batch. ≤ 500 ops per push;
  pull pages ≤ 1000 rows and ~6 MiB of payload (under the 8 MiB message
  limit). A merged row that would exceed those limits is refused
  (`too_large`), and a stored row this build cannot read refuses the op
  (`stored_unreadable`, 5) instead of failing the batch. Tombstones are
  stored without data (`merge::scrub`). HTTP: the bearer token is checked
  before the body is read and before a shared slot is taken; each user has
  at most 4 requests in flight (`429` past that), 64 run at once across
  every route, a body must arrive within 10 s, 30 s per request. Roles:
  the migration role owns the schema (`MYOS_MIGRATE_URL`, migrations run
  at start when set); the server connects as a member of `myos_runtime`
  (`MYOS_DATABASE_URL`) and refuses to start as a superuser, a BYPASSRLS
  role or the tables' owner, or on an unmigrated schema
  (`Db::check_runtime`). The runtime role may read and write `sync_row`,
  `user_rev` and `push_receipt` (under RLS) and only read the consent
  tables. A database on another host is reached over TLS (rustls, Mozilla
  roots plus `MYOS_DATABASE_CA`), `sslmode` raised to `require`; plain
  connections only to a unix socket or loopback. Erasure: `POST
  /v1/erase?category=<code>` replaces every row of the category with a
  tombstone without data (server node 0, clock past every stored one, new
  revision), so devices pull the deletes and older writes lose;
  Account deletion is scheduled with a grace period and purged by a job
  (next bullet); grants and their history stay as the consent record (ids
  and times, no health data). Each applied migration keeps the SHA-256 of
  its text; a changed one stops the server.
  Messages are TLV (`sync-wire::message`) over `POST /v1/push` and
  `GET /v1/pull`; auth is an `Authenticator` over sessions (static
  `MYOS_DEV_TOKENS` also accepted behind the `dev-auth` feature only). Client transport:
  `crates/sync-http` (ureq + rustls with webpki roots; plain `http://` only
  to loopback, so the token never travels in clear; the URL is parsed,
  and user info, a query or a fragment is refused). Typed projections
  for the professional panel and analytics read from `sync_row` later.
  `tests/e2e.rs` runs two devices against a throwaway cluster from the
  devshell (`initdb` / `pg_ctl`).
- **Server services (migrations 0004, 0005; `docs/api.md`,
  `docs/server.md`).** JSON types in `crates/api` (`myos-api`, serde),
  client `myos_sync_http::api::ApiClient`.
  - *Identity.* `account(user_id, account_key, id_epoch, deletion_*,
    deleted_at)`, `identity(kind, subject)` unique per kind and subject:
    the provider `sub` (Apple, Google) or the hex HMAC-SHA256 of the
    normalised address under `MYOS_AUTH_SECRET` (no address stored).
    ID tokens: RS256 only, JWKS cached 6 h and refetched (at most once a
    minute) for an unknown `kid`, exact `iss`, `aud` among the configured
    client ids, `exp` / `iat` with 60 s of skew, and a server nonce
    (`auth_nonce`, SHA-256, 10 min, single use) carried as is or as its
    SHA-256 hex (Apple). Browser codes are exchanged server-side (Google
    client secret; Apple ES256 client secret signed with the `.p8` key).
    Mailed codes: 6 uniform digits, stored as HMAC(address hash ‖ code),
    compared in constant time, 10 min, 5 tries, 5 per address an hour.
    Sessions (`auth_session`) per device: access token 15 min and refresh
    token 60 days, both 32 random bytes stored as SHA-256; every refresh
    rotates both and keeps the old refresh hash (`auth_refresh_used`); a
    used one presented again ends the session (reuse detection). Sign-out,
    sign-out everywhere, removing another device, linking and unlinking
    identities (never the last; an identity of another account is
    `identity_in_use`). Rows are reached by their owner or under
    `app.scope = 'auth'` (sign-in before a caller is known).
  - *Account lifecycle.* A deletion request revokes every link, grant,
    membership and invitation at once and freezes writes (`423`) for 30
    days; cancel unfreezes (ended consents stay ended). The purge job
    deletes the account's synced rows category by category, receipts,
    revision counter, summary, deliveries, shares, invitations,
    professional profile and identities; sessions stay revoked with reason
    "account deleted" (device name cleared) so every device gets `410`;
    the account row stays as a marker without its key. `GET
    /v1/account/export` returns what the server keeps besides synced rows.
  - *Row dating.* `sync_row.day`, `parent_id` and `deleted` are computed
    on every write from the payload (`myos_sync_wire::dating`, pinned
    against the store spec; `deleted` = `deleted_at` present, since a
    per-field merge stores a tombstone with op 1). `entity_dating` mirrors
    the dated entities for SQL.
  - *Professionals and organizations.* `professional`, `organization`
    (seat and client limits as data), `org_site`, `org_member` (owner /
    admin / trainer), `org_invite` (token hash, uses, expiry; only owners
    invite admins; an invitation works only while its maker may still give
    its role; demotion or removal revokes it; a removed member rejoins only
    through an invitation made after the removal), `client_invite`
    (single use), `client_link` (one live link per client and
    professional; ending it revokes its grants; removing a member ends
    their links through the organization). Grants now carry `link_id` and
    are created only on a live link of the caller.
  - *Professional reads.* `pro_client_rows` (`SECURITY DEFINER`): rows of
    entities readable under a live grant on a live link, no tombstones,
    dated rows (or members of dated rows) only from the grant's
    `data_from` (unknown day = hidden), keyset by revision, byte-capped;
    one `access_audit` row per call (actor, client, categories, rows).
    Owner-only `sync_row` policies repeat the grant check. Summaries
    (`client_summary`, published by the device) are cut per category and
    audited per client. Aggregates per organization count clients of
    live links whose training summary a member may see.
  - *Deliveries.* `delivery`: a professional with a live grant of the
    kind's category sends a routine, nutrition plan, periodization or
    comment; the client accepts or dismisses, the professional withdraws;
    answered once (trigger).
  - *Shares.* `share_index(token_hash → owner, share, routine)` kept by the
    push from `routine_share` rows; `share_resolve` reads the owner's share,
    routine and versions through an owner-only policy; the server strips
    loads (`myos_sync_wire::share::strip_loads`, pinned against
    `RoutineContent::without_loads`); `share_use` / `share_redemption`
    count one use per account under the owner's limit.
  - *Operations.* `/health`, `/ready`, request ids, per-address and
    per-account token buckets, per-account requests in flight, body limits,
    jobs under advisory locks (`docs/server.md`). Tombstone purge raises
    `user_rev.horizon`; `myos_store` resyncs below it (`RESYNC_STREAM`
    1001 marks a resync in `sync_cursor`, seen rows in a temp table, rows
    at or below the horizon that did not come back are erased as a pulled
    tombstone would).
  - *Panel tools (`0008_pro_tools.sql`).* `client_invite.code_hash`
    (HMAC-SHA256 of the normalised short code under the auth key, unique),
    `suggested_name` (the name a mailed invitation offers) and `emailed`
    (counted for the 100-a-day limit; the address is never stored);
    `client_invite_preview` / `client_invite_accept` find an invitation by
    token or code hash. `client_summary.alert_details` (the analysis rule
    behind an imbalance) and `alert_since` (when the server first saw each
    alert, kept while it stays in later summaries), eight weeks of
    adherence. `alert_response(professional, client, kind, raised_at,
    resolved_at)` appended by a trigger on `alert_resolution` (own reads
    only). `delivery.report_categories` (kind 5 only): the insert policy
    needs a live grant of every one of them besides training.
    `org_dashboard(org, site, days)` takes the period (30, 90, 180, 365),
    reports `clients_seen`, imbalances by rule and each member's mean
    response time.
  Tests: `crates/server/tests/{e2e,identity,account,professional,pro_tools,shares}.rs`
  against a throwaway cluster, with an attacker case per rule.
- **Windows build.** `openssl-src` builds MSVC targets with `nmake`, so
  Windows uses `bundled-sqlcipher` against a static libcrypto from
  `nix/openssl-msvc.nix`: OpenSSL's Unix makefile with a `mingw64`-derived
  config, clang's GNU driver targeting the MSVC ABI against the xwin SDK,
  `no-asm`, crypto only, archive installed as `crypto.lib`.
  `nix/windows.nix` points `X86_64_PC_WINDOWS_MSVC_OPENSSL_{LIB,INCLUDE}_DIR`
  at it and links ws2_32 / crypt32 / advapi32 / user32 / bcrypt. The exe
  (static CRT) imports only system DLLs. Not yet run on a Windows machine.
- **Exports, passphrases, logout.** `.myos` = the whole `user.db` copied by
  `sqlcipher_export` under a passphrase (SQLCipher KDF: PBKDF2-HMAC-SHA512,
  600 000 iterations, the file's own salt — replaces the Argon2id note in
  §9; no extra crypto dependency). `cipher_compatibility`, `kdf_iter`,
  `auto_vacuum` and `user_version` are set on the export explicitly.
  Import opens it with the passphrase, copies it into a new file under the
  device key, rotates `device_id` / `node`, clears the quarantine and keeps
  the outbox (re-sent ops are answered by receipt). Passphrases have at
  least 8 characters and may not look like an `x'…'` raw key. A
  passphrase-unlocked `user.db` (no credential store) keeps a random raw key
  for `derived.db` in `local_secret`, so opening runs the KDF once;
  `Store::rekey` moves between passphrase and device key. Logout drops the
  stored key first, then deletes `user.db*` and `user.derived.db*`.
- **Session feeling.** `workout_session.feel` (in `0001_training.sql` from
  the start, payload tag 19 of entity 1, pinned in
  `tests/golden/payload_tags.txt`) holds a `myos_core::session::Feeling`
  code: 1 Liviano (`Light`), 2 Bien (`Good`), 3 Duro (`Hard`), 4 Al límite
  (`AtLimit`), pinned in `crates/core/tests/codes.rs`; NULL = unanswered.
  The column already existed, so no new migration; its `CHECK (1..5)`
  leaves room for one more code before a migration would have to widen it.
  `Store::set_session_feeling` writes it (`NULL` clears) and the per-field
  merge keeps it apart from `ended_at` or `note` edited on another device.
  `sessions_in` returns `SessionsRead::feelings`; a code a newer build
  wrote stays stored and reads as unanswered. The server stores the row as
  an opaque payload (`sync_row`), so nothing to mirror there; a
  professional with the training grant sees it with the session.
  **History only, on purpose:** no model reads it. `docs/science/wellbeing.md`
  bases capacity on the daily check-in's self-reported wellness (Saw et al.
  2016; Hooper and Mackinnon 1995) and `docs/science/volume-ranges.md` reads
  effort per set (RIR / RPE); neither documents a whole-session rating as
  an input, so it does not change capacity, ranges or suggestions.
- **Training habits.** What the user trains and how often (onboarding O3,
  settings) moved from the device setting `training-habits` to the synced
  preferences: migration `0009_training_habits.sql` adds
  `preferences.train_modalities` (`Modality` codes as bits, code − 1, kept
  whole so kinds a newer build knows survive) and `train_days` (1–7),
  payload tags 19 and 20 of entity 5 (pinned in
  `tests/golden/payload_tags.txt`). `Preferences::habits` is
  `Option<myos_core::profile::TrainingHabits>`: `None` until answered (both
  columns NULL), and a row with only one of them, or days out of range,
  reads as unanswered. `set_preferences` refuses days outside 1–7
  (`OutOfRange("train_days")`). The two columns merge per field like the
  rest of the preferences. The server keeps preferences as an opaque
  payload (`sync_row`, entity 5, category already registered), so there is
  no server column or migration to mirror; `crates/server/tests/e2e.rs`
  carries habits (and a session feeling) between two devices through the
  real server. One-time move: `App::start` calls
  `settings::move_device_habits`, which writes the device setting into the
  preferences only when they hold no habits yet (another device may have
  answered), then deletes the setting; a failed write keeps it for the next
  start, an unreadable one is deleted.
- **Event days, professional names (migration 0010,
  `0010_event_days_routine_owner.sql`).** `plan_event.ends_on` (nullable,
  payload tag 14 of entity 19) is the last day of an event that lasts
  several days; `NULL` (or a day not after `on_day`) is a one-day event.
  `EventKind` gained `Match` (6) and `Travel` (7). `events_in(span)` returns
  every event overlapping the span; `add_event` / `update_event` refuse a
  blank or long name and an end before the start (`OutOfRange`);
  `update_phase`, `phase(id)` and `event(id)` change and read one row.
  `routine.owner_name` (nullable, 1–120 characters, payload tag 16 of
  entity 14, per-field merge like the rest of the head) keeps the
  professional's name as the client's links knew it when the routine
  delivery was accepted: `receive_delivered_routine(name, professional,
  professional_name, delivery, content)` stores it trimmed, a blank or long
  name as `NULL`; `RoutineSummary::owner_name` reads it. The app reads the
  name from `links()` on accept and stores none when they cannot be read
  (Hoy then says "De tu profesional"). The server keeps both rows as
  opaque payloads (`sync_row`), so there is no server column to mirror;
  `tests/sync.rs` carries both between two devices. Calibration attempts
  (`calibration_result` with `set_id`, the attempt's load or reps and the
  declared reserve) are described in `docs/science/calibration.md`.
- **Nutrition plan owner names, planned times, portions, foods to log
  (migration 0011, `0011_plan_owner_name.sql`).** `nutrition_plan.owner_name`
  (nullable, 1–120 characters, payload tag 16 of entity 16, per-field merge)
  keeps the professional's name the links knew when the plan delivery was
  accepted, like `routine.owner_name`: `create_nutrition_plan(header,
  owner: Option<(professional, Option<name>)>, content)` stores it trimmed,
  a blank name as `NULL`; `StoredPlan::owner_name` reads it. Plan content
  gained meal tag `5 time` (minutes after midnight, below 1 440;
  `PlanError::Time`): older builds refuse content that carries it, which is
  acceptable before the first release. `meal_item.portion_label` (already
  in 0002 and in the payload spec) is now written and read as
  `MealItem::portion`: the household portion an amount was entered with
  ("unidad"), so the editor shows "2 u." again; a change of portion alone is
  a change of the items (new generation). Reads for logging:
  `search_custom_foods(query, limit)` (every word in the name or brand,
  case-insensitive), `custom_food_by_barcode(barcode)` (newest),
  `recipes()` (live, by name; saved meals are recipes whose yield is the sum
  of their amounts), `food_facts_info()` (`off.meta` country, license and
  attribution; `None` without a products file, which is how the app knows
  the region has none). The app wires `App::set_food_facts_country` to the
  system region (istmo `SystemInfo::current_locale`). The server keeps the
  rows as opaque payloads, so there is no server column to mirror.
- **Length and swimming units, catalog sources (migration 0012,
  `0012_length_swim_units.sql`).** `preferences.unit_length`
  (`LengthUnit`: centimeter 1, inch 2) and `preferences.unit_swim`
  (`SwimUnit`: meter 1, yard 2), payload tags 21 and 22 of entity 5,
  pinned in `tests/golden/payload_tags.txt`; they merge per field like the
  rest of the preferences. Body circumferences followed the distance unit
  before: a NULL `unit_length` reads as inches when distances are in miles
  and centimeters otherwise, so nothing changes for a user until they
  choose; a NULL `unit_swim` reads as meters. Everything is still stored in
  millimeters and meters (`myos_app::quantity::Units::{body_length,
  swim_distance}` convert). The week keeps starting on Monday: weekly
  volume, ranges, findings and the derived cache are ISO weeks, so a
  configurable first day is not offered. `Store::catalog_sources()` reads
  `catalog.source` (name, license, attribution, url, version, in id order;
  empty without a catalog) for the About screen. Device settings that are
  not synced (`myos_app::settings::DeviceToggle`): `haptics` and
  `rest-alarm` (`on` / `off`, on when absent). Range overrides the user sets
  from the ranges screen are `volume_range_override` rows with no
  `set_by_user_id` (`OverrideAuthor::User`) for the goal and level in
  force; resetting deletes the row (tombstone), professionals' rows stay.
  The server keeps preferences as an opaque payload, so there is no server
  column to mirror; `tests/sync.rs` carries both units between devices.
- **Earlier deload on rising effort (migration 0013,
  `0013_effort_deload.sql`).** `preferences.effort_deload` (payload tag 23
  of entity 5, pinned in `tests/golden/payload_tags.txt`, merged per field)
  is DB6's switch; NULL reads as on. `AnalysisInput::effort_deload` gates
  the `EffortRising` rule (not raised while off), and
  `Store::open_suggestions` leaves out that rule's suggestions while it is
  off, so turning it off clears one already waiting. Opaque on the server
  like the rest of the preferences.
- **Import candidates.** `Store::exercise_candidates_for` searches each
  imported name as written and without its qualifiers in parentheses
  (`import_search_name`: "Bench Press (Barbell)" → "Bench Press"), in the
  interface language and in English (Strong and Hevy export English
  names), up to the limit per name after the user's own exercises of the
  same name. The app's import (`myos_app::imports`) reads the file with
  `core::import::detect_source` and `parse`, writes through
  `import_workouts` and undoes through `revert_import`; nothing new is
  stored.
- **Weekly notices.** `NotificationKind::WeeklySummary` (code 6, appended,
  pinned in `crates/core/tests/codes.rs`) joins the preferences'
  `notifications` bits; `Suggestions` (2) now also gates the Monday
  notice. Both are on by default (bits never set read as every kind) and
  sync with the preferences; nothing new is stored.
- **The week's first day.** `preferences.week_start` (migration
  `0014_week_start.sql`, ISO 1 Monday … 7 Sunday, NULL = the region's;
  payload tag 24) is synced. `Store::week_start` resolves it over the
  region's first day the app sets (`Store::set_region_week_start`, from
  istmo-i18n's formats through the shell); every week the store computes
  (`week_of`: cached volume, analysis, suggestions' week, answers'
  context, routine adherence) starts there. `derived_meta.week_start` is
  part of the derived cache key: another first day rebuilds every week.
  Stored suggestions keep their `week_day`; dedupe compares days, so a
  shifted week never repeats a finding. Summaries carry
  `week_first_day` (server `0010_week_start.sql`, `client_summary`); a
  professional's copy of a client starts weeks on the client's day. Why
  the ranges do not change: `docs/science/week-start.md`.
- **Remote push (app `myos_app::push`, server `0009_push.sql`).**
  `NotificationKind::ClientAlerts` = 7 joins the synced switches (new
  alerts on a client's card, professionals); with `Professionals` = 4 they
  are the topics a device registers. The device keeps only `push-sent`
  (account setting: account, SHA-256 of the registration, time). Server
  tables: `push_target` (one per session, cascades with it, endpoint
  unique across accounts), `push_event` (queued by triggers on
  `delivery`, `access_request`, `client_summary.alert_kinds` and
  `account.deletion_due_at`), `push_job` (one per event and target,
  leased five minutes, retried); events are checked against live grants,
  answers and resolutions before every send (`docs/api.md`, Push).
- **Strava (app, `myos_app::strava`).** The server links the account and
  reads activities (`docs/api.md`, Strava); the device pages through the
  server's feed from a cursor kept in the device settings
  (`strava-cursor`; `strava-imported` = last import instant and sessions
  created; both account settings, cleared on sign-out and erase) and
  records each activity with `record_external_activity` (source
  `ActivitySource::Strava` = 2, the platform id Strava's activity id,
  dedupe as for the health stores). Server tables (migration
  `0006_strava.sql`): `strava_link` (sealed tokens, athlete, scope, first
  read done), `strava_event` (webhook events, unique per athlete, object,
  aspect and event time, retried with a doubling wait), `strava_activity`
  (the feed, `rev` from the sequence `strava_rev`); row-level security as
  everywhere (own rows, maintenance for the webhook and the worker).
- **Server hardening (migration `0011_hardening.sql`).** `email_code`
  gains `attempt_hash` (the code belongs to the `email/start` request that
  asked for it) and `source_hash` (keyed hash of the asking address block,
  per-source limit); `email_guard` counts wrong codes per address over a
  day and holds the lockout. `auth_session.verified_at` (sign-in or
  re-check) gates identity changes and deletion; `push_event` kind 5 is
  the account security notice. `purge_user_refs(uuid)` clears what others
  keep about a purged account; `purge_retry` holds the backoff of failed
  purges; `worker_lease` keeps the Strava worker to one instance;
  `user_rev.row_count` / `payload_bytes` (statement triggers on
  `sync_row`) back the storage quota; `server_epoch` is the data epoch sent
  in `x-myos-epoch`. The runtime may no longer create objects in `public`,
  update an organization beyond its name, or write invitation columns
  other than at creation and `revoked_at`.
- **Server backfills and upgrade test.** Every server table forces
  row-level security on its owner too, so the migrations that rewrite
  existing rows (`0008` alert details, `0011` session `verified_at` and the
  storage counters) lift it for those tables around the statement inside
  the migration's transaction. `crates/server/tests/upgrade.rs` migrates a
  database to each older version with the rows a server of that version
  writes, then to the newest, and checks the backfills and the runtime.
- **Known sign-in sources (migration `0012_email_source.sql`).**
  `email_source` keeps, per address, the keyed hashes of the address blocks
  that signed in with a mailed code (90 days). Codes are capped per block
  (5 an hour, 10 a day); past 10 codes a day for an address, a block not
  in `email_source` waits after the address's last code (1 minute,
  doubling, at most an hour) instead of being refused for the day.
