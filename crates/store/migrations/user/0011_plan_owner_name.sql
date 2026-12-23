-- The professional's name as it was when the user accepted one of their
-- nutrition plans (shown on the plan and the day's diet), NULL when unknown
-- or for the user's own plans.

ALTER TABLE nutrition_plan ADD COLUMN owner_name TEXT
  CHECK (owner_name IS NULL OR length(owner_name) BETWEEN 1 AND 120);
