//! The cycle of a female profile that turned tracking on.
//!
//! Today, the month calendar with logged periods, the expected period and
//! the estimated fertile window, the forecast with how far to trust it,
//! the fertile window card (always an estimate, never contraception), the
//! situation behind the forecast, and the periods; the day log, period and
//! situation sheets.
//!
//! Wording stays neutral: nothing here diagnoses, and the words a
//! notification could carry never name the cycle.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::ToSpan;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::wellbeing::CycleView;
use myos_core::cycle::{
    Contraception, CycleContext, CycleDayLog, DayState, FertileOutlook, FertileWindow, Flow,
    Forecast, LifeStage, NoForecast, Outlook, Period, Regularity, Symptom,
};
use myos_core::ranges::Confidence;
use myos_core::wellbeing::Score;
use myos_uikit::{self as ui, CycleDayKind, IconName};

use super::common::{self, failed, nav_bar, page_with};
use crate::context::{use_data, use_nav, use_shell};
use crate::messages::MessageId as _;
use crate::nav::{Section, Sheet};
use crate::platform::Haptic;

/// Days an ongoing period is drawn for when no end was logged (the
/// forecast counts at most ten).
const ONGOING_DAYS: i64 = 10;

/// How each day of the calendar draws: logged periods first, then the
/// estimated ovulation day and fertile window, then the expected period.
#[must_use]
pub fn calendar_days(view: &CycleView, today: Date) -> Vec<(Date, CycleDayKind)> {
    let mut days = Vec::new();
    let span = |from: Date, to: Date, kind: CycleDayKind, days: &mut Vec<(Date, CycleDayKind)>| {
        let mut day = from;
        while day <= to {
            days.push((day, kind));
            let Ok(next) = day.tomorrow() else {
                break;
            };
            day = next;
        }
    };
    for period in &view.periods {
        let last = period.end.unwrap_or_else(|| {
            period
                .start
                .checked_add((ONGOING_DAYS - 1).days())
                .unwrap_or(period.start)
                .min(today)
        });
        span(period.start, last, CycleDayKind::Period, &mut days);
    }
    if let FertileOutlook::Estimate(window) = view.fertile {
        days.push((window.ovulation_day, CycleDayKind::Ovulation));
        span(window.from, window.to, CycleDayKind::Fertile, &mut days);
    }
    if let Outlook::Forecast(forecast) = view.outlook {
        span(
            forecast.next_from,
            forecast.next_to,
            CycleDayKind::PredictedPeriod,
            &mut days,
        );
    }
    days
}

/// Calendar days in the kit's calendar type.
fn calendar_marks(view: &CycleView, today: Date) -> Vec<(istmo_i18n::Date, CycleDayKind)> {
    calendar_days(view, today)
        .into_iter()
        .filter_map(|(day, kind)| crate::format::cldr(day).map(|day| (day, kind)))
        .collect()
}

/// The ongoing period (no end logged) whose days reach `day`.
fn ongoing(periods: &[Period], day: Date) -> Option<&Period> {
    periods.iter().find(|period| {
        period.end.is_none()
            && period.start <= day
            && period
                .start
                .checked_add((ONGOING_DAYS - 1).days())
                .is_ok_and(|last| day <= last)
    })
}

/// The recorded period that holds `day`.
fn period_on(periods: &[Period], day: Date) -> Option<&Period> {
    periods.iter().find(|period| {
        let last = period.end.unwrap_or_else(|| {
            period
                .start
                .checked_add((ONGOING_DAYS - 1).days())
                .unwrap_or(period.start)
        });
        period.start <= day && day <= last
    })
}

/// What a period button does on a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PeriodAction {
    /// No period holds the day: one starts on it.
    Start,
    /// A period started earlier is still going: it ends on the day.
    End(Date),
    /// A period holds the day: its sheet opens.
    Edit(Date),
}

impl PeriodAction {
    fn on(periods: &[Period], day: Date) -> Self {
        match (ongoing(periods, day), period_on(periods, day)) {
            (Some(running), _) if running.start < day => Self::End(running.start),
            (_, Some(period)) => Self::Edit(period.start),
            (_, None) => Self::Start,
        }
    }

    const fn label(self, today: bool) -> &'static str {
        match (self, today) {
            (Self::Start, true) => "cycle-period-started-today",
            (Self::Start, false) => "cycle-period-started-here",
            (Self::End(_), true) => "cycle-period-ended-today",
            (Self::End(_), false) => "cycle-period-ended-here",
            (Self::Edit(_), _) => "cycle-period-edit",
        }
    }

    const fn icon(self) -> IconName {
        match self {
            Self::Start => IconName::Plus,
            Self::End(_) => IconName::Check,
            Self::Edit(_) => IconName::Calendar,
        }
    }
}

