//! Reference files: the exercise / food catalog and Open Food Facts
//! products of one country.
//!
//! Release builds bundle the newest `catalog.db` and its manifest as app
//! assets (`assets/catalog/`, filled by CI from the newest published
//! catalog this build reads); on start the bundled copy is installed when
//! its signed manifest verifies, its size and SHA-256 match, and it is
//! newer than the one on disk. Newer versions are
//! published by the catalog pipeline with a signed manifest: a background
//! thread downloads them, checks size and SHA-256 against the manifest and
//! hands them to the app, which swaps them in.

use std::io::Read;
use std::path::{Path, PathBuf};

use myos_catalog_update::{Entry, Kind, Manifest, Source};
use myos_store::Store;
use myos_store::catalog::{Reference, ReferenceInfo};

/// Where the catalog pipeline publishes.
const PUBLISH_URL: &str = "https://github.com/SergioRibera/myos/releases/download/catalog";
/// Public key of the catalog signing key (`catalog-build keygen`). Empty:
/// remote updates are off and only the bundled catalog is used.
const PUBLIC_KEY: &str = "f9ad66aa4999d2d620402c6416177e6dd26c87bd2c1d01c29c2d56e5e81fb1db";

/// Sources and licenses of the reference data, for the app's about /
/// attributions screen (the Open Food Facts license requires it).
pub const ATTRIBUTIONS: &[(&str, &str, &str)] = &[
    (
        "free-exercise-db",
        "Unlicense",
        "https://github.com/yuhonas/free-exercise-db",
    ),
    (
        "USDA FoodData Central",
        "CC0 1.0",
        "U.S. Department of Agriculture, Agricultural Research Service. https://fdc.nal.usda.gov",
    ),
    (
        "Open Food Facts",
        "ODbL 1.0 (database), DbCL 1.0 (contents)",
        "Open Food Facts contributors. https://world.openfoodfacts.org",
    ),
];

/// Directory holding the reference files.
#[must_use]
pub fn reference_dir() -> PathBuf {
    crate::storage::app_dir().join("reference")
}

/// File name of a food-facts database.
fn food_facts_file(country: &str) -> String {
    format!("off-{country}.db")
}

