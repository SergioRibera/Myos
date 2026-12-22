-- Analysis layer: movement patterns, equipment and level of user exercises,
-- heart-rate references in the profile, a target in range overrides,
-- dedupe keys of suggestions and the context of answers.

ALTER TABLE custom_exercise ADD COLUMN movement_mask INTEGER NOT NULL DEFAULT 0;   -- MovementPattern bit code - 1
ALTER TABLE custom_exercise ADD COLUMN equipment_mask INTEGER NOT NULL DEFAULT 0;  -- Equipment bit code - 1, all needed
ALTER TABLE custom_exercise ADD COLUMN level INTEGER CHECK (level BETWEEN 0 AND 255);

ALTER TABLE profile ADD COLUMN hr_max_bpm INTEGER CHECK (hr_max_bpm BETWEEN 100 AND 250);
ALTER TABLE profile ADD COLUMN hr_rest_bpm INTEGER CHECK (hr_rest_bpm BETWEEN 25 AND 120);

ALTER TABLE volume_range_override ADD COLUMN target_milli INTEGER CHECK (target_milli >= 0);

ALTER TABLE suggestion ADD COLUMN subject BLOB CHECK (subject IS NULL OR length(subject) <= 32);
ALTER TABLE suggestion ADD COLUMN week_day INTEGER CHECK (week_day BETWEEN 0 AND 73000);
ALTER TABLE suggestion ADD COLUMN goal INTEGER CHECK (goal BETWEEN 0 AND 255);
ALTER TABLE suggestion ADD COLUMN level INTEGER CHECK (level BETWEEN 0 AND 255);
ALTER TABLE suggestion ADD COLUMN phase INTEGER CHECK (phase BETWEEN 0 AND 255);
ALTER TABLE suggestion ADD COLUMN band INTEGER CHECK (band BETWEEN 0 AND 255);
ALTER TABLE suggestion ADD COLUMN range_model INTEGER CHECK (range_model BETWEEN 0 AND 65535);
ALTER TABLE suggestion ADD COLUMN notify INTEGER NOT NULL DEFAULT 0 CHECK (notify IN (0, 1));
ALTER TABLE suggestion ADD COLUMN estimated INTEGER NOT NULL DEFAULT 0 CHECK (estimated IN (0, 1));
CREATE INDEX suggestion_rule_subject ON suggestion (rule, subject, created_at)
  WHERE deleted_at IS NULL;

ALTER TABLE suggestion_response ADD COLUMN snooze_until INTEGER
  CHECK (snooze_until BETWEEN 0 AND 253402300799999);
ALTER TABLE suggestion_response ADD COLUMN context BLOB;  -- TLV, see suggestions.rs
