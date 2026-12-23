//! Fields, controls and pickers.

#![allow(
    clippy::too_many_lines,
    reason = "each section lists its samples flat, in reading order"
)]
#![expect(
    unreachable_pub,
    reason = "gallery modules are shared by the example and the render test through #[path]"
)]

use freya::prelude::*;
use istmo_i18n::{Date, Time};
use myos_uikit::{self as ui, IconName, ThemeMode};

use crate::view::{caption, column, row, t};

/// Text and search fields in every state.
pub fn fields() -> Element {
    let empty = use_state(String::new);
    let typed = use_state(|| t("gallery-confirm-word").into_owned());
    let wrong = use_state(|| t("gallery-confirm-typo").into_owned());
    let secret = use_state(|| "correct horse".to_owned());
    let query = use_state(String::new);
    let filled = use_state(|| "remo".to_owned());
    let title = use_state(|| t("gallery-title-field").into_owned());
    let untitled = use_state(String::new);
    column()
        .child(caption("TextField · label · placeholder · helper"))
        .child(
            ui::TextField::new(empty)
                .label(t("gallery-field-name"))
                .placeholder(t("gallery-field-name-hint"))
                .helper(t("gallery-field-name-helper")),
        )
        .child(caption("TextField · filled"))
        .child(ui::TextField::new(typed).label(t("gallery-field-confirm")))
        .child(caption("TextField · error"))
        .child(
            ui::TextField::new(wrong)
                .label(t("gallery-field-confirm"))
                .error(Some(t("gallery-field-confirm-error"))),
        )
        .child(caption("TextField · secret · leading icon"))
        .child(
            ui::TextField::new(secret)
                .leading(IconName::Lock)
                .secret(t("gallery-show"), t("gallery-hide")),
        )
        .child(caption("TextField · disabled"))
        .child(
            ui::TextField::new(typed)
                .label(t("gallery-field-confirm"))
                .enabled(false),
        )
        .child(caption("TitleField · named"))
        .child(ui::TitleField::new(title).placeholder(t("gallery-title-field-hint")))
        .child(caption("TitleField · empty · error"))
        .child(
            ui::TitleField::new(untitled)
                .placeholder(t("gallery-title-field-hint"))
                .error(Some(t("gallery-title-field-error"))),
        )
        .child(caption("SearchField · empty · shortcut"))
        .child(ui::SearchField::new(query, t("gallery-search-exercises")).shortcut("Ctrl K"))
        .child(caption("KeyCap"))
        .child(
            row()
                .child(ui::KeyCap::new("\u{2318}K"))
                .child(ui::KeyCap::new("Ctrl+K"))
                .child(ui::KeyCap::new("Esc"))
                .child(ui::KeyCap::new("1 \u{2013} 9")),
        )
        .child(caption("SearchField · typed"))
        .child(ui::SearchField::new(filled, t("gallery-search-exercises")))
        .child(caption("SearchField · outlined"))
        .child(ui::SearchField::new(query, t("gallery-search-clients")).outlined())
        .into_element()
}

