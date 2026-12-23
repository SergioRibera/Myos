-- Body circumference and swimming distance units, chosen apart from the
-- distance unit (circumferences followed it before). NULL until chosen.

ALTER TABLE preferences ADD COLUMN unit_length INTEGER;  -- LengthUnit code
ALTER TABLE preferences ADD COLUMN unit_swim INTEGER;    -- SwimUnit code
