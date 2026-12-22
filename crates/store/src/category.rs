//! Export and deletion per data category (consent group).
//!
//! Each category is a set of synced tables
//! (`myos_sync_wire::category::ENTITY_CATEGORIES`). Export writes their
//! live rows as CSV (RFC 4180; blobs in hex, codes as stored, units in the
//! column names), one file per table and member table. Deletion tombstones
//! every live row of the category, so the deletes sync like any other
//! write; other categories are not touched.

use std::fmt::Write as _;

use myos_sync_wire::category::Category;
use rusqlite::types::ValueRef;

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

/// Everything of one category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryExport {
    /// Category exported.
    pub category: Category,
    /// Tables, in sync order; empty tables are included with their header.
    pub tables: Vec<CsvTable>,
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
            let text = String::from_utf8_lossy(bytes);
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
        Ok(CategoryExport { category, tables })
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
