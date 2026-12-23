//! The cycle calendar: a month of days marked as a logged period, the
//! window the next period is expected in, and the estimated fertile window
//! and ovulation day, with today outlined and logged days dotted.

use freya::engine::prelude::{Paint, PaintStyle, PathEffect, Rect as SkRect};
use freya::prelude::*;
use istmo_i18n::format::{MonthWidth, WeekdayWidth};
use istmo_i18n::{Date, I18n, Weekday};

use super::Action;
use super::icon_button::{IconButton, IconButtonKind};
use super::pickers::{capitalized, month_grid, shift_month};
use super::press::use_press;
use crate::icon::IconName;
use crate::motion::use_press_fill;
use crate::theme::use_theme;
use crate::tokens::{Palette, Radius, Space, Stroke, TextRole, TextRoleExt};

/// What a day of the cycle calendar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CycleDayKind {
    /// A logged period day: filled.
    Period,
    /// Inside the window the next period is expected in: dashed ring.
    PredictedPeriod,
    /// Inside the estimated fertile window: tinted.
    Fertile,
    /// The estimated ovulation day: tinted with a dashed ring.
    Ovulation,
}

impl CycleDayKind {
    const fn message(self) -> &'static str {
        match self {
            Self::Period => "uikit-cycle-period",
            Self::PredictedPeriod => "uikit-cycle-predicted",
            Self::Fertile => "uikit-cycle-fertile",
            Self::Ovulation => "uikit-cycle-ovulation",
        }
    }
}

/// Month calendar of the cycle. The month shown starts at `selected` (or
/// `today`) and moves with the arrows; days after `max` are shown (the
/// forecast lies ahead) but cannot be pressed.
#[derive(Clone, PartialEq)]
pub struct CycleCalendar {
    today: Date,
    selected: Option<Date>,
    max: Option<Date>,
    days: Vec<(Date, CycleDayKind)>,
    logged: Vec<Date>,
    on_select: Option<EventHandler<Date>>,
    /// The column the weeks start in; `None`: the formats' first day.
    first_day: Option<istmo_i18n::Weekday>,
}

impl CycleCalendar {
    /// Start the weeks on `day` (the user's choice over the region's).
    #[must_use]
    pub const fn first_day(mut self, day: istmo_i18n::Weekday) -> Self {
        self.first_day = Some(day);
        self
    }

    /// The month of `selected` (or `today`).
    #[must_use]
    pub const fn new(selected: Option<Date>, today: Date) -> Self {
        Self {
            today,
            selected,
            max: None,
            days: Vec::new(),
            logged: Vec::new(),
            on_select: None,
            first_day: None,
        }
    }

    /// How each marked day draws (a day listed twice takes the first).
    #[must_use]
    pub fn days(mut self, days: Vec<(Date, CycleDayKind)>) -> Self {
        self.days = days;
        self
    }

    /// Days with something logged (flow, pain, symptoms, a note): a dot.
    #[must_use]
    pub fn logged(mut self, logged: Vec<Date>) -> Self {
        self.logged = logged;
        self
    }

    /// Latest pressable day.
    #[must_use]
    pub const fn max(mut self, max: Date) -> Self {
        self.max = Some(max);
        self
    }

    /// Called with the day pressed.
    #[must_use]
    pub fn on_select(mut self, on_select: impl Into<EventHandler<Date>>) -> Self {
        self.on_select = Some(on_select.into());
        self
    }

    fn kind(&self, date: Date) -> Option<CycleDayKind> {
        self.days
            .iter()
            .find(|(day, _)| *day == date)
            .map(|(_, kind)| *kind)
    }
}

impl Component for CycleCalendar {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let anchor = self.selected.unwrap_or(self.today);
        let mut shown = use_state(|| (anchor.year(), anchor.month()));
        let (year, month) = *shown.read();
        let formatter = I18n::global().formatter();
        let first = self
            .first_day
            .unwrap_or_else(|| formatter.first_day_of_week());
        let title = format!(
            "{} {year}",
            formatter
                .month_name(month, MonthWidth::Wide)
                .unwrap_or_default()
        );
        let header = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .child(
                label()
                    .width(Size::flex(1.))
                    .text(capitalized(&title))
                    .text_role(TextRole::CardTitle)
                    .color(palette.ink)
                    .a11y_role(AccessibilityRole::Heading),
            )
            .child(
                IconButton::new(
                    IconName::ChevronLeft,
                    istmo_i18n::t!("uikit-previous-month"),
                )
                .kind(IconButtonKind::Plain)
                .size(36.)
                .on_press(move || shown.set(shift_month(year, month, -1))),
            )
            .child(
                IconButton::new(IconName::ChevronRight, istmo_i18n::t!("uikit-next-month"))
                    .kind(IconButtonKind::Plain)
                    .size(36.)
                    .on_press(move || shown.set(shift_month(year, month, 1))),
            );
        let weekdays = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .children(Weekday::week_from(first).into_iter().map(|day| {
                label()
                    .width(Size::flex(1.))
                    .text(
                        formatter
                            .weekday_name(day, WeekdayWidth::Narrow)
                            .to_uppercase(),
                    )
                    .text_role(TextRole::Label)
                    .text_align(TextAlign::Center)
                    .color(palette.ink_subtle)
                    .into_element()
            }));
        let weeks = month_grid(year, month, first).into_iter().map(|week| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .children(week.into_iter().map(|day| {
                    let Some(date) = day.and_then(|day| Date::new(year, month, day).ok()) else {
                        return rect()
                            .width(Size::flex(1.))
                            .height(Size::px(CELL))
                            .into_element();
                    };
                    CycleCell {
                        date,
                        kind: self.kind(date),
                        today: self.today == date,
                        selected: self.selected == Some(date),
                        logged: self.logged.contains(&date),
                        on_select: self
                            .on_select
                            .clone()
                            .filter(|_| self.max.is_none_or(|max| date <= max)),
                    }
                    .into_element()
                }))
                .into_element()
        });
        rect()
            .width(Size::fill())
            .padding(Space::LG)
            .spacing(Space::SM)
            .corner_radius(Radius::CONTROL)
            .background(palette.surface)
            .child(header)
            .child(weekdays)
            .children(weeks)
    }
}

