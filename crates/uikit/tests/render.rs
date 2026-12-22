//! Renders every gallery section headless in both appearances. Catches
//! panics in any component and, with `MYOS_UIKIT_SNAPSHOT=<dir>`, writes
//! one PNG per section (dark on the left, light on the right) for a visual
//! check against the Penpot boards.

#[path = "../examples/gallery/basics.rs"]
mod basics;
#[path = "../examples/gallery/data.rs"]
mod data;
#[path = "../examples/gallery/feedback.rs"]
mod feedback;
#[path = "../examples/gallery/inputs.rs"]
mod inputs;
#[path = "../examples/gallery/navigation.rs"]
mod navigation;
#[path = "../examples/gallery/view.rs"]
mod view;

use std::collections::HashMap;
use std::path::PathBuf;

use freya::prelude::*;
use freya_testing::TestingRunner;
use myos_uikit::{FONT_FAMILY, fonts};

fn snapshot_dir() -> Option<PathBuf> {
    std::env::var_os("MYOS_UIKIT_SNAPSHOT").map(PathBuf::from)
}

fn runner(app: fn() -> Element, size: (f32, f32)) -> TestingRunner {
    let (mut test, ()) = TestingRunner::new(app, size.into(), |_| (), 1.);
    // One call per face: the map is keyed by family name.
    for face in fonts::FACES {
        test.set_fonts(HashMap::from([(FONT_FAMILY, face)]));
    }
    test.set_default_fonts(&[FONT_FAMILY.into()]);
    test.sync_and_update();
    test
}

fn render_section(index: usize, environment: myos_uikit::Environment, suffix: &str) {
    let section = view::SECTIONS[index];
    thread_local! {
        static CURRENT: std::cell::Cell<(usize, Option<myos_uikit::Environment>)> =
            const { std::cell::Cell::new((0, None)) };
    }
    CURRENT.with(|current| current.set((index, Some(environment))));
    fn app() -> Element {
        let (index, environment) = CURRENT.with(std::cell::Cell::get);
        myos_uikit::use_provide_environment(environment.unwrap_or_default());
        view::section_pair(view::SECTIONS[index])
    }
    let width = view::column_width(section.class) * 2.;
    let mut test = runner(app, (width, section.height));
    // Overlays measure their content before they settle.
    test.poll(
        std::time::Duration::from_millis(16),
        std::time::Duration::from_millis(400),
    );
    test.sync_and_update();
    let png = test.render();
    assert!(!png.is_empty(), "{} renders", section.id);
    if let Some(dir) = snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir is writable");
        std::fs::write(
            dir.join(format!("{}{suffix}.png", section.id)),
            png.as_bytes(),
        )
        .expect("snapshot dir is writable");
    }
}

#[test]
fn every_section_renders_in_both_appearances() {
    for index in 0..view::SECTIONS.len() {
        render_section(index, myos_uikit::Environment::default(), "");
    }
}

/// The largest text size the layouts support, reduced motion, Android
/// targets and a notched phone: nothing may panic, and the snapshots show
/// how layouts reflow.
#[test]
fn every_section_renders_with_large_text_and_insets() {
    let environment = myos_uikit::Environment {
        text_scale: 2.,
        reduced_motion: true,
        pointer: myos_uikit::Pointer::TouchAndroid,
        safe_area: myos_uikit::Insets {
            top: 47.,
            right: 0.,
            bottom: 34.,
            left: 0.,
        },
        ..myos_uikit::Environment::default()
    };
    for index in 0..view::SECTIONS.len() {
        render_section(index, environment, "-large-text");
    }
}