/// Start, end or open the period on `day`, as the periods stand when
/// pressed.
fn press_period(shell: &crate::context::Shell, mut nav: State<crate::nav::Nav>, day: Date) {
    let wellbeing = shell.core().wellbeing();
    let periods = wellbeing
        .cycle()
        .data()
        .map(|view| view.periods.clone())
        .unwrap_or_default();
    let result = match PeriodAction::on(&periods, day) {
        PeriodAction::Start => wellbeing.record_period(&Period::starting(day)),
        PeriodAction::End(start) => wellbeing.change_period(
            start,
            &Period {
                end: Some(day),
                ..Period::starting(start)
            },
        ),
        PeriodAction::Edit(start) => {
            nav.write().open(Sheet::Period(Some(start)));
            return;
        }
    };
    match result {
        Ok(()) => shell.haptic(Haptic::Success),
        Err(err) => report(&err),
    }
}

const fn confidence_message(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Low => "cycle-confidence-low",
        Confidence::Moderate => "cycle-confidence-moderate",
        Confidence::High => "cycle-confidence-high",
    }
}

const fn flow_message(flow: Flow) -> &'static str {
    match flow {
        Flow::Dry => "cycle-flow-dry",
        Flow::Spotting => "cycle-flow-spotting",
        Flow::Light => "cycle-flow-light",
        Flow::Medium => "cycle-flow-medium",
        Flow::Heavy => "cycle-flow-heavy",
    }
}

const FLOWS: [Flow; 5] = [
    Flow::Dry,
    Flow::Spotting,
    Flow::Light,
    Flow::Medium,
    Flow::Heavy,
];

const SYMPTOMS: [Symptom; 12] = [
    Symptom::Cramps,
    Symptom::Headache,
    Symptom::Bloating,
    Symptom::BreastTenderness,
    Symptom::Fatigue,
    Symptom::Acne,
    Symptom::BackPain,
    Symptom::Nausea,
    Symptom::MoodChanges,
    Symptom::Cravings,
    Symptom::Insomnia,
    Symptom::Dizziness,
];

const fn symptom_message(symptom: Symptom) -> &'static str {
    match symptom {
        Symptom::Cramps => "cycle-symptom-cramps",
        Symptom::Headache => "cycle-symptom-headache",
        Symptom::Bloating => "cycle-symptom-bloating",
        Symptom::BreastTenderness => "cycle-symptom-breast-tenderness",
        Symptom::Fatigue => "cycle-symptom-fatigue",
        Symptom::Acne => "cycle-symptom-acne",
        Symptom::BackPain => "cycle-symptom-back-pain",
        Symptom::Nausea => "cycle-symptom-nausea",
        Symptom::MoodChanges => "cycle-symptom-mood-changes",
        Symptom::Cravings => "cycle-symptom-cravings",
        Symptom::Insomnia => "cycle-symptom-insomnia",
        Symptom::Dizziness => "cycle-symptom-dizziness",
    }
}

const CONTRACEPTION: [Contraception; 10] = [
    Contraception::NonHormonal,
    Contraception::CopperIud,
    Contraception::CombinedPill,
    Contraception::ProgestinPill,
    Contraception::HormonalIud,
    Contraception::Implant,
    Contraception::Injection,
    Contraception::Ring,
    Contraception::Patch,
    Contraception::Other,
];

const fn contraception_message(method: Contraception) -> &'static str {
    match method {
        Contraception::NonHormonal => "cycle-contraception-non-hormonal",
        Contraception::CombinedPill => "cycle-contraception-combined-pill",
        Contraception::ProgestinPill => "cycle-contraception-progestin-pill",
        Contraception::HormonalIud => "cycle-contraception-hormonal-iud",
        Contraception::CopperIud => "cycle-contraception-copper-iud",
        Contraception::Implant => "cycle-contraception-implant",
        Contraception::Injection => "cycle-contraception-injection",
        Contraception::Ring => "cycle-contraception-ring",
        Contraception::Patch => "cycle-contraception-patch",
        Contraception::Other => "cycle-contraception-other",
    }
}

const REGULARITY: [Regularity; 3] = [
    Regularity::Regular,
    Regularity::Irregular,
    Regularity::Absent,
];

const fn regularity_message(regularity: Regularity) -> &'static str {
    match regularity {
        Regularity::Regular => "cycle-regularity-regular",
        Regularity::Irregular => "cycle-regularity-irregular",
        Regularity::Absent => "cycle-regularity-absent",
    }
}

const LIFE_STAGES: [LifeStage; 6] = [
    LifeStage::Menstruating,
    LifeStage::Pregnant,
    LifeStage::Postpartum,
    LifeStage::Breastfeeding,
    LifeStage::Perimenopause,
    LifeStage::Menopause,
];

const fn life_stage_message(stage: LifeStage) -> &'static str {
    match stage {
        LifeStage::Menstruating => "cycle-stage-menstruating",
        LifeStage::Pregnant => "cycle-stage-pregnant",
        LifeStage::Postpartum => "cycle-stage-postpartum",
        LifeStage::Breastfeeding => "cycle-stage-breastfeeding",
        LifeStage::Perimenopause => "cycle-stage-perimenopause",
        LifeStage::Menopause => "cycle-stage-menopause",
    }
}

