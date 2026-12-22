use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::press::use_press;
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::motion::use_press_fill;
use crate::theme::use_theme;
use crate::tokens::{TextRole, TextRoleExt};

/// Penpot geometry of a tile (`tipo / Fuerza` on the register sheet).
struct Geometry;

impl Geometry {
    /// Inset of the icon and the text from the top and the sides.
    const INSET: f32 = 14.;
    /// Inset under the detail line. Penpot's tile is 102 px tall: 14 + 40
    /// (icon) + 8 + 19.2 (title) + 14.4 (detail) leaves 6.4. The tile has
    /// no fixed height, so it grows with the user's text size.
    const BOTTOM: f32 = 6.4;
    /// Icon tile side and radius.
    const ICON_TILE: f32 = 40.;
    const ICON_RADIUS: f32 = 14.;
    /// Gap between the icon tile and the title.
    const ICON_GAP: f32 = 8.;
    /// Tile corner radius.
    const RADIUS: f32 = 22.;
    /// Line height of both lines.
    const LINE_HEIGHT: f32 = 1.2;
    /// Title size and weight (16/800).
    const TITLE: (f32, i32) = (16., 800);
    /// Detail size and weight (12/500).
    const DETAIL: (f32, i32) = (12., 500);
}

/// Square-ish tile that starts an activity: icon tile, title and a short
/// detail line ("Fuerza" / "Series, peso, RPE" on the register sheet).
///
/// Penpot draws it 102 px tall; it keeps that height at the default text
/// size and grows only with the user's text size. Two tiles usually share a
/// row, each with `Size::flex(1.)` (the default width).
#[derive(Clone, PartialEq)]
pub struct KindTile {
    icon: IconName,
    title: Cow<'static, str>,
    detail: Cow<'static, str>,
    on_press: Option<Action>,
    layout: LayoutData,
}

impl KindTile {
    /// Tile reading `title` over `detail`.
    #[must_use]
    pub fn new(
        icon: IconName,
        title: impl Into<Cow<'static, str>>,
        detail: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            icon,
            title: title.into(),
            detail: detail.into(),
            on_press: None,
            layout: LayoutData::default(),
        }
        .width(Size::flex(1.))
    }

    /// Called when pressed.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

impl LayoutExt for KindTile {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for KindTile {}

impl Component for KindTile {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let fill = if press.active() {
            palette.surface_sunken
        } else {
            palette.surface_raised
        };
        let scale = use_environment().clamped_text_scale();
        // The role brings the family; the tile's own sizes replace the
        // role's and follow the user's text size the same way.
        let line = |text: Cow<'static, str>, (size, weight): (f32, i32), color: Color| {
            label()
                .width(Size::fill())
                .text(text)
                .text_role(TextRole::Body)
                .font_size(size * scale)
                .font_weight(weight)
                .letter_spacing(0.)
                .line_height(Geometry::LINE_HEIGHT)
                .color(color)
        };
        let body = rect()
            .layout(self.layout.clone())
            .height(Size::auto())
            .padding((
                Geometry::INSET,
                Geometry::INSET,
                Geometry::BOTTOM,
                Geometry::INSET,
            ))
            .corner_radius(Geometry::RADIUS)
            .background(use_press_fill(fill))
            .border(press.focus_border(palette.accent, true))
            .child(
                rect()
                    .width(Size::px(Geometry::ICON_TILE))
                    .height(Size::px(Geometry::ICON_TILE))
                    .margin((0., 0., Geometry::ICON_GAP, 0.))
                    .center()
                    .corner_radius(Geometry::ICON_RADIUS)
                    .background(palette.ground)
                    .child(Icon::new(self.icon).color(palette.accent)),
            )
            .child(line(self.title.clone(), Geometry::TITLE, palette.ink))
            .child(line(
                self.detail.clone(),
                Geometry::DETAIL,
                palette.ink_subtle,
            ))
            .a11y_alt(format!("{}. {}", self.title, self.detail));
        press.wire(
            body,
            AccessibilityRole::Button,
            true,
            self.on_press.as_ref(),
        )
    }
}
