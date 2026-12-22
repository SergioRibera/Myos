//! Every component in every variant, as sections the example shows and
//! the render tests snapshot. Shared by the `gallery` example and
//! `tests/render.rs`; the sections live in sibling modules at the crate
//! root of both.

#![expect(
    unreachable_pub,
    reason = "gallery modules are shared by the example and the render test through #[path]"
)]

use std::borrow::Cow;

use freya::prelude::*;
use myos_uikit::{self as ui, TextRole, ThemeMode, Tone, WidthClass};

/// One block of the gallery.
#[derive(Clone, Copy)]
pub struct Section {
    /// File name of its snapshot.
    pub id: &'static str,
    /// Heading message id.
    pub title: &'static str,
    /// Height the snapshot needs for one appearance.
    pub height: f32,
    /// Width class it is laid out for.
    pub class: WidthClass,
    /// A whole screen: no padding, no heading.
    pub bleed: bool,
    /// Builds the content.
    pub build: fn() -> Element,
}

const fn part(
    id: &'static str,
    title: &'static str,
    height: f32,
    build: fn() -> Element,
) -> Section {
    Section {
        id,
        title,
        height,
        class: WidthClass::Compact,
        bleed: false,
        build,
    }
}

const fn screen(
    id: &'static str,
    height: f32,
    class: WidthClass,
    build: fn() -> Element,
) -> Section {
    Section {
        id,
        title: "",
        height,
        class,
        bleed: true,
        build,
    }
}

/// Width of one appearance column in a snapshot, by width class.
#[must_use]
pub const fn column_width(class: WidthClass) -> f32 {
    match class {
        WidthClass::Compact => 390.,
        WidthClass::Medium => 820.,
        WidthClass::Expanded => 1280.,
    }
}

/// Message of the kit catalog in the interface language.
pub fn t(id: &str) -> Cow<'static, str> {
    Cow::Owned(ui::catalog().text(id))
}

/// Section heading.
pub fn heading(text: &str) -> ui::Text {
    ui::Text::new(text.to_uppercase())
        .role(TextRole::Label)
        .tone(Tone::Subtle)
}

/// Caption over a variant.
pub fn caption(text: &'static str) -> ui::Text {
    ui::Text::new(text)
        .role(TextRole::Caption)
        .tone(Tone::Subtle)
}

/// Horizontal group with the kit's gap; wraps when large text makes its
/// items wider than the column.
pub fn row() -> Rect {
    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::wrap_spacing(ui::Space::SM))
        .spacing(ui::Space::SM)
        .cross_align(Alignment::Center)
}

/// Vertical group with the kit's gap.
pub fn column() -> Rect {
    rect().width(Size::fill()).spacing(ui::Space::MD)
}

/// Every section, in reading order.
pub const SECTIONS: &[Section] = &[
    part(
        "tokens",
        "gallery-section-tokens",
        640.,
        crate::basics::tokens,
    ),
    part(
        "buttons",
        "gallery-section-buttons",
        760.,
        crate::basics::buttons,
    ),
    part("chips", "gallery-section-chips", 560., crate::basics::chips),
    part(
        "navigation",
        "gallery-section-navigation",
        700.,
        crate::navigation::bars,
    ),
    part(
        "inputs",
        "gallery-section-inputs",
        1080.,
        crate::inputs::fields,
    ),
    part(
        "controls",
        "gallery-section-controls",
        1330.,
        crate::inputs::controls,
    ),
    part(
        "pickers",
        "gallery-section-pickers",
        1040.,
        crate::inputs::pickers,
    ),
    part(
        "lists",
        "gallery-section-lists",
        1100.,
        crate::feedback::lists,
    ),
    part(
        "cards",
        "gallery-section-cards",
        1500.,
        crate::feedback::cards,
    ),
    part(
        "states",
        "gallery-section-states",
        1300.,
        crate::feedback::states,
    ),
    screen("sheet", 844., WidthClass::Compact, crate::feedback::sheet),
    screen("why", 844., WidthClass::Compact, crate::feedback::why),
    screen("dialog", 620., WidthClass::Compact, crate::feedback::dialog),
    screen("toast", 420., WidthClass::Compact, crate::feedback::toast),
    screen(
        "dialog-expanded",
        620.,
        WidthClass::Expanded,
        crate::feedback::dialog,
    ),
    part(
        "progress",
        "gallery-section-progress",
        760.,
        crate::data::progress,
    ),
    part(
        "charts",
        "gallery-section-charts",
        1160.,
        crate::data::charts,
    ),
    part("map", "gallery-section-map", 1290., crate::data::map),
    part("share", "gallery-section-share", 420., crate::data::share),
    screen(
        "shell-compact",
        844.,
        WidthClass::Compact,
        crate::navigation::shell,
    ),
    screen(
        "shell-medium",
        720.,
        WidthClass::Medium,
        crate::navigation::shell,
    ),
    screen(
        "shell-expanded",
        900.,
        WidthClass::Expanded,
        crate::navigation::shell,
    ),
];

/// Runs a section builder as its own component, so its hooks and theme
/// reads happen inside the section's theme and width scopes.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Body(&'static str);

impl Component for Body {
    fn render(&self) -> impl IntoElement {
        rect().width(Size::fill()).maybe_child(
            SECTIONS
                .iter()
                .find(|section| section.id == self.0)
                .map(|section| (section.build)()),
        )
    }
}

/// One section in one appearance, at its width class.
#[must_use]
pub fn section_in(section: Section, mode: ThemeMode) -> Element {
    ui::ThemeScope::new(mode)
        .width(Size::px(column_width(section.class)))
        .height(Size::fill())
        .child(
            ui::WidthScope::new(section.class)
                .expanded()
                .padding(if section.bleed { 0. } else { ui::Space::XL })
                .spacing(ui::Space::MD)
                .maybe_child((!section.bleed).then(|| heading(&t(section.title))))
                .child(Body(section.id)),
        )
        .into_element()
}

/// A section in both appearances, dark on the left.
#[must_use]
pub fn section_pair(section: Section) -> Element {
    rect()
        .horizontal()
        .child(section_in(section, ThemeMode::Dark))
        .child(section_in(section, ThemeMode::Light))
        .into_element()
}
