use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::fit;
use super::layout::strut;
use super::press::use_press;
use super::states::Spinner;
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::motion::use_press_fill;
use crate::theme::use_theme;
use crate::tokens::{Dimen, Palette, Space, Stroke, TextRole, TextRoleExt};

/// Visual weight of a [`Button`] (Penpot property `Tipo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ButtonKind {
    /// The one main action of a screen.
    #[default]
    Primary,
    /// Other actions.
    Secondary,
    /// Low-emphasis actions, outlined.
    Ghost,
    /// Irreversible actions (delete data, revoke access).
    Destructive,
    /// Text only, for inline actions such as "Deshacer".
    Plain,
}

/// Height of a [`Button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ButtonSize {
    /// 60 px: the one call to action at the bottom of a phone screen.
    Large,
    /// 56 px, full-width actions (Penpot component `Botón`).
    #[default]
    Regular,
    /// 40 px: desktop page headers, dialog rows.
    Medium,
    /// 28 px, actions inside cards.
    Small,
}

struct Colors {
    fill: Option<Color>,
    pressed: Color,
    border: Option<Color>,
    ink: Color,
}

impl ButtonKind {
    const fn colors(self, palette: &Palette, size: ButtonSize) -> Colors {
        match self {
            Self::Primary => Colors {
                fill: Some(palette.cta),
                pressed: palette.cta_pressed,
                border: None,
                ink: palette.on_cta,
            },
            Self::Secondary => Colors {
                fill: Some(palette.surface_raised),
                pressed: palette.surface_sunken,
                border: None,
                ink: palette.ink,
            },
            Self::Ghost => Colors {
                fill: None,
                pressed: palette.surface_raised,
                border: Some(palette.line),
                ink: match size {
                    ButtonSize::Large | ButtonSize::Regular | ButtonSize::Medium => palette.ink,
                    ButtonSize::Small => palette.ink_muted,
                },
            },
            Self::Destructive => Colors {
                fill: Some(palette.excess_surface),
                pressed: palette.excess_surface_pressed,
                border: None,
                ink: palette.excess,
            },
            Self::Plain => Colors {
                fill: None,
                pressed: palette.surface_raised,
                border: None,
                ink: palette.ink_muted,
            },
        }
    }
}

/// Pill button (Penpot component `Botón`: Tipo × Estado × Tema).
///
/// Sizes to its label by default; `.expanded()` or `.width(..)` stretch it.
/// Height and padding are fixed by [`ButtonSize`].
///
/// ```rust,no_run
/// # use freya::prelude::*;
/// # use myos_uikit as ui;
/// fn app() -> impl IntoElement {
///     ui::Button::primary("Empezar sesión").expanded().on_press(|| println!("start"))
/// }
/// ```
#[derive(Clone, PartialEq)]
pub struct Button {
    label: Cow<'static, str>,
    kind: ButtonKind,
    size: ButtonSize,
    icon: Option<IconName>,
    enabled: bool,
    loading: bool,
    on_press: Option<Action>,
    layout: LayoutData,
}

impl Button {
    /// A regular button of `kind`.
    #[must_use]
    pub fn new(kind: ButtonKind, label: impl Into<Cow<'static, str>>) -> Self {
        Self {
            label: label.into(),
            kind,
            size: ButtonSize::Regular,
            icon: None,
            enabled: true,
            loading: false,
            on_press: None,
            layout: LayoutData::default(),
        }
    }

    /// Main action.
    #[must_use]
    pub fn primary(label: impl Into<Cow<'static, str>>) -> Self {
        Self::new(ButtonKind::Primary, label)
    }

    /// Secondary action.
    #[must_use]
    pub fn secondary(label: impl Into<Cow<'static, str>>) -> Self {
        Self::new(ButtonKind::Secondary, label)
    }

    /// Low-emphasis action.
    #[must_use]
    pub fn ghost(label: impl Into<Cow<'static, str>>) -> Self {
        Self::new(ButtonKind::Ghost, label)
    }

    /// Irreversible action.
    #[must_use]
    pub fn destructive(label: impl Into<Cow<'static, str>>) -> Self {
        Self::new(ButtonKind::Destructive, label)
    }

    /// Text-only action.
    #[must_use]
    pub fn plain(label: impl Into<Cow<'static, str>>) -> Self {
        Self::new(ButtonKind::Plain, label)
    }

    /// Height.
    #[must_use]
    pub const fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// Shortcut for [`ButtonSize::Small`].
    #[must_use]
    pub const fn small(self) -> Self {
        self.size(ButtonSize::Small)
    }