/// Why a reference file could not be installed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ReferenceError {
    /// A file operation failed.
    #[error("reference file operation failed on {path}")]
    Io {
        /// File involved.
        path: PathBuf,
        /// Underlying failure.
        #[source]
        source: std::io::Error,
    },
    /// The store refused the file.
    #[error(transparent)]
    Store(#[from] myos_store::Error),
    /// Downloading or verifying failed.
    #[error(transparent)]
    Update(#[from] myos_catalog_update::UpdateError),
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> ReferenceError + '_ {
    move |source| ReferenceError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Text of a bundled asset, `None` when this build lacks it.
fn bundled_text(path: &str) -> Option<String> {
    let mut text = String::new();
    istmo::assets::open(path)
        .ok()?
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// How far a bundled manifest is trusted when its signature is missing or
/// does not verify: release builds refuse it; debug builds accept it, so
/// `just catalog` (an unsigned local build) works in development.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unsigned {
    Refuse,
    Accept,
}

impl Unsigned {
    const fn for_build() -> Self {
        if cfg!(debug_assertions) {
            Self::Accept
        } else {
            Self::Refuse
        }
    }
}

/// Parse a bundled manifest, checking its signature like an update's.
fn trusted_manifest(
    text: &str,
    signature: Option<&str>,
    key: &str,
    unsigned: Unsigned,
) -> Option<Manifest> {
    let verified = match (myos_catalog_update::verifying_key(key), signature) {
        (Ok(key), Some(signature)) => Manifest::verify(text, signature.trim(), &key),
        (Ok(_), None) => Err(myos_catalog_update::UpdateError::Signature),
        (Err(err), _) => Err(err),
    };
    match (verified, unsigned) {
        (Ok(manifest), _) => Some(manifest),
        (Err(err), Unsigned::Refuse) => {
            log::warn!("bundled catalog manifest refused: {err}");
            None
        }
        (Err(err), Unsigned::Accept) => {
            log::warn!("bundled catalog manifest is not signed ({err}): accepted in a debug build");
            Manifest::parse(text)
                .inspect_err(|err| log::warn!("bundled catalog manifest is malformed: {err}"))
                .ok()
        }
    }
}

/// The manifest bundled with the app, if this build carries a trusted one.
fn bundled_manifest() -> Option<Manifest> {
    let text = bundled_text("catalog/manifest")?;
    let signature = bundled_text("catalog/manifest.sig");
    trusted_manifest(
        &text,
        signature.as_deref(),
        PUBLIC_KEY,
        Unsigned::for_build(),
    )
}

/// Attach `catalog.db`, installing the bundled copy first when it is newer
/// than the one on disk (or there is none). `None`: no catalog anywhere.
pub fn install_catalog(store: &mut Store) -> Result<Option<ReferenceInfo>, ReferenceError> {
    let installed = attach_installed_catalog(store);
    match bundled_catalog(installed.map(|info| info.version))? {
        Some(ready) => Ok(Some(ready.apply(store)?)),
        None => Ok(installed),
    }
}

/// Attach the `catalog.db` already on disk, when there is a readable one.
/// Cheap: nothing is copied.
pub fn attach_installed_catalog(store: &mut Store) -> Option<ReferenceInfo> {
    let current = reference_dir().join("catalog.db");
    if !current.is_file() {
        return None;
    }
    store
        .attach_reference(Reference::Catalog, &current)
        .inspect_err(|err| log::warn!("installed catalog is unreadable, replacing it: {err}"))
        .ok()
}

/// Copy the bundled catalog next to the installed one when it is newer
/// than `installed` (or nothing is installed).
///
/// The copy is checked against the signed bundled manifest and made
/// without the database: the returned file is swapped in with
/// [`Ready::apply`]. `None`: nothing newer is bundled.
pub fn bundled_catalog(installed: Option<u32>) -> Result<Option<Ready>, ReferenceError> {
    let Some(entry) = bundled_manifest()
        .and_then(|manifest| manifest.catalog().cloned())
        .filter(readable)
        .filter(|entry| installed.is_none_or(|version| entry.version > version))
    else {
        return Ok(None);
    };
    let dir = reference_dir();
    std::fs::create_dir_all(&dir).map_err(io(&dir))?;
    let next = dir.join("catalog.next.db");
    let asset = istmo::assets::open(format!("catalog/{}", entry.file))
        .map_err(io(Path::new("catalog.db (asset)")))?;
    // The bundled file must match the signed bundled manifest.
    myos_catalog_update::install(asset, &entry, &next)?;
    Ok(Some(Ready {
        reference: Reference::Catalog,
        next,
        current: dir.join("catalog.db"),
        country: None,
    }))
}

/// Attach the food-facts file of `country` when it was downloaded before.
pub fn attach_food_facts(
    store: &mut Store,
    country: &str,
) -> Result<Option<ReferenceInfo>, ReferenceError> {
    let path = reference_dir().join(food_facts_file(country));
    if !path.is_file() {
        return Ok(None);
    }
    Ok(Some(store.attach_reference(Reference::FoodFacts, &path)?))
}

/// A downloaded file ready to be swapped in.
#[derive(Debug)]
pub struct Ready {
    /// Which file.
    pub reference: Reference,
    /// Downloaded copy.
    pub next: PathBuf,
    /// Where it goes.
    pub current: PathBuf,
    /// Country of a food-facts file.
    pub country: Option<String>,
}

impl Ready {
    /// Swap the file in on the app's store.
    pub fn apply(self, store: &mut Store) -> Result<ReferenceInfo, ReferenceError> {
        Ok(store.replace_reference(self.reference, &self.next, &self.current)?)
    }
}

/// Outcome of one update check.
#[derive(Debug)]
pub struct Checked {
    /// Files ready to swap in.
    pub ready: Vec<Ready>,
    /// The check or a download failed: try again soon (downloads resume).
    pub retry: bool,
}

/// Installed versions the updater compares against.
#[derive(Debug, Clone, Default)]
pub struct Installed {
    /// `catalog.db` version.
    pub catalog: Option<u32>,
    /// Food-facts country and version.
    pub food_facts: Option<(String, Option<u32>)>,
}

/// Whether this build reads the entry's schema.
const fn readable(entry: &Entry) -> bool {
    let reference = match entry.kind {
        Kind::Catalog => Reference::Catalog,
        Kind::FoodFacts(_) => Reference::FoodFacts,
    };
    reference.reads(entry.schema)
}

fn newer(entry: Option<&Entry>, installed: Option<u32>) -> Option<&Entry> {
    entry.filter(|entry| readable(entry) && installed.is_none_or(|version| entry.version > version))
}

/// Check the published manifest once and download what is newer than
/// `installed`. Runs on a background thread; `None` when updates are off.
#[must_use]
pub fn check_for_updates(installed: &Installed) -> Option<Checked> {
    let Ok(key) = myos_catalog_update::verifying_key(PUBLIC_KEY) else {
        return None;
    };
    let source = Source::new(PUBLISH_URL, key);
    let manifest = match source.manifest() {
        Ok(manifest) => manifest,
        Err(err) => {
            log::warn!("catalog update check failed: {err}");
            return Some(Checked {
                ready: Vec::new(),
                retry: true,
            });
        }
    };
    let dir = reference_dir();
    let mut wanted = Vec::new();
    if let Some(entry) = newer(manifest.catalog(), installed.catalog) {
        wanted.push((
            Reference::Catalog,
            entry.clone(),
            dir.join("catalog.db"),
            None,
        ));
    }
    if let Some((country, version)) = &installed.food_facts
        && let Some(entry) = newer(manifest.food_facts(country), *version)
    {
        wanted.push((
            Reference::FoodFacts,
            entry.clone(),
            dir.join(food_facts_file(country)),
            Some(country.clone()),
        ));
    }
    let mut ready = Vec::new();
    let mut retry = false;
    for (reference, entry, current, country) in wanted {
        let next = current.with_extension("next.db");
        match source.download(&entry, &next) {
            Ok(()) => ready.push(Ready {
                reference,
                next,
                current,
                country,
            }),
            Err(err) => {
                // What arrived is kept; the retry resumes from there.
                log::warn!("download of {} failed: {err}", entry.file);
                retry = true;
            }
        }
    }
    Some(Checked { ready, retry })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: &str = "0101010101010101010101010101010101010101010101010101010101010101";
    const TEXT: &str = "myos-catalog-manifest 1\ncatalog catalog.db 3 7 10 \
        0000000000000000000000000000000000000000000000000000000000000000\n";

    fn key() -> String {
        myos_catalog_update::public_key(SEED).expect("invariant: valid seed")
    }

    #[test]
    fn signed_bundled_manifests_are_trusted() {
        let signature = myos_catalog_update::sign(TEXT, SEED).expect("invariant: valid seed");
        let manifest = trusted_manifest(TEXT, Some(&signature), &key(), Unsigned::Refuse)
            .expect("signed manifest");
        assert_eq!(manifest.catalog().map(|entry| entry.version), Some(7));
    }

    #[test]
    fn unsigned_or_forged_manifests_are_refused_in_release_builds() {
        let other = "0202020202020202020202020202020202020202020202020202020202020202";
        let forged = myos_catalog_update::sign(TEXT, other).expect("invariant: valid seed");
        assert!(trusted_manifest(TEXT, None, &key(), Unsigned::Refuse).is_none());
        assert!(trusted_manifest(TEXT, Some(&forged), &key(), Unsigned::Refuse).is_none());
        assert!(trusted_manifest(TEXT, Some(&forged), &key(), Unsigned::Accept).is_some());
    }
}
