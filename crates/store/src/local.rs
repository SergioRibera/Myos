//! Device-local data: reminders and attachments (never synced).
//!
//! Attachment bytes (a meal photo) live in `attachment_blob`, inside the
//! encrypted database and keyed by their SHA-256, so the same file attached
//! twice is stored once and a damaged copy is detected on read.

use myos_core::code::Code;
use myos_core::id::Id;
use myos_core::reminder::{Reminder, ReminderKind, Schedule};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::{Entity, Error, Store};

/// Marker for reminder ids.
#[derive(Debug, Clone, Copy)]
pub struct ReminderMarker(std::convert::Infallible);

/// Identifier of a reminder.
pub type ReminderId = Id<ReminderMarker>;

/// Marker for attachment ids.
#[derive(Debug, Clone, Copy)]
pub struct AttachmentMarker(std::convert::Infallible);

/// Identifier of an attachment.
pub type AttachmentId = Id<AttachmentMarker>;

/// Largest attachment (a compressed photo is well below it).
pub const MAX_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;

/// What an attachment belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachmentOwner {
    /// Owner's table.
    pub entity: Entity,
    /// Owner's row.
    pub id: Uuid,
}

/// An attachment's description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// Id.
    pub id: AttachmentId,
    /// What it belongs to.
    pub owner: AttachmentOwner,
    /// Media type (`image/jpeg`).
    pub mime: String,
    /// SHA-256 of the bytes.
    pub sha256: [u8; 32],
    /// Size in bytes.
    pub size: u64,
    /// When it was added.
    pub created_at: jiff::Timestamp,
}

/// `attachment.state`: the bytes are stored.
const STATE_STORED: i64 = 1;

impl Store {
    /// Add a reminder.
    pub fn add_reminder(&mut self, reminder: &Reminder) -> Result<ReminderId, Error> {
        let rule = reminder.schedule.to_rule()?;
        let id = Uuid::now_v7();
        self.conn().execute(
            "INSERT INTO reminder (id, kind, rrule, enabled) VALUES (?1, ?2, ?3, ?4)",
            params![
                id.as_bytes().as_slice(),
                reminder.kind.code(),
                rule,
                reminder.enabled
            ],
        )?;
        Ok(Id::from(id))
    }

    /// Replace a reminder.
    pub fn update_reminder(&mut self, id: ReminderId, reminder: &Reminder) -> Result<(), Error> {
        let rule = reminder.schedule.to_rule()?;
        let changed = self.conn().execute(
            "UPDATE reminder SET kind = ?2, rrule = ?3, enabled = ?4 WHERE id = ?1",
            params![
                id.uuid().as_bytes().as_slice(),
                reminder.kind.code(),
                rule,
                reminder.enabled
            ],
        )?;
        if changed == 0 {
            return Err(Error::NotFound("reminder"));
        }
        Ok(())
    }

    /// Delete a reminder.
    pub fn delete_reminder(&mut self, id: ReminderId) -> Result<(), Error> {
        let changed = self.conn().execute(
            "DELETE FROM reminder WHERE id = ?1",
            [id.uuid().as_bytes().as_slice()],
        )?;
        if changed == 0 {
            return Err(Error::NotFound("reminder"));
        }
        Ok(())
    }

