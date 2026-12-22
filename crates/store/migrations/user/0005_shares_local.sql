-- Notification and gym-mode preferences, routine share links and the
-- local content of attachments.

ALTER TABLE preferences ADD COLUMN notifications INTEGER;   -- NotificationKind bits (code - 1); NULL = all
ALTER TABLE preferences ADD COLUMN gym_mode INTEGER NOT NULL DEFAULT 0 CHECK (gym_mode IN (0, 1));

-- A link or QR that hands out a routine. Only a hash of the token is kept:
-- the token itself is shown once and travels in the link.
CREATE TABLE routine_share (
  id            BLOB PRIMARY KEY CHECK (length(id) = 16),
  routine_id    BLOB NOT NULL CHECK (length(routine_id) = 16),
  mode          INTEGER NOT NULL CHECK (mode BETWEEN 0 AND 255),
  include_loads INTEGER NOT NULL CHECK (include_loads IN (0, 1)),
  token_hash    BLOB NOT NULL CHECK (length(token_hash) = 32),
  created_at    INTEGER NOT NULL,
  expires_at    INTEGER,
  revoked_at    INTEGER,
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB
) STRICT;
CREATE INDEX routine_share_routine ON routine_share (routine_id) WHERE deleted_at IS NULL;

-- Local only: attachment bytes by content hash, inside the encrypted
-- database (one container, the same key, excluded from OS backups).
CREATE TABLE attachment_blob (
  sha256 BLOB PRIMARY KEY CHECK (length(sha256) = 32),
  bytes  BLOB NOT NULL
) STRICT, WITHOUT ROWID;
