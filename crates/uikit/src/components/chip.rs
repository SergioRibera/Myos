use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::fit;
use super::press::use_press;
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::motion::use_press_fill;
use crate::theme::use_theme;
use crate::tokens::{Dimen, Palette, Radius, Space, TextRole, TextRoleExt};

/// Training status of a muscle against its range. Shared by chips, alert
/// dots and the muscle map legend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// Below the range.
    Deficit,
    /// Above the range.
    Excess,
    /// Inside the range.
    InRange,
}

impl Status {
    /// Dot color of this status.
    #[must_use]
    pub const fn color(self, palette: &Palette) -> Color {
        match self {
            Self::Deficit => palette.deficit,
            Self::Excess => palette.excess,
            Self::InRange => palette.accent,
        }
    }
}

/// Variant of a [`Chip`] (Penpot property `Tipo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ChipKind {
    /// Plain metadata ("45 min").
    #[default]
    Neutral,
    /// Chosen filter or option.
    Selected,
    /// A status with its colored dot.
    Status(Status),
}

/// Compact label (Penpot component `Chip`). Pressable when it has
/// [`Self::on_press`], e.g. as a filter.
#[derive(Clone, PartialEq)]
pub struct Chip {
    label: Cow<'static, str>,
    kind: ChipKind,
    icon: Option<IconName>,
    count: Option<u32>,
    outlined: bool,
    enabled: bool,
    on_press: Option<Action>,
}

impl Chip {
    /// A neutral chip.
    #[must_use]
    pub fn new(label: impl Into<Cow<'static, str>>) -> Self {
        Self {
            label: label.into(),
            kind: ChipKind::Neutral,
            icon: None,
            count: None,
            outlined: false,
            enabled: true,
            on_press: None,
        }
    }

    /// Icon before the label (meta chips: "45 min", "5 ejercicios").
    #[must_use]
    pub const fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Count after the label (filters: "Con alertas 5").
    #[must_use]
    pub const fn count(mut self, count: u32) -> Self {
        self.count = Some(count);
        self
    }

    /// Hairline outline and no fill when not selected: filter chips on a
    /// desktop page ground.
    #[must_use]
    pub const fn outlined(mut self) -> Self {
        self.outlined = true;
        self
    }

    /// Disabled chips are dimmed and ignore input.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Variant.
    #[must_use]
    pub const fn kind(mut self, kind: ChipKind) -> Self {
        self.kind = kind;
        self
    }

    /// Shortcut for [`ChipKind::Selected`] when `selected`, neutral otherwise.
    #[must_use]
    pub const fn selected(self, selected: bool) -> Self {
        self.kind(if selected {
            ChipKind::Selected
        } else {
            ChipKind::Neutral
        })
    }

    /// Shortcut for [`ChipKind::Status`].
    #[must_use]
    pub const fn status(self, status: Status) -> Self {
        self.kind(ChipKind::Status(status))
    }

    /// Makes the chip pressable.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

impl Component for Chip {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let selected = self.kind == ChipKind::Selected;
        let pressed = self.enabled && press.active();
        let rest = if self.outlined {
            palette.surface
        } else {
            palette.surface_raised
        };
        let (fill, ink) = match (selected, pressed) {
            (true, false) => (palette.cta, palette.on_cta),
            (true, true) => (palette.cta_pressed, palette.on_cta),
            (false, false) => (rest, palette.ink_muted),
            (false, true) => (palette.surface_sunken, palette.ink_muted),
        };
        let outline = (self.outlined && !selected).then(|| {
            Border::new()
                .fill(palette.line)
                .width(crate::tokens::Stroke::HAIRLINE)
                .alignment(BorderAlignment::Inner)
        });
        // Actions ("Comida", "Mi plan") get an accent icon; metadata
        // ("45 min") stays quiet.
        let icon_color = match (self.kind, self.on_press.is_some()) {
            (ChipKind::Selected, _) => palette.on_cta,
            (ChipKind::Neutral | ChipKind::Status(_), true) => palette.accent,
            (ChipKind::Neutral | ChipKind::Status(_), false) => palette.ink_muted,
        };
        let dot = match self.kind {
            ChipKind::Status(status) => Some(status.color(palette)),
            ChipKind::Neutral | ChipKind::Selected => None,
        };
        let height = TextRole::Tag.control_height(Dimen::CHIP);
        let text = self.count.map_or_else(
            || self.label.clone(),
            |count| Cow::Owned(format!("{} {count}", self.label)),
        );
        // One line keeps the label's own width, so a row of chips wraps
        // instead of squeezing the last one.
        let size = TextRole::Tag.style().size * use_environment().clamped_text_scale();
        let long = fit::use_overflows_row(&text, size, 2. * Space::MD);
        let body = rect()
            // A chip as wide as a row goes to a row of its own.
            .maybe(long, |el| el.width(Size::px(fit::use_row())))
            .maybe(!long, |el| el.height(Size::px(height)))
            .padding((if long { Space::XS } else { 0. }, Space::MD))
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(6.)
            .corner_radius(Radius::CHIP.max(height / 2.))
            .background(use_press_fill(fill))
            .border(press.focus_border(palette.accent, false).or(outline))
            .maybe_child(
                self.icon
                    .map(|icon| Icon::new(icon).size(16.).color(icon_color)),
            )
            .maybe_child(dot.map(|color| {
                rect()
                    .width(Size::px(8.))
                    .height(Size::px(8.))
                    .corner_radius(4.)
                    .background(color)
            }))
            .child(
                label()
                    .text(text)
                    .text_role(TextRole::Tag)
                    .color(ink)
                    .max_lines(if long { 3 } else { 1 })
                    .maybe(long, |l| l.text_overflow(TextOverflow::Ellipsis)),
            );
        let role = if self.on_press.is_some() {
            AccessibilityRole::Button
        } else {
            AccessibilityRole::Label
        };
        // A pressable chip is drawn at its height but takes the platform's
        // minimum target, centered on the drawing.
        let target = use_environment().pointer.min_target();
        let body = if self.on_press.is_some() && height < target {
            rect()
                .height(Size::px(target))
                .main_align(Alignment::Center)
                .child(body)
        } else {
            body
        };
        let body = body.a11y_builder(move |node| {
            if selected {
                node.set_selected(true);
            }
        });
        press.wire(body, role, self.enabled, self.on_press.as_ref())
    }
}