    /// Every reminder this build can read, oldest first.
    pub fn reminders(&self) -> Result<Vec<(ReminderId, Reminder)>, Error> {
        let mut statement = self
            .conn()
            .prepare_cached("SELECT id, kind, rrule, enabled FROM reminder ORDER BY id")?;
        let mut rows = statement.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let (Some(kind), Ok(schedule)) = (
                u16::try_from(row.get::<_, i64>(1)?)
                    .ok()
                    .and_then(ReminderKind::from_code),
                Schedule::from_rule(&row.get::<_, String>(2)?),
            ) else {
                continue;
            };
            out.push((
                Id::from(Uuid::from_bytes(row.get(0)?)),
                Reminder {
                    kind,
                    schedule,
                    enabled: row.get(3)?,
                },
            ));
        }
        Ok(out)
    }

    /// Attach `bytes` of type `mime` to a row.
    pub fn add_attachment(
        &mut self,
        owner: AttachmentOwner,
        mime: &str,
        bytes: &[u8],
    ) -> Result<AttachmentId, Error> {
        if mime.is_empty() || mime.len() > 100 || !mime.contains('/') {
            return Err(Error::OutOfRange("attachment type"));
        }
        if bytes.is_empty() || bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(Error::OutOfRange("attachment size"));
        }
        let hash: [u8; 32] = Sha256::digest(bytes).into();
        let id = Uuid::now_v7();
        let now = jiff::Timestamp::now().as_millisecond();
        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO attachment_blob (sha256, bytes) VALUES (?1, ?2)
             ON CONFLICT (sha256) DO NOTHING",
            params![hash.as_slice(), bytes],
        )?;
        tx.execute(
            "INSERT INTO attachment (id, owner_entity, owner_id, mime, sha256, size, state,
                                     created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.as_bytes().as_slice(),
                owner.entity.code(),
                owner.id.as_bytes().as_slice(),
                mime,
                hash.as_slice(),
                i64::try_from(bytes.len()).map_err(|_| Error::OutOfRange("attachment size"))?,
                STATE_STORED,
                now,
            ],
        )?;
        tx.commit()?;
        Ok(Id::from(id))
    }

    /// Attachments of a row, oldest first.
    pub fn attachments_of(&self, owner: AttachmentOwner) -> Result<Vec<Attachment>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, mime, sha256, size, created_at FROM attachment
             WHERE owner_entity = ?1 AND owner_id = ?2 ORDER BY created_at, id",
        )?;
        let mut rows =
            statement.query(params![owner.entity.code(), owner.id.as_bytes().as_slice()])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let (Ok(size), Ok(created_at)) = (
                u64::try_from(row.get::<_, i64>(3)?),
                jiff::Timestamp::from_millisecond(row.get(4)?),
            ) else {
                continue;
            };
            out.push(Attachment {
                id: Id::from(Uuid::from_bytes(row.get(0)?)),
                owner,
                mime: row.get(1)?,
                sha256: row.get(2)?,
                size,
                created_at,
            });
        }
        Ok(out)
    }

    /// The bytes of an attachment, checked against their hash.
    pub fn attachment_bytes(&self, id: AttachmentId) -> Result<Vec<u8>, Error> {
        let (hash, bytes): ([u8; 32], Vec<u8>) = self
            .conn()
            .query_row(
                "SELECT a.sha256, b.bytes FROM attachment a
                 JOIN attachment_blob b ON b.sha256 = a.sha256 WHERE a.id = ?1",
                [id.uuid().as_bytes().as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound("attachment"))?;
        let actual: [u8; 32] = Sha256::digest(&bytes).into();
        if actual != hash {
            return Err(Error::OutOfRange("attachment content"));
        }
        Ok(bytes)
    }

    /// Delete an attachment; its bytes go when nothing else points at them.
    pub fn delete_attachment(&mut self, id: AttachmentId) -> Result<(), Error> {
        let tx = self.conn_mut().transaction()?;
        let hash: Option<[u8; 32]> = tx
            .query_row(
                "DELETE FROM attachment WHERE id = ?1 RETURNING sha256",
                [id.uuid().as_bytes().as_slice()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(hash) = hash else {
            return Err(Error::NotFound("attachment"));
        };
        drop_orphan_blob(&tx, &hash)?;
        tx.commit()?;
        Ok(())
    }
}

/// Drop the bytes of `hash` when no attachment points at them.
fn drop_orphan_blob(conn: &rusqlite::Connection, hash: &[u8; 32]) -> Result<(), Error> {
    conn.execute(
        "DELETE FROM attachment_blob WHERE sha256 = ?1
           AND NOT EXISTS (SELECT 1 FROM attachment WHERE sha256 = ?1)",
        [hash.as_slice()],
    )?;
    Ok(())
}

/// Delete every attachment of a row (it was deleted) and the bytes nothing
/// else uses.
pub(crate) fn drop_attachments(
    conn: &rusqlite::Connection,
    entity: Entity,
    id: Uuid,
) -> Result<(), Error> {
    let hashes: Vec<[u8; 32]> = conn
        .prepare_cached(
            "DELETE FROM attachment WHERE owner_entity = ?1 AND owner_id = ?2 RETURNING sha256",
        )?
        .query_map(params![entity.code(), id.as_bytes().as_slice()], |row| {
            row.get(0)
        })?
        .collect::<Result<_, _>>()?;
    for hash in &hashes {
        drop_orphan_blob(conn, hash)?;
    }
    Ok(())
}

/// Marker for client note ids.
#[derive(Debug, Clone, Copy)]
pub struct ClientNoteMarker(std::convert::Infallible);

/// Identifier of a professional's note about a client.
pub type ClientNoteId = Id<ClientNoteMarker>;

/// A professional's note about a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientNote {
    /// Client's account id.
    pub client: Uuid,
    /// What it is about (a session, a measurement); `None` for the client
    /// in general.
    pub about: Option<AttachmentOwner>,
    /// Text.
    pub body: String,
    /// When it was written.
    pub created_at: jiff::Timestamp,
}

/// Longest note, in characters.
const MAX_NOTE_BODY: usize = 4_000;

impl Store {
    /// Write a note about `client` (professionals; synced to their own
    /// account, never to the client).
    pub fn add_client_note(
        &mut self,
        client: Uuid,
        about: Option<AttachmentOwner>,
        body: &str,
    ) -> Result<ClientNoteId, Error> {
        if body.is_empty() || body.chars().count() > MAX_NOTE_BODY {
            return Err(Error::OutOfRange("note"));
        }
        let id = Uuid::now_v7();
        self.write(|tx, stamp| {
            tx.execute(
                "INSERT INTO client_note (id, client_id, about_entity, about_id, body, created_at,
                                          hlc, node, local_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id.as_bytes().as_slice(),
                    client.as_bytes().as_slice(),
                    about.map(|about| about.entity.code()),
                    about.map(|about| *about.id.as_bytes()),
                    body,
                    stamp.now_millis,
                    crate::sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            crate::sync::enqueue(tx, Entity::ClientNote, id, crate::Op::Upsert, stamp)
        })?;
        Ok(Id::from(id))
    }

    /// Replace a note's text.
    pub fn update_client_note(&mut self, note: ClientNoteId, body: &str) -> Result<(), Error> {
        if body.is_empty() || body.chars().count() > MAX_NOTE_BODY {
            return Err(Error::OutOfRange("note"));
        }
        let id = note.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE client_note SET body = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    body,
                    crate::sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live note"));
            }
            crate::sync::enqueue(tx, Entity::ClientNote, id, crate::Op::Upsert, stamp)
        })
    }

    /// Delete a note.
    pub fn delete_client_note(&mut self, note: ClientNoteId) -> Result<(), Error> {
        let id = note.uuid();
        self.write(|tx, stamp| {
            let changed = tx.execute(
                "UPDATE client_note SET deleted_at = ?2, hlc = ?3, node = ?4, local_seq = ?5
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![
                    id.as_bytes().as_slice(),
                    stamp.now_millis,
                    crate::sync::sql_hlc(stamp.hlc)?,
                    stamp.node,
                    stamp.local_seq,
                ],
            )?;
            if changed == 0 {
                return Err(Error::NotFound("live note"));
            }
            crate::sync::enqueue(tx, Entity::ClientNote, id, crate::Op::Delete, stamp)
        })
    }

    /// Live notes about `client`, newest first.
    pub fn client_notes(&self, client: Uuid) -> Result<Vec<(ClientNoteId, ClientNote)>, Error> {
        let mut statement = self.conn().prepare_cached(
            "SELECT id, about_entity, about_id, body, created_at FROM client_note
             WHERE client_id = ?1 AND deleted_at IS NULL ORDER BY created_at DESC, id DESC",
        )?;
        let mut rows = statement.query([client.as_bytes().as_slice()])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let about = match (
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<[u8; 16]>>(2)?,
            ) {
                (Some(entity), Some(id)) => {
                    let Some(entity) = u16::try_from(entity).ok().and_then(Entity::from_code)
                    else {
                        continue;
                    };
                    Some(AttachmentOwner {
                        entity,
                        id: Uuid::from_bytes(id),
                    })
                }
                _ => None,
            };
            let Ok(created_at) = jiff::Timestamp::from_millisecond(row.get(4)?) else {
                continue;
            };
            out.push((
                Id::from(Uuid::from_bytes(row.get(0)?)),
                ClientNote {
                    client,
                    about,
                    body: row.get(3)?,
                    created_at,
                },
            ));
        }
        Ok(out)
    }
}
