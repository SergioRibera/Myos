-- The range in force each complete week and the volume reached, per
-- muscle: the outcome next to the range that applied, kept as data (not a
-- cache) so personal ranges can be learned later even after overrides
-- change. id = HMAC(user_key, week_day ‖ muscle).

CREATE TABLE week_range (
  id             BLOB PRIMARY KEY CHECK (length(id) = 16),
  week_day       INTEGER NOT NULL CHECK (week_day BETWEEN 0 AND 73000),
  muscle         INTEGER NOT NULL CHECK (muscle BETWEEN 0 AND 65535),
  range_model    INTEGER NOT NULL CHECK (range_model BETWEEN 0 AND 65535),
  load_model     INTEGER NOT NULL CHECK (load_model BETWEEN 0 AND 65535),
  goal           INTEGER NOT NULL CHECK (goal BETWEEN 0 AND 255),
  level          INTEGER NOT NULL CHECK (level BETWEEN 0 AND 255),
  phase          INTEGER NOT NULL CHECK (phase BETWEEN 0 AND 255),
  source         INTEGER NOT NULL CHECK (source BETWEEN 0 AND 2),   -- reference, user, professional
  set_by_user_id BLOB CHECK (set_by_user_id IS NULL OR length(set_by_user_id) = 16),
  min_milli      INTEGER NOT NULL CHECK (min_milli >= 0),
  target_milli   INTEGER NOT NULL CHECK (target_milli >= 0),
  upper_milli    INTEGER NOT NULL CHECK (upper_milli >= 0),
  volume_milli   INTEGER NOT NULL CHECK (volume_milli >= 0),
  est_milli      INTEGER NOT NULL CHECK (est_milli >= 0),     -- estimated part (cardio, swimming)
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT;
CREATE INDEX week_range_week ON week_range (week_day, muscle) WHERE deleted_at IS NULL;
