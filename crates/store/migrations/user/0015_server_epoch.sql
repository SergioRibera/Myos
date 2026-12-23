-- The server's data epoch last seen (`x-myos-epoch`): another value means
-- the server was restored from a backup and may have lost confirmed writes.
-- Local only.

ALTER TABLE sync_state ADD COLUMN server_epoch BLOB CHECK (server_epoch IS NULL OR length(server_epoch) = 16);