/// Segmented controls, scales, slider, steppers, switches, options and
/// theme cards.
pub fn controls() -> Element {
    let mut period = use_state(|| 0usize);
    let mut feeling = use_state(|| Some(2usize));
    let mut rir = use_state(|| None::<usize>);
    let mut portion = use_state(|| 0.5_f32);
    let mut weight = use_state(|| 24_u32);
    let periods = vec![
        t("gallery-week"),
        t("gallery-month"),
        t("gallery-three-months"),
    ];
    let feelings = vec![
        t("gallery-feel-light"),
        t("gallery-feel-good"),
        t("gallery-feel-hard"),
        t("gallery-feel-max"),
    ];
    let rirs = ["0", "1", "2", "3", "4+"]
        .into_iter()
        .map(Into::into)
        .collect();
    column()
        .child(caption("SegmentedControl · soft · strong"))
        .child(
            ui::SegmentedControl::new(periods.clone(), period())
                .on_select(move |index| period.set(index)),
        )
        .child(
            ui::SegmentedControl::new(periods, 0)
                .style(ui::SegmentedStyle::Strong)
                .on_select(|_| {}),
        )
        .child(caption("SegmentedControl · an option not offered yet"))
        .child(
            ui::SegmentedControl::new(
                vec![
                    t("gallery-mode-quick"),
                    t("gallery-mode-detailed"),
                    t("gallery-mode-photo"),
                ],
                1,
            )
            .disabled(2)
            .on_select(|_| {}),
        )
        .child(caption("NumberPicker · days a week"))
        .child(ui::NumberPicker::new(1..=7, Some(4), t("gallery-days")).on_select(|_| {}))
        .child(caption("ScaleSelector · how it felt · RIR"))
        .child(
            ui::ScaleSelector::new(t("gallery-how-felt"), feelings)
                .selected(feeling())
                .on_select(move |index| feeling.set(Some(index))),
        )
        .child(
            ui::ScaleSelector::new(t("gallery-rir"), rirs)
                .selected(rir())
                .on_select(move |index| rir.set(Some(index))),
        )
        .child(caption("Slider · stepped · disabled"))
        .child(
            ui::Slider::new(portion(), t("gallery-portion"))
                .steps(4)
                .value_text("150 g")
                .on_change(move |value| portion.set(value)),
        )
        .child(ui::Slider::new(0.3, t("gallery-portion")).enabled(false))
        .child(caption("NumberStepper · normal · at minimum"))
        .child(
            rect()
                .width(Size::fill())
                .padding(ui::Space::LG)
                .corner_radius(24.)
                .background(ui::use_theme().palette.surface)
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::LG)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::NumberStepper::new(t("gallery-weight"), weight().to_string(), "kg")
                            .on_decrement(move || weight.set(weight().saturating_sub(1)))
                            .on_increment(move || weight.set(weight() + 1)),
                    ),
                )
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::NumberStepper::new(t("gallery-reps"), "1", t("gallery-reps-unit"))
                            .at_min(true)
                            .on_increment(|| {}),
                    ),
                ),
        )
        .child(caption("Stepper · normal · at minimum"))
        .child(
            ui::Stepper::new("24 kg")
                .on_decrement(|| {})
                .on_increment(|| {}),
        )
        .child(ui::Stepper::new("0").at_min(true).on_increment(|| {}))
        .child(caption("Switch · on · off · disabled"))
        .child(
            row()
                .child(ui::Switch::new(true).on_toggle(|| {}))
                .child(ui::Switch::new(false).on_toggle(|| {}))
                .child(ui::Switch::new(true).enabled(false)),
        )
        .child(caption("SelectOption · selected · not · disabled"))
        .child(
            ui::SelectOption::new(IconName::Dumbbell, t("gallery-goal-muscle"))
                .description(t("gallery-goal-muscle-detail"))
                .selected(true)
                .on_press(|| {}),
        )
        .child(
            ui::SelectOption::new(IconName::Flame, t("gallery-goal-fat"))
                .description(t("gallery-goal-fat-detail"))
                .on_press(|| {}),
        )
        .child(
            ui::SelectOption::new(IconName::Run, t("gallery-goal-performance"))
                .description(t("gallery-goal-performance-detail"))
                .enabled(false),
        )
        .child(caption("ThemeCard"))
        .child(
            row()
                .child(
                    ui::ThemeCard::new(ThemeMode::System)
                        .selected(true)
                        .on_press(|| {}),
                )
                .child(ui::ThemeCard::new(ThemeMode::Light).on_press(|| {}))
                .child(ui::ThemeCard::new(ThemeMode::Dark).on_press(|| {})),
        )
        .into_element()
}

/// Picker rows, the month calendar and the time picker.
pub fn pickers() -> Element {
    let today = Date::new(2026, 11, 18).expect("valid date");
    let mut chosen = use_state(|| Some(Date::new(2026, 11, 24).expect("valid date")));
    let mut time = use_state(|| Time::new(8, 10, 0).expect("valid time"));
    let marks = vec![
        (
            Date::new(2026, 11, 3).expect("valid date"),
            ui::Signal::Positive,
        ),
        (
            Date::new(2026, 11, 5).expect("valid date"),
            ui::Signal::Positive,
        ),
        (
            Date::new(2026, 11, 10).expect("valid date"),
            ui::Signal::Deficit,
        ),
        (
            Date::new(2026, 11, 17).expect("valid date"),
            ui::Signal::Positive,
        ),
    ];
    column()
        .child(caption("PickerField · value · placeholder · disabled"))
        .child(
            ui::PickerField::new(IconName::Calendar, t("gallery-event-date"))
                .hint(t("gallery-in-nine-weeks"))
                .on_press(|| {}),
        )
        .child(
            ui::PickerField::new(IconName::Clock, t("gallery-pick-time"))
                .placeholder(true)
                .on_press(|| {}),
        )
        .child(ui::PickerField::new(IconName::Calendar, t("gallery-event-date")).enabled(false))
        .child(caption("DatePicker · today · selected · marks · min"))
        .child(
            ui::DatePicker::new(chosen(), today)
                .min(today)
                .marks(marks)
                .on_select(move |date| chosen.set(Some(date))),
        )
        .child(caption(
            "CycleCalendar · period · expected · fertile estimate · logged",
        ))
        .child(
            ui::CycleCalendar::new(None, today)
                .days(cycle_days())
                .logged(vec![today])
                .max(today)
                .on_select(|_| {}),
        )
        .child(caption("TimePicker"))
        .child(ui::TimePicker::new(time()).on_change(move |value| time.set(value)))
        .into_element()
}

/// A cycle in November 2026: a period, the fertile window and ovulation,
/// the next period expected at the end of the month.
fn cycle_days() -> Vec<(Date, ui::CycleDayKind)> {
    [
        (4..=8, ui::CycleDayKind::Period),
        (14..=18, ui::CycleDayKind::Fertile),
        (19..=19, ui::CycleDayKind::Ovulation),
        (29..=30, ui::CycleDayKind::PredictedPeriod),
    ]
    .into_iter()
    .flat_map(|(days, kind)| {
        days.filter_map(move |day| Date::new(2026, 11, day).ok().map(|date| (date, kind)))
    })
    .collect()
}