    /// Icon before the label.
    #[must_use]
    pub const fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Disabled buttons are dimmed and ignore input.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Work in progress: a spinner replaces the icon and presses are
    /// ignored, so the action cannot run twice.
    #[must_use]
    pub const fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Called on click, tap, Enter or Space.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

impl LayoutExt for Button {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for Button {}

/// A button drawn under the platform's minimum target (the small size)
/// takes the target's height, the drawing centered in it; the caller's
/// layout moves to the outer box.
fn within_target(body: Rect, layout: &LayoutData, height: f32, target: f32) -> Rect {
    if height >= target {
        return body;
    }
    let fills = !matches!(layout.layout.width, Size::Inner);
    rect()
        .layout(layout.clone())
        .height(Size::auto())
        .horizontal()
        .cross_align(Alignment::Center)
        .child(strut(target))
        .child(
            body.margin(0.)
                .position(Position::default())
                .maybe(fills, |el| el.width(Size::fill())),
        )
}

impl Button {
    /// The label: centered lines when the caller set a width, else one line
    /// while it fits in a row of the window.
    fn text(&self, role: TextRole, ink: Color, padding: f32, wraps: bool) -> Label {
        let text = label().text(self.label.clone()).text_role(role).color(ink);
        if wraps {
            text.width(Size::fill())
                .text_align(TextAlign::Center)
                .max_lines(fit::use_lines(2))
                .text_overflow(TextOverflow::Ellipsis)
        } else if fit::use_overflows_row(
            &self.label,
            role.style().size * use_environment().clamped_text_scale(),
            2. * padding,
        ) {
            text.max_lines(3).text_overflow(TextOverflow::Ellipsis)
        } else {
            text.max_lines(1)
        }
    }
}

impl Component for Button {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let colors = self.kind.colors(palette, self.size);
        let (height, padding, role, icon_size) = match self.size {
            ButtonSize::Large => (Dimen::BUTTON_LARGE, Space::XXL, TextRole::Action, 20.),
            ButtonSize::Regular => (Dimen::BUTTON, Space::XXL, TextRole::Action, 20.),
            ButtonSize::Medium => (Dimen::BUTTON_MEDIUM, Space::XL, TextRole::BodyStrong, 18.),
            ButtonSize::Small => (Dimen::BUTTON_SMALL, 14., TextRole::ActionSmall, 14.),
        };
        let height = role.control_height(height);
        let interactive = self.enabled && !self.loading;
        let fill = if interactive && press.active() {
            Some(colors.pressed)
        } else {
            colors.fill
        };
        let border = press.focus_border(palette.accent, false).or_else(|| {
            colors.border.map(|fill| {
                Border::new()
                    .fill(fill)
                    .width(Stroke::REGULAR)
                    .alignment(BorderAlignment::Inner)
            })
        });

        // Width, margin and position come from the caller; height and
        // padding belong to the size variant. A text-only button given a
        // width (as `.expanded()`) wraps a long label to two centered lines
        // and grows instead of overflowing; others keep one line while it fits
        // in a row of the window.
        let start = if self.loading {
            Some(
                Spinner::new()
                    .size(icon_size)
                    .color(colors.ink)
                    .into_element(),
            )
        } else {
            self.icon.map(|icon| {
                Icon::new(icon)
                    .size(icon_size)
                    .color(colors.ink)
                    .into_element()
            })
        };
        let wraps =
            start.is_none() && !matches!(self.layout.layout.width, Size::Inner | Size::FillMinimum);
        let text = self.text(role, colors.ink, padding, wraps);
        let content = rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(Space::SM)
            .maybe(wraps, |el| el.width(Size::flex(1.)))
            .maybe_child(start)
            .child(text);
        let body = rect()
            .layout(self.layout.clone())
            // The size variant decides the height (`.expanded()` fills the
            // width only); the strut below sets the minimum.
            .height(Size::auto())
            .padding((Space::XS, padding))
            .horizontal()
            .content(Content::flex())
            .main_align(Alignment::Center)
            .cross_align(Alignment::Center)
            .corner_radius(height / 2.)
            .background(use_press_fill(
                fill.unwrap_or_else(|| colors.pressed.with_a(0)),
            ))
            .border(border)
            .child(strut(Space::XS.mul_add(-2., height)))
            .child(content);
        let body = within_target(
            body,
            &self.layout,
            height,
            use_environment().pointer.min_target(),
        );
        let body = body.a11y_builder({
            let loading = self.loading;
            move |node| {
                if loading {
                    node.set_busy();
                }
            }
        });
        if self.loading && self.enabled {
            // Keep the full color while busy; only input is blocked.
            return press.wire(body, AccessibilityRole::Button, true, None);
        }
        press.wire(
            body,
            AccessibilityRole::Button,
            self.enabled,
            self.on_press.as_ref(),
        )
    }
}
