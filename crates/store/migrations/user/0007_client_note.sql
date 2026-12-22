-- A professional's own notes about a client (a session, a measurement or the
-- client in general). They live in the professional's account, work
-- offline and stay with the professional when a client revokes consent.

CREATE TABLE client_note (
  id           BLOB PRIMARY KEY CHECK (length(id) = 16),
  client_id    BLOB NOT NULL CHECK (length(client_id) = 16),
  about_entity INTEGER CHECK (about_entity BETWEEN 1 AND 65535),
  about_id     BLOB CHECK (about_id IS NULL OR length(about_id) = 16),
  body         TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 4000),
  created_at   INTEGER NOT NULL,
  hlc INTEGER NOT NULL, node INTEGER NOT NULL, server_rev INTEGER,
  local_seq INTEGER NOT NULL, deleted_at INTEGER, extra BLOB,
  CHECK ((about_entity IS NULL) = (about_id IS NULL))
) STRICT;
CREATE INDEX client_note_client ON client_note (client_id, created_at) WHERE deleted_at IS NULL;
