//! What a screen shows when it is not showing data: loading (spinner,
//! skeleton), nothing yet (empty state), something failed (error state),
//! and inline notices (banners).

use std::borrow::Cow;

use freya::animation::{AnimNum, Function, OnCreation, OnFinish, use_animation};
use freya::engine::prelude::{Paint, PaintCap, PaintStyle, Rect as SkRect};
use freya::prelude::*;

use super::Action;
use super::badge::Signal;
use super::button::{Button, ButtonSize};
use crate::icon::{Icon, IconName};
use crate::motion::use_reduced_motion;
use crate::theme::use_theme;
use crate::tokens::{Radius, Space, Stroke, TextRole, TextRoleExt};

/// Indeterminate progress: a turning arc. With reduced motion the arc
/// stands still and breathes instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spinner {
    size: f32,
    color: Option<Color>,
}

impl Default for Spinner {
    fn default() -> Self {
        Self {
            size: 24.,
            color: None,
        }
    }
}

impl Spinner {
    /// 24 px spinner in the ink color.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Diameter.
    #[must_use]
    pub const fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Arc color (default: primary ink).
    #[must_use]
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

impl Component for Spinner {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let reduced = use_reduced_motion();
        let turn = use_animation(move |conf| {
            conf.on_creation(OnCreation::Run);
            conf.on_finish(if reduced {
                OnFinish::reverse()
            } else {
                OnFinish::restart()
            });
            if reduced {
                AnimNum::new(0.35, 1.).time(700).function(Function::Sine)
            } else {
                AnimNum::new(0., 360.).time(900).function(Function::Linear)
            }
        });
        let value = turn.get().value();
        let color = self.color.unwrap_or(palette.ink);
        let size = self.size;
        let stroke = (size / 9.).max(2.);
        let painter = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            if let RenderTarget::Background { canvas, .. } = &ctx.target {
                let mut paint = Paint::default();
                paint.set_anti_alias(true);
                paint.set_style(PaintStyle::Stroke);
                paint.set_stroke_width(stroke);
                paint.set_stroke_cap(PaintCap::Round);
                paint.set_color(color);
                let inset = stroke / 2.;
                let bounds = SkRect::new(inset, inset, size - inset, size - inset);
                canvas.draw_arc(bounds, -90., 270., false, &paint);
            }
        });
        let body = rect()
            .width(Size::px(size))
            .height(Size::px(size))
            .background(painter)
            .a11y_role(AccessibilityRole::ProgressIndicator);
        if reduced {
            body.opacity(value)
        } else {
            body.rotation(value)
        }
    }
}

/// Placeholder block while content loads, the size of what will replace
/// it. Pulses softly; still with reduced motion.
#[derive(Debug, Clone, PartialEq)]
pub struct Skeleton {
    width: Size,
    height: f32,
    radius: f32,
}

impl Skeleton {
    /// Block `width` × `height` with rounded corners.
    #[must_use]
    pub const fn new(width: Size, height: f32) -> Self {
        Self {
            width,
            height,
            radius: 8.,
        }
    }

    /// A line of text in `role`, `width` long.
    #[must_use]
    pub fn text(width: Size, role: TextRole) -> Self {
        let style = role.style();
        Self::new(width, style.size * style.line_height).radius(4.)
    }

    /// A circle of `diameter` (avatars, rings).
    #[must_use]
    pub const fn circle(diameter: f32) -> Self {
        Self::new(Size::px(diameter), diameter).radius(diameter / 2.)
    }

    /// Corner radius.
    #[must_use]
    pub const fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }
}

impl Component for Skeleton {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let reduced = use_reduced_motion();
        let pulse = use_animation(move |conf| {
            conf.on_creation(if reduced {
                OnCreation::Finish
            } else {
                OnCreation::Run
            });
            conf.on_finish(if reduced {
                OnFinish::nothing()
            } else {
                OnFinish::reverse()
            });
            AnimNum::new(1., 0.55).time(900).function(Function::Sine)
        });
        let opacity = if reduced { 1. } else { pulse.get().value() };
        rect()
            .width(self.width.clone())
            .height(Size::px(self.height))
            .corner_radius(self.radius)
            .background(palette.surface_raised)
            .opacity(opacity)
            .a11y_role(AccessibilityRole::ProgressIndicator)
    }
}

/// Illustration slot of an [`EmptyState`].
#[derive(Clone, PartialEq)]
pub enum EmptyArt {
    /// A 56 px icon tile.
    Icon(IconName),
    /// Any element (the empty body map, a QR).
    Element(Element),
}

