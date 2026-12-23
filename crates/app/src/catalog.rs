//! The exercise and food catalog: what is installed, and search.
//!
//! The shell installs the bundled catalog and downloads signed updates
//! (its reference files live in its own directories) and applies them
//! through [`CatalogInfo::update`], so screens re-read.

use std::sync::Arc;

use myos_core::exercise::ExerciseId;
use myos_store::FoodId;
use myos_store::catalog::{CatalogSource, FoodFactsInfo, Hit, Product};

use crate::Core;
use crate::backend::Backend;
use crate::error::AppError;
use crate::state::{Empty, Screen};

/// Exercises shown per search.
const SEARCH_LIMIT: u32 = 30;

/// What is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogState {
    /// Data version of the exercise catalog.
    pub version: u32,
    /// Exercises offered.
    pub exercises: usize,
}

/// Catalog use cases.
#[derive(Debug)]
pub struct CatalogInfo<B> {
    core: Arc<Core<B>>,
}

impl<B: Backend> CatalogInfo<B> {
    pub(crate) const fn new(core: Arc<Core<B>>) -> Self {
        Self { core }
    }

    /// Where the installed catalog's data comes from, with the license and
    /// attribution of each source (empty without a catalog).
    pub fn sources(&self) -> Result<Vec<CatalogSource>, AppError> {
        self.core
            .db
            .read("read catalog sources", myos_store::Store::catalog_sources)
    }

    /// License and attribution of the products file of the region, if one
    /// is attached.
    pub fn food_facts(&self) -> Result<Option<FoodFactsInfo>, AppError> {
        self.core
            .db
            .read("read food facts", myos_store::Store::food_facts_info)
    }

    /// The installed catalog; [`Empty::NoCatalog`] before the first install.
    #[must_use]
    pub fn state(&self) -> Screen<CatalogState> {
        let result = self.core.db.read("read catalog", |store| {
            let catalog = store.catalog()?;
            Ok(CatalogState {
                version: catalog.version,
                exercises: catalog.active().count(),
            })
        });
        Screen::from_result_or_empty(result, |state| {
            (state.exercises == 0).then_some(Empty::NoCatalog)
        })
    }

    /// Attach or replace reference files (the shell's catalog installer
    /// and updater); screens re-read afterwards.
    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut myos_store::Store) -> T,
    ) -> Result<T, AppError> {
        self.core.db.with_store(change)
    }

    /// Exercises matching `query` in the app language.
    pub fn search_exercises(&self, query: &str) -> Result<Vec<Hit<ExerciseId>>, AppError> {
        let language = self.core.language();
        self.core.db.read("search exercises", |store| {
            store.search_exercises(query, &language, SEARCH_LIMIT)
        })
    }

    /// Foods matching `query`.
    pub fn search_foods(&self, query: &str) -> Result<Vec<Hit<FoodId>>, AppError> {
        let language = self.core.language();
        self.core.db.read("search foods", |store| {
            store.search_foods(query, &language, SEARCH_LIMIT)
        })
    }

    /// The product with `barcode` (Open Food Facts), if downloaded.
    pub fn product(&self, barcode: &str) -> Result<Option<Product>, AppError> {
        self.core
            .db
            .read("read product", |store| store.product(barcode))
    }
}