/// The situation in one line ("Sin método hormonal · Regulares").
fn context_summary(context: Option<&CycleContext>) -> String {
    let Some(context) = context else {
        return common::t("cycle-context-unset");
    };
    let parts: Vec<String> = [
        context.contraception.map(contraception_message),
        context.regularity.map(regularity_message),
        context.life_stage.map(life_stage_message),
    ]
    .into_iter()
    .flatten()
    .map(common::t)
    .collect();
    if parts.is_empty() {
        common::t("cycle-context-unset")
    } else {
        parts.join(" \u{00b7} ")
    }
}

fn report(error: &myos_app::AppError) {
    log::warn!("cycle write failed: {error}");
    common::toast(crate::messages::error_text(&error.user_error()));
}

/// A small colored dot and its label, for the calendar's legend.
fn legend_item(fill: Color, ring: Option<Color>, text: String) -> Element {
    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::Center)
        .spacing(ui::Space::XS)
        .child(
            rect()
                .width(Size::px(12.))
                .height(Size::px(12.))
                .corner_radius(6.)
                .background(fill)
                .map(ring, |el, ring| {
                    el.border(
                        Border::new()
                            .fill(ring)
                            .width(1.5)
                            .alignment(BorderAlignment::Inner),
                    )
                }),
        )
        .child(
            rect().width(Size::flex(1.)).child(
                ui::Text::new(text)
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Muted),
            ),
        )
        .into_element()
}

/// Today's card: where today falls, and starting or ending the period.
fn today_card(
    view: &CycleView,
    today: Date,
    shell: &crate::context::Shell,
    mut nav: State<crate::nav::Nav>,
) -> Element {
    let state = view.today;
    let title = match (state.state, state.cycle_day) {
        (DayState::Period, Some(day)) => t!("cycle-today-period", day = i64::from(day)),
        (_, Some(day)) => t!("settings-cycle-day", day = i64::from(day)),
        (_, None) => common::t(state.state.message_id()),
    };
    let detail = match (state.state, state.late_days) {
        (_, Some(late)) if late > 0 => Some(t!("cycle-today-late", days = i64::from(late))),
        (DayState::PeriodExpected, _) => Some(common::t("cycle-today-expected")),
        _ => None,
    };
    let action = PeriodAction::on(&view.periods, today);
    let press = shell.clone();
    let main = ui::Button::primary(common::t(action.label(true)))
        .size(ui::ButtonSize::Medium)
        .icon(action.icon())
        .on_press(move || press_period(&press, nav, press.core().today()));
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::Text::new(common::t("cycle-today").to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Muted),
        )
        .child(ui::Text::new(title).role(ui::TextRole::Title2))
        .maybe_child(detail.map(|detail| {
            ui::Text::new(detail)
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted)
        }))
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .child(main)
                .child(
                    ui::Button::secondary(common::t("cycle-log-today"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Edit)
                        .on_press(move || nav.write().open(Sheet::CycleDay(today))),
                ),
        )
        .into_element()
}

/// The next period's window and how far to trust it.
fn forecast_card(forecast: &Forecast) -> Element {
    let basis = if forecast.seeded {
        t!(
            "settings-cycle-forecast-basis-zero",
            days = i64::from(forecast.median_days)
        )
    } else {
        t!(
            "settings-cycle-forecast-basis",
            cycles = i64::from(forecast.cycles),
            days = i64::from(forecast.median_days)
        )
    };
    let low = forecast.confidence == Confidence::Low;
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::Text::new(common::t("settings-cycle-next"))
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Muted),
        )
        .child(
            ui::Text::new(crate::format::day_span(
                forecast.next_from,
                forecast.next_to,
            ))
            .role(ui::TextRole::Title2),
        )
        .child(
            ui::Text::new(basis)
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .child(common::tag(
            common::t(confidence_message(forecast.confidence)),
            if low {
                ui::Signal::Neutral
            } else {
                ui::Signal::Positive
            },
        ))
        .maybe_child(low.then(|| {
            ui::Text::new(common::t(if forecast.seeded {
                "cycle-confidence-low-seeded"
            } else {
                "cycle-confidence-low-detail"
            }))
            .role(ui::TextRole::Caption)
            .tone(ui::Tone::Subtle)
        }))
        .into_element()
}