/// "Nothing here yet" (E1–E6, D4): art, a short title, one sentence that
/// says what fills it, and the action that does.
#[derive(Clone, PartialEq)]
pub struct EmptyState {
    art: Option<EmptyArt>,
    title: Cow<'static, str>,
    body: Cow<'static, str>,
    action: Option<(Cow<'static, str>, Option<IconName>, Action)>,
    secondary: Option<(Cow<'static, str>, Action)>,
    note: Option<Cow<'static, str>>,
    horizontal: bool,
}

impl EmptyState {
    /// Empty state titled `title`, explained by `body`.
    #[must_use]
    pub fn new(title: impl Into<Cow<'static, str>>, body: impl Into<Cow<'static, str>>) -> Self {
        Self {
            art: None,
            title: title.into(),
            body: body.into(),
            action: None,
            secondary: None,
            note: None,
            horizontal: false,
        }
    }

    /// Icon or element above (or beside) the text.
    #[must_use]
    pub fn art(mut self, art: EmptyArt) -> Self {
        self.art = Some(art);
        self
    }

    /// The action that fills it ("Importar historial").
    #[must_use]
    pub fn action(
        mut self,
        label: impl Into<Cow<'static, str>>,
        icon: Option<IconName>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.action = Some((label.into(), icon, on_press.into()));
        self
    }

    /// A second, quieter action.
    #[must_use]
    pub fn secondary(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.secondary = Some((label.into(), on_press.into()));
        self
    }

    /// Small print under the action ("Garmin, Strava o Salud").
    #[must_use]
    pub fn note(mut self, note: impl Into<Cow<'static, str>>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Art on the left, text on the right (E1's card).
    #[must_use]
    pub const fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }
}

impl Component for EmptyState {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let art = self.art.clone().map(|art| match art {
            EmptyArt::Icon(icon) => rect()
                .width(Size::px(56.))
                .height(Size::px(56.))
                .center()
                .corner_radius(28.)
                .background(palette.surface_raised)
                .child(Icon::new(icon).size(26.).color(palette.ink_muted))
                .into_element(),
            EmptyArt::Element(element) => element,
        });
        let align = if self.horizontal {
            Alignment::Start
        } else {
            Alignment::Center
        };
        let text_align = if self.horizontal {
            TextAlign::Start
        } else {
            TextAlign::Center
        };
        let text = rect()
            .width(if self.horizontal {
                Size::flex(1.)
            } else {
                Size::fill()
            })
            .cross_align(align.clone())
            .spacing(Space::SM)
            .child(
                label()
                    .width(Size::fill())
                    .text(self.title.clone())
                    .text_role(TextRole::CardTitle)
                    .text_align(text_align)
                    .color(palette.ink)
                    .a11y_role(AccessibilityRole::Heading),
            )
            .child(
                label()
                    .width(Size::fill())
                    .text(self.body.clone())
                    .text_role(TextRole::Detail)
                    .line_height(TextRole::Detail.style().line_height)
                    .text_align(text_align)
                    .color(palette.ink_subtle),
            )
            .maybe_child(self.action.clone().map(|(text, icon, on_press)| {
                let button = Button::ghost(text)
                    .size(ButtonSize::Medium)
                    .on_press(on_press);
                let button = match icon {
                    Some(icon) => button.icon(icon),
                    None => button,
                };
                rect()
                    .padding((Space::SM, 0., 0., 0.))
                    .width(Size::fill())
                    .cross_align(align.clone())
                    .child(button)
            }))
            .maybe_child(
                self.secondary
                    .clone()
                    .map(|(text, on_press)| Button::plain(text).small().on_press(on_press)),
            )
            .maybe_child(self.note.clone().map(|note| {
                label()
                    .width(Size::fill())
                    .text(note)
                    .text_role(TextRole::Caption)
                    .text_align(text_align)
                    .color(palette.ink_subtle)
            }));
        let body = if self.horizontal {
            rect()
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(Space::LG)
        } else {
            rect().cross_align(Alignment::Center).spacing(Space::LG)
        };
        body.width(Size::fill())
            .padding(Space::XL)
            .maybe_child(art)
            .child(text)
    }
}

/// Something failed and the user can do something about it: what
/// happened, in their words, and a retry.
#[derive(Clone, PartialEq)]
pub struct ErrorState {
    title: Cow<'static, str>,
    body: Cow<'static, str>,
    retry: Option<(Cow<'static, str>, Action)>,
}

impl ErrorState {
    /// Error titled `title`, explained by `body`.
    #[must_use]
    pub fn new(title: impl Into<Cow<'static, str>>, body: impl Into<Cow<'static, str>>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            retry: None,
        }
    }

