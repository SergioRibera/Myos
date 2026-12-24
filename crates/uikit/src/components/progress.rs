//! Progress toward a target: rings (weekly volume, calories, rest timer),
//! bars (macros), step progress (exercises of a session, onboarding) and
//! the week strip of the home screen.

use std::borrow::Cow;

use freya::engine::prelude::{Paint, PaintCap, PaintStyle, PathEffect, Rect as SkRect};
use freya::prelude::*;

use super::Action;
use super::fit;
use super::press::use_press;
use crate::environment::use_environment;
use crate::motion::{use_number_transition, use_press_fill};
use crate::responsive::{WidthClass, use_width_class};
use crate::theme::use_theme;
use crate::tokens::{Motion, Palette, Space, Stroke, TextRole, TextRoleExt};

/// Fill color of a ring or bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Meter {
    /// Brand accent: the main target (volume, protein, calories).
    #[default]
    Accent,
    /// Primary ink: a secondary series (carbs).
    Ink,
    /// Muted ink: a third series (fat).
    Muted,
    /// Below target.
    Deficit,
    /// Above target.
    Excess,
}

impl Meter {
    /// Fill color in `palette`.
    #[must_use]
    pub const fn color(self, palette: &Palette) -> Color {
        match self {
            Self::Accent => palette.accent,
            Self::Ink => palette.ink,
            Self::Muted => palette.ink_muted,
            Self::Deficit => palette.deficit,
            Self::Excess => palette.excess,
        }
    }
}

/// `value` clamped to `0.0..=1.0`; non-finite reads as 0.
const fn fraction(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0., 1.)
    } else {
        0.
    }
}

/// Circular progress with an optional value and caption in the middle
/// ("62%", "1.490 de 2.400 kcal", "1:24 descanso").
#[derive(Clone, PartialEq)]
pub struct ProgressRing {
    value: f32,
    size: f32,
    meter: Meter,
    center: Option<Cow<'static, str>>,
    caption: Option<Cow<'static, str>>,
    name: Cow<'static, str>,
}

impl ProgressRing {
    /// Ring `value` full (`0.0..=1.0`), announced as `name`.
    #[must_use]
    pub fn new(value: f32, name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            value: fraction(value),
            size: 64.,
            meter: Meter::Accent,
            center: None,
            caption: None,
            name: name.into(),
        }
    }

    /// Diameter (64 on the home card, 120 for calories, 40 inline).
    #[must_use]
    pub const fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Fill color.
    #[must_use]
    pub const fn meter(mut self, meter: Meter) -> Self {
        self.meter = meter;
        self
    }

    /// Big text in the middle.
    #[must_use]
    pub fn center(mut self, center: impl Into<Cow<'static, str>>) -> Self {
        self.center = Some(center.into());
        self
    }

    /// Small text under the center text.
    #[must_use]
    pub fn caption(mut self, caption: impl Into<Cow<'static, str>>) -> Self {
        self.caption = Some(caption.into());
        self
    }
}