/// The estimated fertile window: labelled as an estimate, its
/// explanation and the notice that it is not contraception.
fn fertile_card(window: &FertileWindow) -> Element {
    ui::Card::new()
        .outlined()
        .width(Size::fill())
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Text::new(common::t(crate::messages::FERTILE_LABELS[0]).to_uppercase())
                            .role(ui::TextRole::Tag)
                            .tone(ui::Tone::Muted),
                    ),
                )
                .child(common::tag(
                    common::t("cycle-estimate"),
                    ui::Signal::Neutral,
                )),
        )
        .child(
            ui::Text::new(crate::format::day_span(window.from, window.to))
                .role(ui::TextRole::Title2),
        )
        .child(
            ui::Text::new(t!(
                "cycle-ovulation-day",
                label = common::t(crate::messages::FERTILE_LABELS[1]),
                day = crate::format::day_overline(window.ovulation_day)
            ))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted),
        )
        .child(
            ui::Text::new(common::t(window.explanation.message_id()))
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted),
        )
        .child(ui::Banner::new(
            ui::Signal::Neutral,
            IconName::Info,
            common::t("cycle-not-contraception"),
        ))
        .child(
            ui::Text::new(t!(
                "cycle-fertile-confidence",
                confidence = common::t(confidence_message(window.confidence))
            ))
            .role(ui::TextRole::Caption)
            .tone(ui::Tone::Subtle),
        )
        .into_element()
}

/// The periods, newest first: their days and length, each opening its
/// sheet; an earlier one can be added.
fn periods_card(periods: &[Period], today: Date, mut nav: State<crate::nav::Nav>) -> Element {
    let rows = periods.iter().take(12).map(|period| {
        let start = period.start;
        let (span, length) = match period.end {
            Some(end) => (
                crate::format::day_span(start, end),
                t!(
                    "cycle-period-days",
                    count = i64::from(period.days().unwrap_or(1))
                ),
            ),
            None => (
                crate::format::relative_day_title(start, today),
                common::t("cycle-period-ongoing"),
            ),
        };
        ui::ListRow::new(span)
            .value(length)
            .leading(ui::Leading::Tile(IconName::Calendar, ui::Signal::Neutral))
            .trailing(ui::Trailing::Chevron)
            .on_press(move || nav.write().open(Sheet::Period(Some(start))))
            .into_element()
    });
    ui::Card::new()
        .width(Size::fill())
        .child(ui::SectionHeader::new(common::t("cycle-periods")))
        .children(rows)
        .child(
            ui::Button::plain(common::t("cycle-period-add"))
                .size(ui::ButtonSize::Small)
                .icon(IconName::Plus)
                .on_press(move || nav.write().open(Sheet::Period(None))),
        )
        .into_element()
}

/// The cycle screen.
#[derive(Clone, PartialEq)]
pub struct CycleScreen;

