-- Events that last several days (a trip): the last day, NULL for one-day
-- events. The professional's name as it was when the user accepted one of
-- their routines (shown on Hoy and the routine list), NULL when unknown.

ALTER TABLE plan_event ADD COLUMN ends_on INTEGER
  CHECK (ends_on IS NULL OR ends_on BETWEEN 0 AND 73000);
ALTER TABLE routine ADD COLUMN owner_name TEXT
  CHECK (owner_name IS NULL OR length(owner_name) BETWEEN 1 AND 120);
