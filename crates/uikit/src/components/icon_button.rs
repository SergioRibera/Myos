use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::badge::Signal;
use super::press::use_press;
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::motion::use_press_fill;
use crate::theme::use_theme;
use crate::tokens::{Dimen, Stroke};

/// Fill of an [`IconButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IconButtonKind {
    /// Round surface tile: header actions, back ("btn / notificaciones").
    #[default]
    Filled,
    /// Raised tile, for buttons inside cards (share in the routine editor).
    Raised,
    /// No fill until pressed: dense rows, toolbars.
    Plain,
    /// Hairline outline: secondary actions on a surface.
    Outlined,
}

/// Round icon-only button. The accessible name is required: there is no
/// visible label.
///
/// The visual is 44 px; the hit area grows to the platform minimum
/// ([`crate::Pointer::min_target`]) without moving the drawing.
#[derive(Clone, PartialEq)]
pub struct IconButton {
    icon: IconName,
    name: Cow<'static, str>,
    kind: IconButtonKind,
    size: f32,
    dot: Option<Signal>,
    selected: bool,
    enabled: bool,
    on_press: Option<Action>,
}

impl IconButton {
    /// Filled button showing `icon`, announced as `name`.
    #[must_use]
    pub fn new(icon: IconName, name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            icon,
            name: name.into(),
            kind: IconButtonKind::Filled,
            size: Dimen::ICON_BUTTON,
            dot: None,
            selected: false,
            enabled: true,
            on_press: None,
        }
    }

    /// Fill.
    #[must_use]
    pub const fn kind(mut self, kind: IconButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// Visual diameter (default 44; 36 inside dense rows).
    #[must_use]
    pub const fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Small dot at the top right: unread notifications, pending changes.
    #[must_use]
    pub const fn dot(mut self, signal: Signal) -> Self {
        self.dot = Some(signal);
        self
    }

    /// Toggled on (a filter panel open, a view chosen).
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Disabled buttons are dimmed and ignore input.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Called on click, tap, Enter or Space.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

impl Component for IconButton {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let target = use_environment().pointer.min_target().max(self.size);
        let press = use_press();
        let pressed = self.enabled && press.active();
        let (fill, ink) = match (self.kind, self.selected, pressed) {
            (_, true, _) => (palette.cta, palette.on_cta),
            (IconButtonKind::Filled, false, false) => (palette.surface, palette.ink),
            (IconButtonKind::Raised, false, false) => (palette.surface_raised, palette.ink),
            (IconButtonKind::Filled | IconButtonKind::Raised, false, true) => {
                (palette.surface_sunken, palette.ink)
            }
            (IconButtonKind::Plain | IconButtonKind::Outlined, false, false) => {
                (palette.surface_raised.with_a(0), palette.ink)
            }
            (IconButtonKind::Plain | IconButtonKind::Outlined, false, true) => {
                (palette.surface_raised, palette.ink)
            }
        };
        let outline = (self.kind == IconButtonKind::Outlined && !self.selected).then(|| {
            Border::new()
                .fill(palette.line)
                .width(Stroke::REGULAR)
                .alignment(BorderAlignment::Inner)
        });
        let border = press.focus_border(palette.accent, false).or(outline);
        let size = self.size;
        let dot = self.dot.map(|signal| {
            rect()
                .position(Position::new_absolute().top(size * 0.2).right(size * 0.2))
                .width(Size::px(9.))
                .height(Size::px(9.))
                .corner_radius(4.5)
                .background(signal.ink(palette))
        });
        let visual = rect()
            .width(Size::px(size))
            .height(Size::px(size))
            .center()
            .corner_radius(size / 2.)
            .background(use_press_fill(fill))
            .border(border)
            .child(Icon::new(self.icon).size(size * 0.55).color(ink))
            .maybe_child(dot);
        let body = rect()
            .width(Size::px(target))
            .height(Size::px(target))
            .center()
            .child(visual)
            .a11y_alt(self.name.to_string())
            .a11y_builder({
                let selected = self.selected;
                move |node| {
                    if selected {
                        node.set_selected(true);
                    }
                }
            });
        press.wire(
            body,
            AccessibilityRole::Button,
            self.enabled,
            self.on_press.as_ref(),
        )
    }
}
