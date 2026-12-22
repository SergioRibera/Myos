//! Export and deletion per data category (consent group).
//!
//! Each category is a set of synced tables
//! (`myos_sync_wire::category::ENTITY_CATEGORIES`). Export writes their
//! live rows as CSV (RFC 4180; blobs in hex, codes as stored, units in the
//! column names), one file per table and member table. Deletion tombstones
//! every live row of the category, so the deletes sync like any other
//! write, erases their data and drops their local attachments; other
//! categories are not touched.
//!
//! Text that a spreadsheet would read as a formula (starting with `=`, `+`,
//! `-`, `@`, a tab or a carriage return) is exported with a leading `'`.

use std::fmt::Write as _;

use myos_sync_wire::category::Category;
use rusqlite::types::ValueRef;

use crate::local::{Attachment, AttachmentOwner};
use crate::spec::{TABLES, TableSpec};
use crate::wellbeing::tombstone_all;
use crate::{Error, Store};

/// One exported table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvTable {
    /// Table name (the file is `<name>.csv`).
    pub name: &'static str,
    /// CSV text, header first, CRLF line ends.
    pub csv: String,
    /// Data rows.
    pub rows: u32,
}

/// A file attached to an exported row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedAttachment {
    /// Its description (owner, type, hash).
    pub attachment: Attachment,
    /// Its bytes, checked against the hash.
    pub bytes: Vec<u8>,
}

/// Everything of one category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryExport {
    /// Category exported.
    pub category: Category,
    /// Tables, in sync order; empty tables are included with their header.
    /// The last one, `attachment`, lists the attached files.
    pub tables: Vec<CsvTable>,
    /// Files attached to live rows of the category.
    pub attachments: Vec<ExportedAttachment>,
}

fn tables_of(category: Category) -> impl Iterator<Item = &'static TableSpec> {
    TABLES
        .iter()
        .filter(move |spec| spec.entity.category() == category)
}

fn field(out: &mut String, value: ValueRef<'_>) {
    match value {
        ValueRef::Null => {}
        ValueRef::Integer(value) => {
            let _ = write!(out, "{value}");
        }
        ValueRef::Real(value) => {
            let _ = write!(out, "{value}");
        }
        ValueRef::Text(bytes) => {
            let mut text = String::from_utf8_lossy(bytes).into_owned();
            // Spreadsheets run cells starting with these as formulas.
            if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                text.insert(0, '\'');
            }
            if text.contains([',', '"', '\n', '\r']) {
                out.push('"');
                out.push_str(&text.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(&text);
            }
        }
        ValueRef::Blob(bytes) => {
            for byte in bytes {
                let _ = write!(out, "{byte:02x}");
            }
        }
    }
}

/// The `attachment` table of an export: one row per file, named
/// `attachment/<id>` next to the CSV files.
fn attachment_table(attachments: &[ExportedAttachment]) -> CsvTable {
    let mut csv = String::from("id,owner_entity,owner_id,mime,sha256,size,created_at\r\n");
    for exported in attachments {
        let attachment = &exported.attachment;
        let hex = |bytes: &[u8]| {
            bytes.iter().fold(String::new(), |mut out, byte| {
                let _ = write!(out, "{byte:02x}");
                out
            })
        };
        let mut mime = String::new();
        field(&mut mime, ValueRef::Text(attachment.mime.as_bytes()));
        let _ = write!(
            csv,
            "{},{},{},{mime},{},{},{}\r\n",
            hex(attachment.id.uuid().as_bytes()),
            myos_core::code::Code::code(attachment.owner.entity),
            hex(attachment.owner.id.as_bytes()),
            hex(&attachment.sha256),
            attachment.size,
            attachment.created_at.as_millisecond(),
        );
    }
    CsvTable {
        name: "attachment",
        csv,
        rows: u32::try_from(attachments.len()).unwrap_or(u32::MAX),
    }
}

impl Store {
    fn csv(&self, name: &'static str, sql: &str, header: &[&str]) -> Result<CsvTable, Error> {
        let mut csv = header.join(",");
        csv.push_str("\r\n");
        let mut statement = self.conn().prepare(sql)?;
        let mut rows = statement.query([])?;
        let mut count = 0_u32;
        while let Some(row) = rows.next()? {
            for at in 0..header.len() {
                if at > 0 {
                    csv.push(',');
                }
                field(&mut csv, row.get_ref(at)?);
            }
            csv.push_str("\r\n");
            count += 1;
        }
        Ok(CsvTable {
            name,
            csv,
            rows: count,
        })
    }

    /// Live rows of every table of `category`, as CSV.
    pub fn export_category(&self, category: Category) -> Result<CategoryExport, Error> {
        let mut tables = Vec::new();
        for spec in tables_of(category) {
            let mut header = vec!["id"];
            header.extend(spec.columns);
            // Table and column names are literals of the spec.
            let sql = format!(
                "SELECT {} FROM {} WHERE deleted_at IS NULL ORDER BY id",
                header.join(", "),
                spec.table
            );
            tables.push(self.csv(spec.table, &sql, &header)?);
            if let Some(members) = spec.members {
                let mut header = vec![members.parent];
                header.extend(members.columns);
                let columns: Vec<String> =
                    header.iter().map(|column| format!("m.{column}")).collect();
                let sql = format!(
                    "SELECT {} FROM {} m JOIN {} p ON p.id = m.{}
                     WHERE p.deleted_at IS NULL ORDER BY m.{}",
                    columns.join(", "),
                    members.table,
                    spec.table,
                    members.parent,
                    members.parent
                );
                tables.push(self.csv(members.table, &sql, &header)?);
            }
        }
        let attachments = self.category_attachments(category)?;
        tables.push(attachment_table(&attachments));
        Ok(CategoryExport {
            category,
            tables,
            attachments,
        })
    }

    /// Attachments of live rows of `category`, with their bytes.
    fn category_attachments(&self, category: Category) -> Result<Vec<ExportedAttachment>, Error> {
        let mut out = Vec::new();
        for spec in tables_of(category) {
            // Table names are literals of the spec.
            let sql = format!(
                "SELECT DISTINCT a.owner_id FROM attachment a JOIN {} p ON p.id = a.owner_id
                 WHERE a.owner_entity = ?1 AND p.deleted_at IS NULL ORDER BY a.owner_id",
                spec.table
            );
            let owners: Vec<[u8; 16]> = self
                .conn()
                .prepare(&sql)?
                .query_map([myos_core::code::Code::code(spec.entity)], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            for owner in owners {
                let owner = AttachmentOwner {
                    entity: spec.entity,
                    id: uuid::Uuid::from_bytes(owner),
                };
                for attachment in self.attachments_of(owner)? {
                    let bytes = self.attachment_bytes(attachment.id)?;
                    out.push(ExportedAttachment { attachment, bytes });
                }
            }
        }
        Ok(out)
    }

    /// Tombstone every live row of `category` (members go with their
    /// roots). Returns the rows tombstoned.
    pub fn delete_category(&mut self, category: Category) -> Result<u32, Error> {
        // Tombstones bump `local_seq`: the next derived refresh recomputes
        // what rested on these rows.
        self.write(|tx, stamp| {
            let mut removed = 0_u32;
            for spec in tables_of(category) {
                removed += tombstone_all(tx, spec.table, spec.entity, stamp)?;
            }
            Ok(removed)
        })
    }
}