impl Component for ProgressRing {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let value = use_number_transition(self.value, Motion::SLOW);
        let size = self.size;
        let stroke = (size * 0.11).max(3.);
        let track = palette.surface_sunken;
        let fill = self.meter.color(palette);
        let painter = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            if let RenderTarget::Background { canvas, .. } = &ctx.target {
                let mut paint = Paint::default();
                paint.set_anti_alias(true);
                paint.set_style(PaintStyle::Stroke);
                paint.set_stroke_width(stroke);
                let inset = stroke / 2.;
                let bounds = SkRect::new(inset, inset, size - inset, size - inset);
                paint.set_color(track);
                canvas.draw_arc(bounds, 0., 360., false, &paint);
                if value > 0. {
                    paint.set_color(fill);
                    paint.set_stroke_cap(PaintCap::Round);
                    canvas.draw_arc(bounds, -90., 360. * value, false, &paint);
                }
            }
        });
        let large = size >= 96.;
        let scale = use_environment().clamped_text_scale();
        // The text sits inside the hole of the ring; the caption, off its
        // middle, has less room.
        let hole = 2f32.mul_add(-stroke, size);
        let figure = self.center.as_deref().map(|text| {
            let role = if large {
                TextRole::Headline
            } else {
                TextRole::BodyStrong
            };
            fit::font_size(text, role.style().size * scale, hole * 0.88).min(hole * 0.42)
        });
        let small = self.caption.as_deref().map(|text| {
            let size = TextRole::Label.style().size * scale;
            fit::font_size(text, size, hole * 0.78).min(hole * 0.24)
        });
        rect()
            .width(Size::px(size))
            .height(Size::px(size))
            .center()
            .background(painter)
            .a11y_role(AccessibilityRole::ProgressIndicator)
            .a11y_alt(format!(
                "{} {}",
                self.name,
                self.center.as_deref().unwrap_or_default()
            ))
            .maybe_child(self.center.clone().map(|center| {
                label()
                    .text(center)
                    .text_role(if large {
                        TextRole::Headline
                    } else {
                        TextRole::BodyStrong
                    })
                    .maybe(figure.is_some(), |el| {
                        el.font_size(figure.unwrap_or_default())
                    })
                    .font_weight(800)
                    .font_tabular()
                    .color(palette.ink)
                    .max_lines(1)
            }))
            .maybe_child(self.caption.clone().map(|caption| {
                label()
                    .text(caption)
                    .text_role(TextRole::Label)
                    .maybe(small.is_some(), |el| {
                        el.font_size(small.unwrap_or_default())
                    })
                    .letter_spacing(0.)
                    .font_weight(600)
                    .color(palette.ink_subtle)
                    .max_lines(1)
            }))
    }
}

/// Horizontal progress (6 px), with an optional label row above:
/// "Proteína · 112 / 160 g".
#[derive(Clone, PartialEq)]
pub struct ProgressBar {
    value: f32,
    meter: Meter,
    label: Option<Cow<'static, str>>,
    value_text: Option<Cow<'static, str>>,
    height: f32,
}

impl ProgressBar {
    /// Bar `value` full (`0.0..=1.0`).
    #[must_use]
    pub const fn new(value: f32) -> Self {
        Self {
            value: fraction(value),
            meter: Meter::Accent,
            label: None,
            value_text: None,
            height: 6.,
        }
    }

    /// Fill color.
    #[must_use]
    pub const fn meter(mut self, meter: Meter) -> Self {
        self.meter = meter;
        self
    }

    /// Name and value text above the bar.
    #[must_use]
    pub fn labels(
        mut self,
        label: impl Into<Cow<'static, str>>,
        value: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.label = Some(label.into());
        self.value_text = Some(value.into());
        self
    }

    /// Track height (default 6; 8 for the plan's current phase).
    #[must_use]
    pub const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

impl Component for ProgressBar {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let value = use_number_transition(self.value, Motion::SLOW);
        // Large text: the value goes under its label.
        let stack = use_environment().clamped_text_scale() > 1.3;
        let header = self.label.clone().map(|text| {
            rect()
                .width(Size::fill())
                .maybe(!stack, |row| row.horizontal().content(Content::flex()))
                .child(
                    label()
                        .width(if stack { Size::fill() } else { Size::flex(1.) })
                        .text(text)
                        .text_role(TextRole::Detail)
                        .font_weight(700)
                        .color(palette.ink_muted)
                        .max_lines(if stack { 3 } else { 1 }),
                )
                .maybe_child(self.value_text.clone().map(|value| {
                    label()
                        .text(value)
                        .text_role(TextRole::Detail)
                        .font_weight(700)
                        .font_tabular()
                        .color(palette.ink)
                }))
        });
        rect()
            .width(Size::fill())
            .spacing(Space::SM)
            .a11y_role(AccessibilityRole::ProgressIndicator)
            .maybe_child(header)
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(self.height))
                    .corner_radius(self.height / 2.)
                    .background(palette.surface_sunken)
                    .child(
                        rect()
                            .width(Size::percent(value * 100.))
                            .height(Size::fill())
                            .corner_radius(self.height / 2.)
                            .background(self.meter.color(palette)),
                    ),
            )
    }
}

