-- The day the user's weeks start on (ISO: 1 Monday … 7 Sunday). NULL until
-- chosen: the region's first day of the week.

ALTER TABLE preferences ADD COLUMN week_start INTEGER CHECK (week_start BETWEEN 1 AND 7);
