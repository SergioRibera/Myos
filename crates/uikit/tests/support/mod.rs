//! Shared helpers of the uikit integration tests: a runner with the kit's
//! fonts, pixel reads of a rendered frame and node lookups by text.

#![allow(
    dead_code,
    unreachable_pub,
    reason = "each test binary uses a different subset of the helpers"
)]

pub mod cut;

use std::collections::HashMap;

use freya::engine::prelude::{AlphaType, ColorType, ImageInfo, SkData, SkImage, raster_n32_premul};
use freya::prelude::*;
use freya_testing::TestingRunner;
use freya_testing::find;
use myos_uikit::{FONT_FAMILY, fonts};

/// Runner for `app` at `size` logical px, with the kit's fonts loaded.
pub fn runner(app: fn() -> Element, size: (f32, f32)) -> TestingRunner {
    runner_scaled(app, size, 1.)
}

/// Runner for `app` on a `size` physical px surface at `scale` physical px
/// per logical px, with the kit's fonts loaded.
pub fn runner_scaled(app: fn() -> Element, size: (f32, f32), scale: f32) -> TestingRunner {
    let (mut test, ()) = TestingRunner::new(app, size.into(), |_| (), f64::from(scale));
    // One call per face: the map is keyed by family name.
    for face in fonts::FACES {
        test.set_fonts(HashMap::from([(FONT_FAMILY, face)]));
    }
    test.set_default_fonts(&[FONT_FAMILY.into()]);
    test.sync_and_update();
    test
}

/// Writes `png` as `<name>.png` under `MYOS_UIKIT_SNAPSHOT`, if set.
pub fn save(png: &SkData, name: &str) {
    if let Some(dir) = std::env::var_os("MYOS_UIKIT_SNAPSHOT") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("snapshot dir is writable");
        std::fs::write(dir.join(format!("{name}.png")), png.as_bytes())
            .expect("snapshot dir is writable");
    }
}

/// A decoded frame, RGBA, one byte per channel.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    data: Vec<u8>,
}

impl Frame {
    /// Renders `test` (saving it as `name`) and decodes the pixels.
    pub fn capture(test: &mut TestingRunner, name: &str) -> Self {
        test.sync_and_update();
        let png = test.render();
        save(&png, name);
        let image = SkImage::from_encoded(png).expect("the runner encodes a valid PNG");
        let (width, height) = (image.width(), image.height());
        let mut surface =
            raster_n32_premul((width, height)).expect("a raster surface of the frame's size");
        surface.canvas().draw_image(&image, (0, 0), None);
        let info = ImageInfo::new(
            (width, height),
            ColorType::RGBA8888,
            AlphaType::Unpremul,
            None,
        );
        let width = usize::try_from(width).expect("positive width");
        let height = usize::try_from(height).expect("positive height");
        let mut data = vec![0; width * height * 4];
        assert!(
            surface.read_pixels(&info, &mut data, width * 4, (0, 0)),
            "pixels of the frame are readable"
        );
        Self {
            width,
            height,
            data,
        }
    }

    /// Color at `(x, y)`.
    pub fn at(&self, x: usize, y: usize) -> Color {
        let i = (y * self.width + x) * 4;
        Color::from_argb(
            self.data[i + 3],
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
        )
    }

    /// Color at the logical point `(x, y)`.
    pub fn at_point(&self, x: f32, y: f32) -> Color {
        self.at(px(x), px(y))
    }

    /// Color at the center of `area`.
    pub fn at_center(&self, area: Area) -> Color {
        let center = area.center();
        self.at(px(center.x), px(center.y))
    }

    /// Bounds of the pixels inside `area` that differ from `background`
    /// by more than a third of the channel range: the ink drawn there.
    /// `None` when nothing is drawn.
    pub fn ink(&self, area: Area, background: Color) -> Option<Area> {
        self.ink_above(area, background, 85)
    }

    /// Like [`Self::ink`], counting pixels that differ from `background` by
    /// more than `threshold` per channel (faint lines and borders).
    pub fn ink_above(&self, area: Area, background: Color, threshold: u8) -> Option<Area> {
        let (x0, y0) = (px(area.min_x()), px(area.min_y()));
        let (x1, y1) = (
            px(area.max_x()).min(self.width),
            px(area.max_y()).min(self.height),
        );
        let mut bounds: Option<(usize, usize, usize, usize)> = None;
        for y in y0..y1 {
            for x in x0..x1 {
                if distance(self.at(x, y), background) > threshold {
                    bounds = Some(match bounds {
                        None => (x, y, x, y),
                        Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
                    });
                }
            }
        }
        bounds.map(|(a, b, c, d)| {
            Area::new(
                (lossy(a), lossy(b)).into(),
                (lossy(c - a + 1), lossy(d - b + 1)).into(),
            )
        })
    }
}

/// Largest channel difference between two colors.
pub fn distance(a: Color, b: Color) -> u8 {
    [
        a.r().abs_diff(b.r()),
        a.g().abs_diff(b.g()),
        a.b().abs_diff(b.b()),
    ]
    .into_iter()
    .max()
    .unwrap_or(0)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "frame coordinates are small and positive"
)]
fn px(value: f32) -> usize {
    value.max(0.).round() as usize
}

#[expect(clippy::cast_precision_loss, reason = "frame coordinates are small")]
pub const fn lossy(value: usize) -> f32 {
    value as f32
}

/// Layout area of the only label reading `text`.
pub fn text_area(runner: &TestingRunner, text: &str) -> Area {
    runner.query(&find::text(text)).get().layout().area
}

/// Layout areas of every node with accessibility `role`, in tree order.
pub fn role_areas(test: &TestingRunner, role: AccessibilityRole) -> Vec<Area> {
    test.query(&find::role(role))
        .all()
        .into_iter()
        .map(|node| node.layout().area)
        .collect()
}