impl Component for CycleScreen {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let palette = ui::use_theme().palette;
        let cycle = use_data(|core| core.wellbeing().cycle());
        let class = ui::use_width_class();
        let today = crate::context::today();
        let top = vec![nav_bar(common::t("cycle-title")).into_element()];
        let mut children = Vec::new();
        let view = match &*cycle.read() {
            Read::Ready(view) => view.clone(),
            Read::Empty(_) => {
                children.push(
                    ui::Card::new()
                        .width(Size::fill())
                        .child(
                            ui::EmptyState::new(
                                common::t("settings-cycle-off-title"),
                                common::t("settings-cycle-off-body"),
                            )
                            .art(ui::EmptyArt::Icon(IconName::Calendar))
                            .action(
                                common::t("cycle-settings"),
                                Some(IconName::Settings),
                                move || nav.write().open_settings(Some(Section::Cycle)),
                            ),
                        )
                        .into_element(),
                );
                return page_with(common::PAGE_WIDTH, top, children);
            }
            Read::Failed(error) => {
                children.push(failed(error, None));
                return page_with(common::PAGE_WIDTH, top, children);
            }
        };
        let first_cycle = view.periods.is_empty();
        let logged: Vec<istmo_i18n::Date> = view
            .days
            .iter()
            .filter_map(|log| crate::format::cldr(log.day))
            .collect();
        let marks = calendar_marks(&view, today);
        let legend_row = |items: [Element; 2]| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::MD)
                .children(items.map(|item| rect().width(Size::flex(1.)).child(item).into_element()))
                .into_element()
        };
        let calendar = rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .maybe_child(crate::format::cldr(today).map(|limit| {
                ui::CycleCalendar::new(None, limit)
                    .first_day(crate::format::calendar_first_day())
                    .days(marks)
                    .logged(logged)
                    .max(limit)
                    .on_select(move |day: istmo_i18n::Date| {
                        if let Some(day) = crate::format::civil(day) {
                            nav.write().open(Sheet::CycleDay(day));
                        }
                    })
            }))
            .child(legend_row([
                legend_item(palette.excess, None, common::t("cycle-legend-period")),
                legend_item(
                    palette.surface.with_a(0),
                    Some(palette.excess),
                    common::t("cycle-legend-expected"),
                ),
            ]))
            .child(legend_row([
                legend_item(
                    palette.deficit_surface,
                    None,
                    common::t("cycle-legend-fertile"),
                ),
                legend_item(
                    palette.deficit_surface,
                    Some(palette.deficit),
                    common::t("cycle-legend-ovulation"),
                ),
            ]))
            .into_element();
        let today_element = today_card(&view, today, &shell, nav);
        let forecast = match (view.outlook, first_cycle) {
            (Outlook::Forecast(forecast), _) => forecast_card(&forecast),
            (Outlook::None(NoForecast::NotEnoughData), true) => ui::Card::new()
                .width(Size::fill())
                .child(
                    ui::EmptyState::new(
                        common::t("cycle-first-title"),
                        common::t("cycle-first-body"),
                    )
                    .art(ui::EmptyArt::Icon(IconName::Calendar))
                    .action(
                        common::t("cycle-period-add"),
                        Some(IconName::Plus),
                        move || nav.write().open(Sheet::Period(None)),
                    ),
                )
                .into_element(),
            (Outlook::None(reason), _) => ui::Card::new()
                .width(Size::fill())
                .child(
                    ui::Text::new(common::t("settings-cycle-next"))
                        .role(ui::TextRole::Tag)
                        .tone(ui::Tone::Muted),
                )
                .child(
                    ui::Text::new(common::t(reason.message_id()))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .into_element(),
        };
        let fertile = match view.fertile {
            FertileOutlook::Estimate(window) => fertile_card(&window),
            FertileOutlook::Unavailable(reason) => ui::Card::new()
                .outlined()
                .width(Size::fill())
                .child(
                    ui::Text::new(common::t(crate::messages::FERTILE_LABELS[0]).to_uppercase())
                        .role(ui::TextRole::Tag)
                        .tone(ui::Tone::Muted),
                )
                .child(
                    ui::Text::new(common::t(reason.message_id()))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .child(
                    ui::Text::new(common::t("cycle-not-contraception"))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Subtle),
                )
                .into_element(),
        };
        let context = ui::Card::new()
            .width(Size::fill())
            .child(
                ui::ListRow::new(common::t("cycle-context"))
                    .subtitle(context_summary(view.context.as_ref()))
                    .leading(ui::Leading::Icon(IconName::Info))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || nav.write().open(Sheet::CycleContext)),
            )
            .child(
                ui::ListRow::new(common::t("cycle-settings"))
                    .leading(ui::Leading::Icon(IconName::Settings))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || nav.write().open_settings(Some(Section::Cycle))),
            )
            .into_element();
        let periods = periods_card(&view.periods, today, nav);
        let privacy = ui::Text::new(common::t("cycle-privacy"))
            .role(ui::TextRole::Caption)
            .tone(ui::Tone::Subtle)
            .into_element();
        if class == ui::WidthClass::Compact {
            children.extend([
                today_element,
                calendar,
                forecast,
                fertile,
                periods,
                context,
                privacy,
            ]);
            return page_with(common::PAGE_WIDTH, top, children);
        }
        // Wider windows: the calendar and the periods beside the day and
        // what is estimated.
        children.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::XL)
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(ui::Space::LG)
                        .child(calendar)
                        .child(periods),
                )
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(ui::Space::LG)
                        .child(today_element)
                        .child(forecast)
                        .child(fertile)
                        .child(context),
                )
                .into_element(),
        );
        children.push(privacy);
        page_with(common::GRID_WIDTH, top, children)
    }
}

/// The log of one day: bleeding, pain, symptoms and a note; starting or
/// ending a period on it.
#[derive(Clone, PartialEq)]
pub struct CycleDaySheet(pub Date);