/// Height of a day row.
const CELL: f32 = 46.;
/// Diameter of a day's circle.
const DOT: f32 = 40.;

#[derive(Clone, PartialEq)]
struct CycleCell {
    date: Date,
    kind: Option<CycleDayKind>,
    today: bool,
    selected: bool,
    logged: bool,
    /// `None` for days that cannot be pressed (after the limit).
    on_select: Option<EventHandler<Date>>,
}

/// Fill and number color of a day.
fn colors(kind: Option<CycleDayKind>, palette: &Palette) -> (Color, Color) {
    match kind {
        Some(CycleDayKind::Period) => (palette.excess, palette.ground),
        Some(CycleDayKind::Fertile | CycleDayKind::Ovulation) => {
            (palette.deficit_surface, palette.ink)
        }
        Some(CycleDayKind::PredictedPeriod) | None => (palette.surface.with_a(0), palette.ink),
    }
}

/// The dashed ring of an expected period or an estimated ovulation day,
/// over the day's fill.
fn dashed_ring(color: Color, fill: Color) -> RenderCallback {
    RenderCallback::new(move |ctx: &mut FillRenderContext| {
        if let RenderTarget::Background { canvas, .. } = &ctx.target {
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            paint.set_style(PaintStyle::Fill);
            paint.set_color(fill);
            canvas.draw_oval(SkRect::new(0., 0., DOT, DOT), &paint);
            paint.set_style(PaintStyle::Stroke);
            paint.set_stroke_width(Stroke::REGULAR * 1.5);
            paint.set_color(color);
            paint.set_path_effect(PathEffect::dash(&[3.5, 3.], 0.));
            let inset = Stroke::REGULAR;
            canvas.draw_oval(SkRect::new(inset, inset, DOT - inset, DOT - inset), &paint);
        }
    })
}

impl CycleCell {
    /// Accessible name: the day and what it is.
    fn name(&self) -> String {
        let mut name = self.date.day().to_string();
        if self.today {
            name.push_str(", ");
            name.push_str(&istmo_i18n::t!("uikit-today"));
        }
        if let Some(kind) = self.kind {
            name.push_str(", ");
            name.push_str(&crate::CATALOG.text(kind.message()));
        }
        if self.logged {
            name.push_str(", ");
            name.push_str(&istmo_i18n::t!("uikit-cycle-logged"));
        }
        name
    }
}

impl Component for CycleCell {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let (fill, ink) = colors(self.kind, palette);
        let fill = if self.on_select.is_some() && press.active() && self.kind.is_none() {
            palette.surface_raised
        } else {
            fill
        };
        let ring = if self.selected {
            Some(
                Border::new()
                    .fill(palette.accent)
                    .width(Stroke::REGULAR * 2.)
                    .alignment(BorderAlignment::Outer),
            )
        } else if self.today {
            Some(
                Border::new()
                    .fill(palette.ink)
                    .width(Stroke::REGULAR)
                    .alignment(BorderAlignment::Inner),
            )
        } else {
            None
        };
        let dashed = match self.kind {
            Some(CycleDayKind::PredictedPeriod) if !self.today => {
                Some(dashed_ring(palette.excess, fill))
            }
            Some(CycleDayKind::Ovulation) if !self.today => {
                Some(dashed_ring(palette.deficit, fill))
            }
            _ => None,
        };
        let pressed_fill = use_press_fill(fill);
        // A dashed day paints its fill under the ring itself.
        let circle_fill = if dashed.is_some() {
            fill.with_a(0)
        } else {
            pressed_fill
        };
        let date = self.date;
        let on_press = self
            .on_select
            .clone()
            .map(|handler| Action::new(move || handler.call(date)));
        let name = self.name();
        let circle = rect()
            .width(Size::px(DOT))
            .height(Size::px(DOT))
            .center()
            .corner_radius(DOT / 2.)
            .background(circle_fill)
            .border(press.focus_border(palette.accent, true).or(ring))
            .child(
                label()
                    .text(self.date.day().to_string())
                    .text_role(TextRole::Detail)
                    .font_weight(if self.today || self.selected {
                        800
                    } else {
                        600
                    })
                    .font_tabular()
                    .color(ink),
            )
            .maybe_child(self.logged.then(|| {
                rect()
                    .width(Size::px(4.))
                    .height(Size::px(4.))
                    .corner_radius(2.)
                    .background(if self.kind == Some(CycleDayKind::Period) {
                        palette.ground
                    } else {
                        palette.ink_subtle
                    })
            }));
        let circle = match dashed {
            Some(painter) => rect()
                .width(Size::px(DOT))
                .height(Size::px(DOT))
                .background(painter)
                .child(circle)
                .into_element(),
            None => circle.into_element(),
        };
        let body = rect()
            .width(Size::flex(1.))
            .height(Size::px(CELL))
            .center()
            .child(circle)
            .a11y_alt(name)
            .a11y_builder({
                let selected = self.selected;
                move |node| node.set_selected(selected)
            });
        // Days ahead show the forecast at full strength, only not pressable.
        if on_press.is_some() {
            press.wire(body, AccessibilityRole::Button, true, on_press.as_ref())
        } else {
            press.wire(body, AccessibilityRole::Cell, true, None)
        }
    }
}
