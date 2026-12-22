-- What the user trains and how often, synced with the preferences (was a
-- device setting). Both NULL until answered.

ALTER TABLE preferences ADD COLUMN train_modalities INTEGER;  -- Modality bits (code - 1)
ALTER TABLE preferences ADD COLUMN train_days INTEGER CHECK (train_days BETWEEN 1 AND 7);