/// Segments for steps of a sequence: done ones in the accent, the current
/// one in ink, the rest on the track (exercise 2 of 5, onboarding step 1
/// of 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepProgress {
    total: usize,
    current: usize,
    name: Cow<'static, str>,
}

impl StepProgress {
    /// `total` steps with `current` (0-based) in progress, announced as
    /// `name` ("Ejercicio 2 de 5").
    #[must_use]
    pub fn new(total: usize, current: usize, name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            total,
            current,
            name: name.into(),
        }
    }
}

impl Component for StepProgress {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let current = self.current;
        rect()
            .width(Size::fill())
            .height(Size::px(4.))
            .horizontal()
            .content(Content::flex())
            .spacing(6.)
            .a11y_role(AccessibilityRole::ProgressIndicator)
            .a11y_alt(self.name.to_string())
            .children((0..self.total).map(|index| {
                let color = match index.cmp(&current) {
                    std::cmp::Ordering::Less => palette.accent,
                    std::cmp::Ordering::Equal => palette.ink,
                    std::cmp::Ordering::Greater => palette.surface_sunken,
                };
                rect()
                    .width(Size::flex(1.))
                    .height(Size::fill())
                    .corner_radius(2.)
                    .background(color)
                    .into_element()
            }))
    }
}

/// What a day of the [`WeekStrip`] holds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum DayState {
    /// Nothing planned or logged: a small dot.
    #[default]
    Empty,
    /// A session is planned: dashed circle.
    Planned,
    /// Part of the day's target done: partial ring (`0.0..=1.0`).
    Partial(f32),
    /// Target met: full ring.
    Done,
    /// Rest day: nothing drawn.
    Rest,
}

/// One day of a [`WeekStrip`].
#[derive(Debug, Clone, PartialEq)]
pub struct WeekDay {
    /// Narrow weekday name ("L", "M"), from the formatter.
    pub label: Cow<'static, str>,
    /// What the day holds.
    pub state: DayState,
    /// Accessible description ("Martes 18, 1 de 3 series").
    pub description: Cow<'static, str>,
}

/// The seven days of the week with how each went (home and desktop "Tu
/// semana"). Today is outlined; pressing a day selects it.
#[derive(Clone, PartialEq)]
pub struct WeekStrip {
    days: Vec<WeekDay>,
    today: Option<usize>,
    selected: Option<usize>,
    on_select: Option<EventHandler<usize>>,
}

impl WeekStrip {
    /// Strip of `days` (seven, starting on the locale's first weekday).
    #[must_use]
    pub const fn new(days: Vec<WeekDay>) -> Self {
        Self {
            days,
            today: None,
            selected: None,
            on_select: None,
        }
    }

    /// Index of today.
    #[must_use]
    pub const fn today(mut self, today: usize) -> Self {
        self.today = Some(today);
        self
    }

    /// Index of the day shown below the strip, when not today.
    #[must_use]
    pub const fn selected(mut self, selected: usize) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Called with the index pressed.
    #[must_use]
    pub fn on_select(mut self, on_select: impl Into<EventHandler<usize>>) -> Self {
        self.on_select = Some(on_select.into());
        self
    }
}

impl Component for WeekStrip {
    fn render(&self) -> impl IntoElement {
        let large = use_width_class() != WidthClass::Compact;
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .spacing(if large { 10. } else { 7. })
            .a11y_role(AccessibilityRole::RadioGroup)
            .children(self.days.iter().enumerate().map(|(index, day)| {
                DayPill {
                    day: day.clone(),
                    today: self.today == Some(index),
                    selected: self.selected == Some(index),
                    large,
                    on_press: self
                        .on_select
                        .clone()
                        .map(|handler| Action::new(move || handler.call(index))),
                }
                .into_element()
            }))
    }
}

#[derive(Clone, PartialEq)]
struct DayPill {
    day: WeekDay,
    today: bool,
    selected: bool,
    large: bool,
    on_press: Option<Action>,
}