    /// The retry button.
    #[must_use]
    pub fn retry(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.retry = Some((label.into(), on_press.into()));
        self
    }
}

impl Component for ErrorState {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        rect()
            .width(Size::fill())
            .padding(Space::XL)
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .a11y_role(AccessibilityRole::Alert)
            .child(
                rect()
                    .width(Size::px(56.))
                    .height(Size::px(56.))
                    .center()
                    .corner_radius(28.)
                    .background(palette.excess_surface)
                    .child(Icon::new(IconName::Alert).size(26.).color(palette.excess)),
            )
            .child(
                label()
                    .width(Size::fill())
                    .text(self.title.clone())
                    .text_role(TextRole::CardTitle)
                    .text_align(TextAlign::Center)
                    .color(palette.ink),
            )
            .child(
                label()
                    .width(Size::fill())
                    .text(self.body.clone())
                    .text_role(TextRole::Detail)
                    .line_height(TextRole::Detail.style().line_height)
                    .text_align(TextAlign::Center)
                    .color(palette.ink_subtle),
            )
            .maybe_child(self.retry.clone().map(|(text, on_press)| {
                Button::secondary(text)
                    .size(ButtonSize::Medium)
                    .icon(IconName::Sync)
                    .on_press(on_press)
            }))
    }
}

/// Shape of a [`Banner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BannerStyle {
    /// Full-width card with an icon, text and optional action (A10's
    /// "Tienes 30 días para arrepentirte").
    #[default]
    Card,
    /// Outlined pill sized to its text (M3's "Sin conexión · se guarda en
    /// el teléfono").
    Pill,
}

/// Inline notice that stays until its cause goes away: offline, a grace
/// period, partial access, an estimate.
#[derive(Clone, PartialEq)]
pub struct Banner {
    signal: Signal,
    icon: IconName,
    message: Cow<'static, str>,
    style: BannerStyle,
    action: Option<(Cow<'static, str>, Action)>,
}

impl Banner {
    /// Banner with `icon` saying `message`.
    #[must_use]
    pub fn new(signal: Signal, icon: IconName, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            signal,
            icon,
            message: message.into(),
            style: BannerStyle::Card,
            action: None,
        }
    }

    /// Shape.
    #[must_use]
    pub const fn style(mut self, style: BannerStyle) -> Self {
        self.style = style;
        self
    }

    /// One action at the end.
    #[must_use]
    pub fn action(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.action = Some((label.into(), on_press.into()));
        self
    }
}

impl Component for Banner {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let icon_color = match self.signal {
            Signal::Neutral => palette.ink_muted,
            Signal::Positive | Signal::Deficit | Signal::Excess => self.signal.ink(palette),
        };
        let pill_height = TextRole::Caption.control_height(28.);
        match self.style {
            BannerStyle::Pill => rect()
                .height(Size::px(pill_height))
                .padding((0., Space::MD, 0., 10.))
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(6.)
                .corner_radius(pill_height / 2.)
                .border(
                    Border::new()
                        .fill(palette.line)
                        .width(Stroke::HAIRLINE)
                        .alignment(BorderAlignment::Inner),
                )
                .a11y_role(AccessibilityRole::Status)
                .child(Icon::new(self.icon).size(16.).color(icon_color))
                .child(
                    label()
                        .text(self.message.clone())
                        .text_role(TextRole::Caption)
                        .font_weight(600)
                        .color(palette.ink_subtle)
                        .max_lines(1),
                ),
            BannerStyle::Card => rect()
                .width(Size::fill())
                .padding((14., Space::LG))
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(Space::MD)
                .corner_radius(Radius::ROW)
                .background(match self.signal {
                    Signal::Neutral => palette.surface,
                    Signal::Positive | Signal::Deficit | Signal::Excess => {
                        self.signal.surface(palette)
                    }
                })
                .a11y_role(AccessibilityRole::Status)
                .child(Icon::new(self.icon).size(22.).color(icon_color))
                .child(
                    label()
                        .width(Size::flex(1.))
                        .text(self.message.clone())
                        .text_role(TextRole::Detail)
                        .font_weight(600)
                        .line_height(TextRole::Detail.style().line_height)
                        .color(palette.ink),
                )
                .maybe_child(
                    self.action
                        .clone()
                        .map(|(text, on_press)| Button::plain(text).small().on_press(on_press)),
                ),
        }
    }
}
