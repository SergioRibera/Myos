//! Date and time choice: a pressable date row ("Martes 20 de enero · en 9
//! semanas"), the month calendar, and the time picker. Names of months
//! and weekdays, the first day of the week and the 12 / 24 h clock come
//! from istmo-i18n's CLDR data for the interface language.

use std::borrow::Cow;

use freya::prelude::*;
use istmo_i18n::format::{MonthWidth, WeekdayWidth};
use istmo_i18n::{Date, I18n, Time, Weekday};

use super::Action;
use super::badge::Signal;
use super::fit;
use super::icon_button::{IconButton, IconButtonKind};
use super::inputs::SegmentedControl;
use super::press::use_press;
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::motion::use_press_fill;
use crate::theme::use_theme;
use crate::tokens::{DISABLED_OPACITY, Dimen, Radius, Space, Stroke, TextRole, TextRoleExt};

/// A field-like row that shows a chosen value and opens its picker:
/// leading icon, value, trailing hint, chevron.
#[derive(Clone, PartialEq)]
pub struct PickerField {
    icon: IconName,
    value: Cow<'static, str>,
    hint: Option<Cow<'static, str>>,
    placeholder: bool,
    enabled: bool,
    on_press: Option<Action>,
}

impl PickerField {
    /// Row showing `value` after `icon` (calendar for dates, clock for
    /// times).
    #[must_use]
    pub fn new(icon: IconName, value: impl Into<Cow<'static, str>>) -> Self {
        Self {
            icon,
            value: value.into(),
            hint: None,
            placeholder: false,
            enabled: true,
            on_press: None,
        }
    }

