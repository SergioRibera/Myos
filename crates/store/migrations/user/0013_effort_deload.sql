-- Whether rising effort at the same loads proposes an earlier deload (DB6's
-- switch). NULL until changed: on.

ALTER TABLE preferences ADD COLUMN effort_deload INTEGER CHECK (effort_deload IN (0, 1));