impl Component for DayPill {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let (height, radius) = if self.large { (76., 18.) } else { (64., 22.) };
        // Taller by what its letter grows.
        let grown = (use_environment().clamped_text_scale() - 1.).max(0.);
        let height = grown.mul_add(20., height);
        let rest = if self.large {
            palette.ground
        } else {
            palette.surface
        };
        let fill = if self.today || self.selected || press.active() {
            palette.surface_raised
        } else {
            rest
        };
        let outline = (self.today || self.selected).then(|| {
            Border::new()
                .fill(if self.today {
                    palette.ink
                } else {
                    palette.line
                })
                .width(Stroke::REGULAR)
                .alignment(BorderAlignment::Inner)
        });
        let ink = if self.today {
            palette.ink
        } else {
            palette.ink_subtle
        };
        let body = rect()
            .width(Size::flex(1.))
            .height(Size::px(height))
            .padding((Space::MD, 0., 0., 0.))
            .cross_align(Alignment::Center)
            .spacing(if self.large { 12. } else { 10. })
            .corner_radius(radius)
            .background(use_press_fill(fill))
            .border(press.focus_border(palette.accent, true).or(outline))
            .child(
                label()
                    .text(self.day.label.clone())
                    .text_role(TextRole::Detail)
                    .font_weight(700)
                    .color(ink),
            )
            .child(day_mark(self.day.state, palette))
            .a11y_alt(self.day.description.to_string())
            .a11y_builder({
                let selected = self.today || self.selected;
                move |node| node.set_selected(selected)
            });
        press.wire(
            body,
            AccessibilityRole::RadioButton,
            true,
            self.on_press.as_ref(),
        )
    }
}

/// The ring, dashed circle or dot under a day's letter.
fn day_mark(state: DayState, palette: &Palette) -> Element {
    const SIZE: f32 = 22.;
    let accent = palette.accent;
    let track = palette.surface_sunken;
    let subtle = palette.ink_subtle;
    match state {
        DayState::Rest => rect().height(Size::px(SIZE)).into_element(),
        DayState::Empty => rect()
            .height(Size::px(SIZE))
            .center()
            .child(
                rect()
                    .width(Size::px(4.))
                    .height(Size::px(4.))
                    .corner_radius(2.)
                    .background(subtle),
            )
            .into_element(),
        DayState::Planned | DayState::Partial(_) | DayState::Done => {
            let painter = RenderCallback::new(move |ctx: &mut FillRenderContext| {
                if let RenderTarget::Background { canvas, .. } = &ctx.target {
                    let mut paint = Paint::default();
                    paint.set_anti_alias(true);
                    paint.set_style(PaintStyle::Stroke);
                    match state {
                        DayState::Planned => {
                            paint.set_stroke_width(Stroke::REGULAR);
                            paint.set_color(subtle);
                            paint.set_path_effect(PathEffect::dash(&[2.5, 2.5], 0.));
                            let bounds = SkRect::new(3., 3., SIZE - 3., SIZE - 3.);
                            canvas.draw_oval(bounds, &paint);
                        }
                        DayState::Partial(value) => {
                            paint.set_stroke_width(3.);
                            let bounds = SkRect::new(1.5, 1.5, SIZE - 1.5, SIZE - 1.5);
                            paint.set_color(track);
                            canvas.draw_oval(bounds, &paint);
                            paint.set_color(accent);
                            paint.set_stroke_cap(PaintCap::Round);
                            canvas.draw_arc(bounds, -90., 360. * fraction(value), false, &paint);
                        }
                        DayState::Done => {
                            paint.set_stroke_width(3.);
                            paint.set_color(accent);
                            let bounds = SkRect::new(1.5, 1.5, SIZE - 1.5, SIZE - 1.5);
                            canvas.draw_oval(bounds, &paint);
                        }
                        DayState::Empty | DayState::Rest => {}
                    }
                }
            });
            rect()
                .width(Size::px(SIZE))
                .height(Size::px(SIZE))
                .background(painter)
                .into_element()
        }
    }
}