impl Component for CycleDaySheet {
    fn render(&self) -> impl IntoElement {
        let day = self.0;
        let shell = use_shell();
        let mut nav = use_nav();
        let stored = use_data(move |core| {
            core.wellbeing()
                .cycle_day(day)
                .map_err(|err| err.user_error())
        });
        let cycle = use_data(|core| core.wellbeing().cycle());
        let first = stored.read().as_ref().ok().cloned().flatten();
        let mut draft = use_state(move || first.unwrap_or_else(|| CycleDayLog::new(day)));
        let first = stored.read().as_ref().ok().cloned().flatten();
        let note = use_state(move || first.and_then(|log| log.note).unwrap_or_default());
        let mut confirm = use_state(|| false);
        let today = crate::context::today();
        let title = if day == today {
            common::t("cycle-log-today")
        } else {
            t!(
                "cycle-log-day",
                day = crate::format::relative_day(day, today)
            )
        };
        if let Err(error) = &*stored.read() {
            return ui::Sheet::new()
                .title(title)
                .on_dismiss(move || nav.write().close())
                .child(failed(error, None))
                .into_element();
        }
        let periods = cycle
            .read()
            .data()
            .map(|view| view.periods.clone())
            .unwrap_or_default();
        let log = draft.read().clone();
        let note_long = note.read().chars().count() > 500;
        let flows = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(ui::Space::SM))
            .spacing(ui::Space::SM)
            .children(FLOWS.iter().map(|flow| {
                let flow = *flow;
                ui::Chip::new(common::t(flow_message(flow)))
                    .selected(log.flow == Some(flow))
                    .on_press(move || {
                        let mut write = draft.write();
                        write.flow = (write.flow != Some(flow)).then_some(flow);
                    })
                    .into_element()
            }));
        let pain_options = [
            "cycle-pain-1",
            "cycle-pain-2",
            "cycle-pain-3",
            "cycle-pain-4",
            "cycle-pain-5",
        ]
        .iter()
        .map(|id| common::t(id).into())
        .collect();
        let symptoms = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(ui::Space::SM))
            .spacing(ui::Space::SM)
            .children(SYMPTOMS.iter().map(|symptom| {
                let symptom = *symptom;
                ui::Chip::new(common::t(symptom_message(symptom)))
                    .selected(log.symptoms.contains(&symptom))
                    .on_press(move || {
                        let mut write = draft.write();
                        if let Some(at) = write.symptoms.iter().position(|s| *s == symptom) {
                            write.symptoms.remove(at);
                        } else {
                            write.symptoms.push(symptom);
                            write.symptoms.sort_unstable();
                        }
                    })
                    .into_element()
            }));
        // Starting, ending or opening the period on this day.
        let action = PeriodAction::on(&periods, day);
        let press = shell.clone();
        let period_action = (day <= today).then(|| {
            ui::Button::secondary(common::t(action.label(day == today)))
                .size(ui::ButtonSize::Medium)
                .icon(action.icon())
                .expanded()
                .on_press(move || press_period(&press, nav, day))
        });
        let save_shell = shell.clone();
        let save = move || {
            let mut log = draft.read().clone();
            let text = note.read().trim().to_owned();
            log.note = (!text.is_empty()).then_some(text);
            let wellbeing = save_shell.core().wellbeing();
            let empty = log.flow.is_none()
                && log.pain.is_none()
                && log.symptoms.is_empty()
                && log.unknown_symptoms.is_empty()
                && log.note.is_none();
            let saved = stored.read().as_ref().ok().cloned().flatten().is_some();
            let result = match (empty, saved) {
                (true, true) => wellbeing.delete_cycle_day(day),
                (true, false) => Ok(()),
                (false, _) => wellbeing.log_day(&log),
            };
            match result {
                Ok(()) => {
                    save_shell.haptic(Haptic::Success);
                    nav.write().close();
                }
                Err(err) => report(&err),
            }
        };
        let saved = stored.read().as_ref().ok().cloned().flatten().is_some();
        let dialog = confirm().then(|| {
            let clear = shell;
            ui::Dialog::new(
                common::t("cycle-log-clear-title"),
                common::t("cycle-log-clear-body"),
                common::t("cycle-log-clear"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Trash)
            .on_confirm(move || {
                confirm.set(false);
                match clear.core().wellbeing().delete_cycle_day(day) {
                    Ok(()) => {
                        clear.haptic(Haptic::Success);
                        nav.write().close();
                    }
                    Err(err) => report(&err),
                }
            })
            .cancel(common::t("action-cancel"), move || confirm.set(false))
        });
        ui::Sheet::new()
            .title(title)
            .subtitle(common::t("cycle-log-subtitle"))
            .detents(vec![ui::Detent::Expanded], 0)
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .maybe_child(period_action)
                    .child(ui::Text::new(common::t("cycle-flow")).role(ui::TextRole::BodyStrong))
                    .child(flows)
                    .child(ui::Text::new(common::t("cycle-pain")).role(ui::TextRole::BodyStrong))
                    .child(
                        ui::ScaleSelector::new(common::t("cycle-pain"), pain_options)
                            .selected(log.pain.map(|pain| usize::from(pain.get() - 1)))
                            .on_select(move |chosen: usize| {
                                let mut write = draft.write();
                                let pain = u8::try_from(chosen + 1).ok().and_then(Score::new);
                                write.pain = if write.pain == pain { None } else { pain };
                            }),
                    )
                    .child(
                        ui::Text::new(common::t("cycle-symptoms")).role(ui::TextRole::BodyStrong),
                    )
                    .child(symptoms)
                    .child(
                        ui::TextField::new(note)
                            .label(common::t("check-in-note"))
                            .placeholder(common::t("cycle-note-hint"))
                            .error(note_long.then(|| common::t("check-in-note-long"))),
                    )
                    .maybe_child(saved.then(|| {
                        ui::Button::ghost(common::t("cycle-log-clear"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Trash)
                            .expanded()
                            .on_press(move || confirm.set(true))
                    }))
                    .maybe_child(dialog),
            )
            .footer(
                ui::Button::primary(common::t("action-save"))
                    .size(ui::ButtonSize::Large)
                    .enabled(!note_long)
                    .expanded()
                    .on_press(save),
            )
            .into_element()
    }
}

/// Which date of the period the calendar changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    Start,
    End,
}

/// One period: its first and last day (or still going), saved or
/// deleted; a new one when `None`.
#[derive(Clone, PartialEq)]
pub struct PeriodSheet(pub Option<Date>);