    /// Text at the end ("en 9 semanas").
    #[must_use]
    pub fn hint(mut self, hint: impl Into<Cow<'static, str>>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Nothing chosen yet: `value` is a prompt, shown dimmer.
    #[must_use]
    pub const fn placeholder(mut self, placeholder: bool) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// Disabled rows are dimmed and ignore input.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Open the picker.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

impl Component for PickerField {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let rest = super::layout::use_fill();
        let fill = if self.enabled && press.active() {
            palette.surface_raised
        } else {
            rest
        };
        // Large text: the hint goes under the value.
        let stack = use_environment().clamped_text_scale() >= fit::STACKED_FROM;
        let hint = self.hint.clone().map(|hint| {
            label()
                .text(hint)
                .text_role(TextRole::Detail)
                .font_weight(600)
                .color(palette.ink_subtle)
                .max_lines(1)
        });
        let (under, beside) = if stack { (hint, None) } else { (None, hint) };
        let content = rect()
            .width(Size::flex(1.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .child(Icon::new(self.icon).size(22.).color(palette.ink_muted))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .child(
                        label()
                            .text(self.value.clone())
                            .text_role(TextRole::BodyStrong)
                            .color(if self.placeholder {
                                palette.ink_subtle
                            } else {
                                palette.ink
                            })
                            .max_lines(fit::use_lines(2))
                            .text_overflow(TextOverflow::Ellipsis),
                    )
                    .maybe_child(under),
            )
            .maybe_child(beside);
        let body = rect()
            .width(Size::fill())
            .padding((Space::XS, Space::LG))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .corner_radius(Radius::FIELD)
            .background(use_press_fill(fill))
            .border(press.focus_border(palette.accent, true))
            .child(super::layout::strut(2f32.mul_add(
                -Space::XS,
                TextRole::BodyStrong.control_height(Dimen::FIELD),
            )))
            .child(content);
        press.wire(
            body,
            AccessibilityRole::Button,
            self.enabled,
            self.on_press.as_ref(),
        )
    }
}

/// Days in `month` of `year`.
pub(super) fn days_in_month(year: i32, month: u8) -> u8 {
    (28..=31)
        .rev()
        .find(|day| Date::new(year, month, *day).is_ok())
        .unwrap_or(28)
}

/// The month before (`delta` −1) or after (+1) `year`-`month`.
pub(super) fn shift_month(year: i32, month: u8, delta: i8) -> (i32, u8) {
    let index = year * 12 + i32::from(month) - 1 + i32::from(delta);
    let month = u8::try_from(index.rem_euclid(12) + 1).unwrap_or(1);
    (index.div_euclid(12), month)
}

/// Days of a month laid out in weeks starting on `first`: `None` pads
/// the days before the 1st and after the last day.
pub(super) fn month_grid(year: i32, month: u8, first: Weekday) -> Vec<[Option<u8>; 7]> {
    let week = Weekday::week_from(first);
    let lead = Date::new(year, month, 1).map_or(0, |date| {
        week.iter()
            .position(|day| *day == date.weekday())
            .unwrap_or(0)
    });
    let total = usize::from(days_in_month(year, month));
    let cells = (lead + total).div_ceil(7) * 7;
    (0..cells)
        .map(|index| {
            index
                .checked_sub(lead)
                .filter(|day| *day < total)
                .and_then(|day| u8::try_from(day + 1).ok())
        })
        .collect::<Vec<_>>()
        .chunks(7)
        .map(|chunk| std::array::from_fn(|i| chunk.get(i).copied().flatten()))
        .collect()
}

/// Month calendar (event date, history, plan phases): weekday header, day
/// cells with today outlined, the choice filled, days out of range dimmed
/// and optional marks under days with something on them.
#[derive(Clone, PartialEq)]
pub struct DatePicker {
    selected: Option<Date>,
    today: Date,
    min: Option<Date>,
    max: Option<Date>,
    marks: Vec<(Date, Signal)>,
    on_select: Option<EventHandler<Date>>,
    /// The column the weeks start in; `None`: the formats' first day.
    first_day: Option<istmo_i18n::Weekday>,
}

impl DatePicker {
    /// Start the weeks on `day` (the user's choice over the region's).
    #[must_use]
    pub const fn first_day(mut self, day: istmo_i18n::Weekday) -> Self {
        self.first_day = Some(day);
        self
    }

    /// Calendar opened on the month of `selected` (or `today`).
    #[must_use]
    pub const fn new(selected: Option<Date>, today: Date) -> Self {
        Self {
            selected,
            today,
            min: None,
            max: None,
            marks: Vec::new(),
            on_select: None,
            first_day: None,
        }
    }

    /// Earliest choosable day.
    #[must_use]
    pub const fn min(mut self, min: Date) -> Self {
        self.min = Some(min);
        self
    }

    /// Latest choosable day.
    #[must_use]
    pub const fn max(mut self, max: Date) -> Self {
        self.max = Some(max);
        self
    }

    /// Dots under days (sessions logged, events, phase changes).
    #[must_use]
    pub fn marks(mut self, marks: Vec<(Date, Signal)>) -> Self {
        self.marks = marks;
        self
    }

    /// Called with the day pressed.
    #[must_use]
    pub fn on_select(mut self, on_select: impl Into<EventHandler<Date>>) -> Self {
        self.on_select = Some(on_select.into());
        self
    }

    fn choosable(&self, date: Date) -> bool {
        self.min.is_none_or(|min| date >= min) && self.max.is_none_or(|max| date <= max)
    }
}

impl Component for DatePicker {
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
        let previous = istmo_i18n::t!("uikit-previous-month");
        let next = istmo_i18n::t!("uikit-next-month");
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
                IconButton::new(IconName::ChevronLeft, previous)
                    .kind(IconButtonKind::Plain)
                    .size(36.)
                    .on_press(move || shown.set(shift_month(year, month, -1))),
            )
            .child(
                IconButton::new(IconName::ChevronRight, next)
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
                            .height(Size::px(44.))
                            .into_element();
                    };
                    DayCell {
                        date,
                        selected: self.selected == Some(date),
                        today: self.today == date,
                        enabled: self.choosable(date),
                        mark: self
                            .marks
                            .iter()
                            .find(|(marked, _)| *marked == date)
                            .map(|(_, signal)| *signal),
                        on_select: self.on_select.clone(),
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

/// First letter in upper case: CLDR standalone month names are lower case
/// in Spanish ("enero").
pub(super) fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[derive(Clone, PartialEq)]
struct DayCell {
    date: Date,
    selected: bool,
    today: bool,
    enabled: bool,
    mark: Option<Signal>,
    on_select: Option<EventHandler<Date>>,
}

impl Component for DayCell {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let (fill, ink) = if self.selected {
            (palette.cta, palette.on_cta)
        } else if self.enabled && press.active() {
            (palette.surface_raised, palette.ink)
        } else {
            (palette.surface_raised.with_a(0), palette.ink)
        };
        let ring = (self.today && !self.selected).then(|| {
            Border::new()
                .fill(palette.ink)
                .width(Stroke::REGULAR)
                .alignment(BorderAlignment::Inner)
        });
        let date = self.date;
        let on_press = self
            .on_select
            .clone()
            .map(|handler| Action::new(move || handler.call(date)));
        let body = rect()
            .width(Size::flex(1.))
            .height(Size::px(44.))
            .center()
            .child(
                rect()
                    .width(Size::px(40.))
                    .height(Size::px(40.))
                    .center()
                    .corner_radius(20.)
                    .background(use_press_fill(fill))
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
                    .maybe_child(self.mark.map(|signal| {
                        rect()
                            .width(Size::px(4.))
                            .height(Size::px(4.))
                            .corner_radius(2.)
                            .background(if self.selected {
                                palette.on_cta
                            } else {
                                signal.ink(palette)
                            })
                    })),
            )
            .maybe(!self.enabled, |el| el.opacity(DISABLED_OPACITY))
            .a11y_builder({
                let selected = self.selected;
                move |node| node.set_selected(selected)
            });
        press.wire(
            body,
            AccessibilityRole::Button,
            self.enabled,
            on_press.as_ref(),
        )
    }
}

/// Hours and minutes with steps (meal times, reminder times). Shows a
/// 12-hour clock with AM / PM where the language uses one.
#[derive(Clone, PartialEq)]
pub struct TimePicker {
    time: Time,
    minute_step: u8,
    on_change: Option<EventHandler<Time>>,
}

impl TimePicker {
    /// Picker showing `time`.
    #[must_use]
    pub const fn new(time: Time) -> Self {
        Self {
            time,
            minute_step: 5,
            on_change: None,
        }
    }

    /// Minutes per step (default 5).
    #[must_use]
    pub const fn minute_step(mut self, step: u8) -> Self {
        self.minute_step = if step == 0 { 1 } else { step };
        self
    }

    /// Called with the new time.
    #[must_use]
    pub fn on_change(mut self, on_change: impl Into<EventHandler<Time>>) -> Self {
        self.on_change = Some(on_change.into());
        self
    }
}

impl TimePicker {
    /// AM / PM switch of the 12-hour clock.
    fn meridiem(&self) -> SegmentedControl {
        let time = self.time;
        let afternoon = time.hour() >= 12;
        let on_select = self.on_change.clone().map(|handler| {
            EventHandler::new(move |index: usize| {
                let wants_afternoon = index == 1;
                if wants_afternoon != afternoon {
                    handler.call(add_minutes(time, if afternoon { -720 } else { 720 }));
                }
            })
        });
        let control = SegmentedControl::new(
            vec![
                Cow::Owned(istmo_i18n::t!("uikit-am")),
                Cow::Owned(istmo_i18n::t!("uikit-pm")),
            ],
            usize::from(afternoon),
        )
        .width(Size::px(160.));
        match on_select {
            Some(on_select) => control.on_select(on_select),
            None => control,
        }
    }
}

/// `time` moved by `minutes` (negative goes back), wrapping around
/// midnight.
fn add_minutes(time: Time, minutes: i32) -> Time {
    let total = (i32::from(time.hour()) * 60 + i32::from(time.minute()) + minutes).rem_euclid(1440);
    let hour = u8::try_from(total / 60).unwrap_or(0);
    let minute = u8::try_from(total % 60).unwrap_or(0);
    Time::new(hour, minute, 0).unwrap_or(time)
}

impl Component for TimePicker {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let uses_24h = I18n::global().formatter().uses_24h();
        let time = self.time;
        let step = i32::from(self.minute_step);
        let change = |minutes: i32| {
            self.on_change
                .clone()
                .map(|handler| Action::new(move || handler.call(add_minutes(time, minutes))))
        };
        let hour = if uses_24h {
            time.hour()
        } else {
            match time.hour() % 12 {
                0 => 12,
                hour => hour,
            }
        };
        let column = |value: String, name: String, minus: Option<Action>, plus: Option<Action>| {
            rect()
                .cross_align(Alignment::Center)
                .spacing(Space::XS)
                .child(TimeStep {
                    icon: IconName::ChevronUp,
                    name: format!("{name} +"),
                    on_press: plus,
                })
                .child(
                    rect()
                        .width(Size::px(72.))
                        .height(Size::px(56.))
                        .center()
                        .corner_radius(Radius::TILE)
                        .background(palette.surface_raised)
                        .child(
                            label()
                                .text(value)
                                .text_role(TextRole::BigNumber)
                                .font_size(34.)
                                .letter_spacing(-1.)
                                .color(palette.ink),
                        )
                        .a11y_role(AccessibilityRole::SpinButton),
                )
                .child(TimeStep {
                    icon: IconName::ChevronDown,
                    name: format!("{name} −"),
                    on_press: minus,
                })
        };
        let row = rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .child(column(
                format!("{hour:02}"),
                istmo_i18n::t!("uikit-hours"),
                change(-60),
                change(60),
            ))
            .child(
                label()
                    .text(":")
                    .text_role(TextRole::BigNumber)
                    .font_size(34.)
                    .color(palette.ink_subtle),
            )
            .child(column(
                format!("{:02}", time.minute()),
                istmo_i18n::t!("uikit-minutes"),
                change(-step),
                change(step),
            ));
        let meridiem = (!uses_24h).then(|| self.meridiem());
        rect()
            .width(Size::fill())
            .padding(Space::LG)
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .corner_radius(Radius::CONTROL)
            .background(palette.surface)
            .child(row)
            .maybe_child(meridiem)
    }
}

#[derive(Clone, PartialEq)]
struct TimeStep {
    icon: IconName,
    name: String,
    on_press: Option<Action>,
}

impl Component for TimeStep {
    fn render(&self) -> impl IntoElement {
        let mut button = IconButton::new(self.icon, self.name.clone())
            .kind(IconButtonKind::Plain)
            .size(36.);
        if let Some(on_press) = self.on_press.clone() {
            button = button.on_press(on_press);
        }
        button
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_wrap_across_years() {
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2026, 6, 1), (2026, 7));
    }

    #[test]
    fn grid_starts_on_the_first_weekday() {
        // 1 Jan 2026 is a Thursday.
        let grid = month_grid(2026, 1, Weekday::Monday);
        assert_eq!(
            grid[0],
            [None, None, None, Some(1), Some(2), Some(3), Some(4)]
        );
        let sunday = month_grid(2026, 1, Weekday::Sunday);
        assert_eq!(sunday[0][4], Some(1));
        assert_eq!(grid.iter().flatten().flatten().count(), 31);
    }

    #[test]
    fn february_knows_leap_years() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
    }

    #[test]
    fn minutes_wrap_around_midnight() {
        let late = Time::new(23, 55, 0).expect("valid time");
        let early = add_minutes(late, 10);
        assert_eq!((early.hour(), early.minute()), (0, 5));
        let back = add_minutes(early, -10);
        assert_eq!((back.hour(), back.minute()), (23, 55));
    }
}
