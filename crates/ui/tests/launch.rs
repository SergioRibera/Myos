//! The window while the app starts: the brand and a progress line draw at
//! once, no screen exists until the shell hands the started app over, and
//! the screens replace the brand then; a start that ends without the app
//! says so. With `MYOS_UI_SNAPSHOT=<dir>` writes `launch-*.png`.

mod support;

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use freya::prelude::*;
use freya_testing::TestingRunner;
use freya_testing::prelude::find;
use myos_core::profile::Theme;
use myos_ui::nav::Nav;
use myos_ui::platform::Recorder;
use myos_ui::{Feeds, Launch, LaunchRoot, ShellInit, Starter};
use myos_uikit::{FONT_FAMILY, ThemeMode, fonts};
use support::{Seed, start};

fn app() -> Element {
    LaunchRoot.into_element()
}

fn settle(test: &mut TestingRunner) {
    test.poll_n(Duration::from_millis(16), 8);
    test.sync_and_update();
}

/// A window of `size` over a launch that has not started yet.
fn window(size: (f32, f32)) -> (TestingRunner, Starter) {
    window_in(size, ThemeMode::System)
}

/// [`window`] with the appearance remembered from the last run.
fn window_in(size: (f32, f32), theme: ThemeMode) -> (TestingRunner, Starter) {
    let (launch, starter) = Launch::new(support::desktop(), theme);
    let (mut test, ()) = TestingRunner::new(
        app,
        size.into(),
        move |runner| {
            runner.provide_root_context(move || launch);
        },
        1.,
    );
    for face in fonts::FACES {
        test.set_fonts(HashMap::from([(FONT_FAMILY, face)]));
    }
    test.set_default_fonts(&[FONT_FAMILY.into()]);
    settle(&mut test);
    (test, starter)
}

fn shows(test: &TestingRunner, id: &str) -> bool {
    let label = myos_ui::catalog().text(id);
    test.query(&find::text(&label)).count() > 0
}

fn progress_lines(test: &TestingRunner) -> usize {
    test.query(&find::role(AccessibilityRole::ProgressIndicator))
        .count()
}

fn snap(test: &mut TestingRunner, name: &str) {
    let png = test.render();
    assert!(!png.is_empty(), "{name} renders");
    if let Some(dir) = support::snapshot_dir() {
        std::fs::create_dir_all(&dir).expect("snapshot dir");
        std::fs::write(dir.join(format!("{name}.png")), png.as_bytes()).expect("snapshot");
    }
}

#[test]
fn the_brand_shows_until_the_app_is_ready() {
    let harness = start("launch", Seed::Fresh, Theme::Dark);
    for (name, size) in [("compact", (390., 844.)), ("expanded", (1440., 900.))] {
        let (mut test, starter) = window(size);
        snap(&mut test, &format!("launch-loading-{name}"));
        assert_eq!(progress_lines(&test), 1, "the progress line draws at once");
        assert!(
            !shows(&test, "welcome-title"),
            "no screen before the app is ready"
        );
        let core = harness.core.clone();
        starter.ready(Box::new(move || ShellInit {
            core,
            platform: Rc::new(Recorder::default()),
            links: myos_app::links::PublicLinks::new("https://myos.example").expect("base"),
            environment: support::desktop(),
            feeds: Feeds::default(),
            start: Some(Nav::default()),
        }));
        settle(&mut test);
        settle(&mut test);
        snap(&mut test, &format!("launch-ready-{name}"));
        assert!(
            shows(&test, "welcome-title"),
            "the screens replace the brand once the app is ready"
        );
        assert_eq!(progress_lines(&test), 0, "the progress line is gone");
    }
}

#[test]
fn a_start_that_ends_without_the_app_says_so() {
    let (mut test, starter) = window((390., 844.));
    drop(starter);
    settle(&mut test);
    snap(&mut test, "launch-failed");
    assert!(shows(&test, "launch-failed-title"), "the failure is said");
    assert_eq!(progress_lines(&test), 0, "nothing pretends to load");
}

/// The color of the top-left pixel of the rendered window.
fn corner(test: &mut TestingRunner) -> [u8; 3] {
    use freya::engine::prelude::{AlphaType, ColorType, ImageInfo, SkImage, raster_n32_premul};
    let image = SkImage::from_encoded(test.render()).expect("the runner encodes a valid PNG");
    let mut surface = raster_n32_premul((image.width(), image.height())).expect("a raster surface");
    surface.canvas().draw_image(&image, (0, 0), None);
    let info = ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Unpremul, None);
    let mut pixel = [0_u8; 4];
    assert!(
        surface.read_pixels(&info, &mut pixel, 4, (2, 2)),
        "pixels are readable"
    );
    [pixel[0], pixel[1], pixel[2]]
}

#[test]
fn the_brand_draws_in_the_appearance_chosen_last_time() {
    let ground = |color: Color| [color.r(), color.g(), color.b()];
    let (mut dark, _dark_start) = window_in((390., 844.), ThemeMode::Dark);
    assert_eq!(
        corner(&mut dark),
        ground(myos_uikit::Palette::DARK.ground),
        "a user who chose dark sees the dark ground from the first frame"
    );
    let (mut light, _light_start) = window_in((390., 844.), ThemeMode::Light);
    assert_eq!(
        corner(&mut light),
        ground(myos_uikit::Palette::LIGHT.ground),
        "and the light one for light"
    );
}
