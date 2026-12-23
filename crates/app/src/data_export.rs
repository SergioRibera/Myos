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
