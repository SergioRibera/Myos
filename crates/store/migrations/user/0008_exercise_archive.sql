-- A user exercise that logged sets still use is archived instead of
-- deleted: it leaves the pickers, history keeps resolving it. A tombstone
-- erases a row's data, so only an exercise nothing uses is tombstoned.

ALTER TABLE custom_exercise ADD COLUMN archived_at INTEGER;