impl Component for PeriodSheet {
    fn render(&self) -> impl IntoElement {
        let original = self.0;
        let shell = use_shell();
        let mut nav = use_nav();
        let cycle = use_data(|core| core.wellbeing().cycle());
        let today = crate::context::today();
        let stored = original.and_then(|start| {
            cycle
                .read()
                .data()
                .and_then(|view| view.periods.iter().find(|p| p.start == start).cloned())
        });
        let first = stored.clone();
        let mut draft = use_state(move || first.unwrap_or_else(|| Period::starting(today)));
        let mut editing = use_state(|| Edge::Start);
        let mut confirm = use_state(|| false);
        if original.is_some() && stored.is_none() {
            return ui::Sheet::new()
                .title(common::t("cycle-period-title"))
                .on_dismiss(move || nav.write().close())
                .child(
                    ui::Text::new(common::t("cycle-period-gone"))
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .into_element();
        }
        let period = draft.read().clone();
        let invalid = period.validate().is_err() || period.start > today;
        let edge = editing();
        let selected = match edge {
            Edge::Start => period.start,
            Edge::End => period.end.unwrap_or(today),
        };
        let picker = crate::format::cldr(today).map(|limit| {
            ui::DatePicker::new(crate::format::cldr(selected), limit)
                .first_day(crate::format::calendar_first_day())
                .max(limit)
                .on_select(move |picked: istmo_i18n::Date| {
                    let Some(day) = crate::format::civil(picked) else {
                        return;
                    };
                    let edge = editing();
                    let mut write = draft.write();
                    match edge {
                        Edge::Start => write.start = day,
                        Edge::End => write.end = Some(day),
                    }
                })
        });
        let end_text = period.end.map_or_else(
            || common::t("cycle-period-ongoing"),
            crate::format::day_overline,
        );
        let save_shell = shell.clone();
        let save = move || {
            let period = draft.read().clone();
            let wellbeing = save_shell.core().wellbeing();
            let result = match original {
                Some(start) => wellbeing.change_period(start, &period),
                None => wellbeing.record_period(&period),
            };
            match result {
                Ok(()) => {
                    save_shell.haptic(Haptic::Success);
                    nav.write().close();
                }
                Err(err) => report(&err),
            }
        };
        let dialog = (confirm() && original.is_some()).then(|| {
            let delete = shell;
            ui::Dialog::new(
                common::t("cycle-period-delete-title"),
                common::t("cycle-period-delete-body"),
                common::t("cycle-period-delete"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Trash)
            .on_confirm(move || {
                confirm.set(false);
                let Some(start) = original else {
                    return;
                };
                match delete.core().wellbeing().delete_period(start) {
                    Ok(()) => {
                        delete.haptic(Haptic::Success);
                        nav.write().close();
                    }
                    Err(err) => report(&err),
                }
            })
            .cancel(common::t("action-cancel"), move || confirm.set(false))
        });
        let mut footer = rect().width(Size::fill()).spacing(ui::Space::SM).child(
            ui::Button::primary(common::t("action-save"))
                .size(ui::ButtonSize::Large)
                .enabled(!invalid)
                .expanded()
                .on_press(save),
        );
        if original.is_some() {
            footer = footer.child(
                ui::Button::plain(common::t("cycle-period-delete"))
                    .size(ui::ButtonSize::Small)
                    .on_press(move || confirm.set(true)),
            );
        }
        ui::Sheet::new()
            .title(common::t("cycle-period-title"))
            .detents(vec![ui::Detent::Expanded], 0)
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::MD)
                    .child(
                        ui::PickerField::new(
                            IconName::Calendar,
                            t!(
                                "cycle-period-first-day",
                                day = crate::format::day_overline(period.start)
                            ),
                        )
                        .hint(common::t(if edge == Edge::Start {
                            "cycle-period-editing"
                        } else {
                            "cycle-period-change"
                        }))
                        .on_press(move || editing.set(Edge::Start)),
                    )
                    .child(
                        ui::PickerField::new(
                            IconName::Calendar,
                            t!("cycle-period-last-day", day = end_text),
                        )
                        .hint(common::t(if edge == Edge::End {
                            "cycle-period-editing"
                        } else {
                            "cycle-period-change"
                        }))
                        .on_press(move || editing.set(Edge::End)),
                    )
                    .child(
                        ui::ListRow::new(common::t("cycle-period-still-going"))
                            .trailing(ui::Trailing::Switch(period.end.is_none()))
                            .on_press(move || {
                                let mut write = draft.write();
                                write.end = match write.end {
                                    Some(_) => None,
                                    None => Some(today.max(write.start)),
                                };
                            }),
                    )
                    .maybe_child(picker)
                    .maybe_child(invalid.then(|| {
                        ui::Text::new(common::t("cycle-period-invalid"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Excess)
                    }))
                    .maybe_child(dialog),
            )
            .footer(footer)
            .into_element()
    }
}

/// The situation behind the forecast: contraception, how regular the
/// cycles are, life stage; recorded from today on.
#[derive(Clone, PartialEq)]
pub struct CycleContextSheet;

impl Component for CycleContextSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let cycle = use_data(|core| core.wellbeing().cycle());
        let today = crate::context::today();
        let first = cycle.read().data().and_then(|view| view.context);
        let mut draft = use_state(move || {
            first.unwrap_or(CycleContext {
                from: today,
                contraception: None,
                regularity: None,
                life_stage: None,
            })
        });
        let context = draft();
        let group = |items: Vec<Element>| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(items)
                .into_element()
        };
        let methods = CONTRACEPTION
            .iter()
            .map(|method| {
                let method = *method;
                ui::Chip::new(common::t(contraception_message(method)))
                    .selected(context.contraception == Some(method))
                    .on_press(move || {
                        let mut write = draft.write();
                        write.contraception =
                            (write.contraception != Some(method)).then_some(method);
                    })
                    .into_element()
            })
            .collect();
        let regularity = REGULARITY
            .iter()
            .map(|value| {
                let value = *value;
                ui::Chip::new(common::t(regularity_message(value)))
                    .selected(context.regularity == Some(value))
                    .on_press(move || {
                        let mut write = draft.write();
                        write.regularity = (write.regularity != Some(value)).then_some(value);
                    })
                    .into_element()
            })
            .collect();
        let stages = LIFE_STAGES
            .iter()
            .map(|stage| {
                let stage = *stage;
                ui::Chip::new(common::t(life_stage_message(stage)))
                    .selected(context.life_stage == Some(stage))
                    .on_press(move || {
                        let mut write = draft.write();
                        write.life_stage = (write.life_stage != Some(stage)).then_some(stage);
                    })
                    .into_element()
            })
            .collect();
        let save = move || {
            let mut context = draft();
            context.from = shell.core().today();
            match shell.core().wellbeing().set_cycle_context(&context) {
                Ok(()) => {
                    shell.haptic(Haptic::Success);
                    nav.write().close();
                }
                Err(err) => report(&err),
            }
        };
        ui::Sheet::new()
            .title(common::t("cycle-context"))
            .subtitle(common::t("cycle-context-subtitle"))
            .detents(vec![ui::Detent::Expanded], 0)
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .child(
                        ui::Text::new(common::t("cycle-contraception"))
                            .role(ui::TextRole::BodyStrong),
                    )
                    .child(group(methods))
                    .child(
                        ui::Text::new(common::t("cycle-regularity")).role(ui::TextRole::BodyStrong),
                    )
                    .child(group(regularity))
                    .child(ui::Text::new(common::t("cycle-stage")).role(ui::TextRole::BodyStrong))
                    .child(group(stages))
                    .child(
                        ui::Text::new(common::t("cycle-context-note"))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Subtle),
                    ),
            )
            .footer(
                ui::Button::primary(common::t("action-save"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .on_press(save),
            )
            .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use myos_app::wellbeing::CycleView;
    use myos_core::cycle::{CycleRules, CycleSettings, DayInCycle, NoFertileWindow};

    fn view(periods: Vec<Period>, outlook: Outlook) -> CycleView {
        CycleView {
            settings: CycleSettings::default(),
            today: DayInCycle {
                day: date(2026, 11, 18),
                cycle_start: None,
                cycle_day: None,
                state: DayState::Usual,
                late_days: None,
            },
            fertile: outlook.fertile(),
            outlook,
            periods,
            days: Vec::new(),
            context: None,
        }
    }

    #[test]
    fn an_ongoing_period_draws_up_to_today_and_the_forecast_after_it() {
        let today = date(2026, 11, 18);
        let forecast = Forecast {
            rules: CycleRules::V3,
            cycles: 1,
            median_days: 28,
            spread_days: 4,
            period_days: 5,
            last_start: date(2026, 11, 16),
            next_from: date(2026, 12, 10),
            next_to: date(2026, 12, 18),
            confidence: Confidence::Low,
            seeded: false,
            fertile: FertileOutlook::Unavailable(NoFertileWindow::TooFewCycles),
        };
        let days = calendar_days(
            &view(
                vec![Period::starting(date(2026, 11, 16))],
                Outlook::Forecast(forecast),
            ),
            today,
        );
        let period: Vec<Date> = days
            .iter()
            .filter(|(_, kind)| *kind == CycleDayKind::Period)
            .map(|(day, _)| *day)
            .collect();
        assert_eq!(
            period,
            [date(2026, 11, 16), date(2026, 11, 17), date(2026, 11, 18)]
        );
        assert_eq!(
            days.iter()
                .filter(|(_, kind)| *kind == CycleDayKind::PredictedPeriod)
                .count(),
            9
        );
        assert!(ongoing(&[Period::starting(date(2026, 11, 16))], today).is_some());
        assert!(ongoing(&[Period::starting(date(2026, 10, 1))], today).is_none());
    }

    #[test]
    fn an_unset_situation_reads_as_such() {
        assert_eq!(context_summary(None), common::t("cycle-context-unset"));
    }
}
