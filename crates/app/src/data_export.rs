//! A readable export of chosen data categories (A9 "CSV (planilla)"): one
//! `.zip` holding, per category, a CSV file per table and the files attached
//! to its rows, over all the history or from a day on.

use std::io::Write as _;
use std::path::Path;

use jiff::civil::Date;
use myos_store::{Category, CategoryExport};
use zip::write::SimpleFileOptions;

use crate::account::Account;
use crate::backend::Backend;
use crate::error::AppError;

/// The folder of a category inside the archive.
#[must_use]
pub const fn folder(category: Category) -> &'static str {
    match category {
        Category::Training => "training",
        Category::Body => "body",
        Category::Diet => "diet",
        Category::Wellbeing => "wellbeing",
        Category::Cycle => "cycle",
        Category::Settings => "settings",
        Category::Practice => "practice",
    }
}

/// Categories a person exports about themselves, in A9's order (a
/// professional's notes about clients are not theirs to export here).
pub const PERSONAL: [Category; 6] = [
    Category::Training,
    Category::Body,
    Category::Diet,
    Category::Wellbeing,
    Category::Cycle,
    Category::Settings,
];

/// What an export wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CsvSummary {
    /// CSV files.
    pub tables: u32,
    /// Data rows over every table.
    pub rows: u32,
    /// Attached files.
    pub attachments: u32,
    /// Size of the archive in bytes.
    pub bytes: u64,
}

/// Which of A9's files was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    /// The `.zip` of CSV files.
    Csv,
    /// The encrypted `.myos` copy.
    Encrypted,
}

impl ExportKind {
    /// Stored code (device setting).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Encrypted => "encrypted",
        }
    }

    /// The kind of a stored code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "csv" => Some(Self::Csv),
            "encrypted" => Some(Self::Encrypted),
            _ => None,
        }
    }
}

/// The last export saved on this device (A9's "Último export").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastExport {
    /// Which file.
    pub kind: ExportKind,
    /// When it was saved (Unix ms).
    pub at_ms: i64,
    /// Its size in bytes.
    pub bytes: u64,
}

impl LastExport {
    /// Device setting holding it: `<kind> <at_ms> <bytes>`.
    pub const KEY: &'static str = "last-export";

    fn encode(self) -> String {
        format!("{} {} {}", self.kind.code(), self.at_ms, self.bytes)
    }

    fn decode(text: &str) -> Option<Self> {
        let mut parts = text.split(' ');
        let kind = ExportKind::from_code(parts.next()?)?;
        let at_ms = parts.next()?.parse().ok()?;
        let bytes = parts.next()?.parse().ok()?;
        parts
            .next()
            .is_none()
            .then_some(Self { kind, at_ms, bytes })
    }
}

fn file_error(operation: &'static str) -> impl Fn(zip::result::ZipError) -> AppError {
    move |error| AppError::File {
        operation,
        source: std::io::Error::other(error),
    }
}

/// Write `exports` as one archive at `dest`.
fn write_archive(dest: &Path, exports: &[CategoryExport]) -> Result<CsvSummary, AppError> {
    let file = std::fs::File::create(dest).map_err(|source| AppError::File {
        operation: "create the export",
        source,
    })?;
    let mut archive = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut summary = CsvSummary::default();
    let write = |archive: &mut zip::ZipWriter<std::fs::File>, name: String, bytes: &[u8]| {
        archive
            .start_file(name, options)
            .map_err(file_error("write the export"))?;
        archive.write_all(bytes).map_err(|source| AppError::File {
            operation: "write the export",
            source,
        })
    };
    for export in exports {
        let folder = folder(export.category);
        for table in &export.tables {
            write(
                &mut archive,
                format!("{folder}/{}.csv", table.name),
                table.csv.as_bytes(),
            )?;
            summary.tables += 1;
            // The attachment table lists files, not data rows.
            if table.name != "attachment" {
                summary.rows = summary.rows.saturating_add(table.rows);
            }
        }
        for attached in &export.attachments {
            // The id as 32 hex digits, like the attachment table lists it.
            let id = attached.attachment.id.uuid().simple().to_string();
            write(
                &mut archive,
                format!("{folder}/attachment/{id}"),
                &attached.bytes,
            )?;
            summary.attachments += 1;
        }
    }
    let file = archive.finish().map_err(file_error("finish the export"))?;
    summary.bytes = file
        .metadata()
        .map_err(|source| AppError::File {
            operation: "finish the export",
            source,
        })?
        .len();
    Ok(summary)
}

impl<B: Backend> Account<B> {
    /// Write the live rows of `categories` (from `since` on, or all the
    /// history) as a `.zip` of CSV files at `dest`. Refuses an empty choice.
    pub fn export_csv(
        &self,
        categories: &[Category],
        since: Option<Date>,
        dest: &Path,
    ) -> Result<CsvSummary, AppError> {
        if categories.is_empty() {
            return Err(AppError::Invalid {
                field: "categories",
            });
        }
        let exports = self.core().db.read("export categories", |store| {
            categories
                .iter()
                .map(|category| store.export_category_since(*category, since))
                .collect::<Result<Vec<_>, _>>()
        })?;
        write_archive(dest, &exports)
    }

    /// Remember that an export of `bytes` was saved where the user chose
    /// (a device setting, never synced: the file lives on this device).
    pub fn record_export(&self, kind: ExportKind, bytes: u64) -> Result<(), AppError> {
        let last = LastExport {
            kind,
            at_ms: self.core().clock().now_ms(),
            bytes,
        };
        self.core()
            .platform
            .settings
            .set(LastExport::KEY, &last.encode())?;
        self.core().db.touched();
        Ok(())
    }

    /// The last export saved on this device; `None` before any (or when
    /// the setting cannot be read back).
    pub fn last_export(&self) -> Result<Option<LastExport>, AppError> {
        Ok(self
            .core()
            .platform
            .settings
            .get(LastExport::KEY)?
            .and_then(|text| LastExport::decode(&text)))
    }

    /// The first day of the history of `categories` (A9's "desde mar
    /// 2026"), `None` without any.
    pub fn history_start(&self, categories: &[Category]) -> Result<Option<Date>, AppError> {
        self.core().db.read("read history start", |store| {
            let mut first: Option<Date> = None;
            for category in categories {
                if let Some(day) = store.first_history_day(*category)? {
                    first = Some(first.map_or(day, |earlier| earlier.min(day)));
                }
            }
            Ok(first)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_export_codes_are_pinned() {
        let last = LastExport {
            kind: ExportKind::Encrypted,
            at_ms: 1_700_000_000_000,
            bytes: 3_400_000,
        };
        assert_eq!(last.encode(), "encrypted 1700000000000 3400000");
        assert_eq!(LastExport::decode(&last.encode()), Some(last));
        assert_eq!(LastExport::decode("csv 1 2 3"), None);
        assert_eq!(LastExport::decode("pdf 1 2"), None);
    }
}
