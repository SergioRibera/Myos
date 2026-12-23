//! A sync whose progress nobody knows spins instead of showing a made-up
//! fraction; a known fraction shows its bar.

mod support;

use std::cell::Cell;

use freya::prelude::*;
use myos_uikit::{self as ui, ThemeMode};

thread_local! {
    static PROGRESS: Cell<Option<f32>> = const { Cell::new(None) };
}

fn app() -> Element {
    ui::use_provide_environment(ui::Environment::default());
    ui::ThemeScope::new(ThemeMode::Dark)
        .expanded()
        .padding(20.)
        .child(ui::SyncBanner::new(
            ui::SyncStatus::Syncing {
                progress: PROGRESS.with(Cell::get),
            },
            "Syncing",
        ))
        .into_element()
}

#[test]
fn an_unknown_progress_spins() {
    PROGRESS.with(|cell| cell.set(None));
    let test = support::runner(app, (390., 120.));
    assert_eq!(
        support::role_areas(&test, AccessibilityRole::ProgressIndicator).len(),
        1,
        "a spinner"
    );
    PROGRESS.with(|cell| cell.set(Some(0.6)));
    let test = support::runner(app, (390., 120.));
    assert!(
        support::role_areas(&test, AccessibilityRole::ProgressIndicator).is_empty(),
        "the bar instead"
    );
}
