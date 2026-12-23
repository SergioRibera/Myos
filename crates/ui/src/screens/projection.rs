//! Proyección (N5): where body weight is heading with its band, the goal
//! weight and when it would be reached, what the data shows, the states
//! without enough weigh-ins; and the weight goal sheet.

use std::borrow::Cow;

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::body::WeightView;
use myos_app::quantity::Units;
use myos_core::body::{BodyGoal, MeasurementKind};
use myos_core::profile::{Goal, MassUnit};
use myos_core::projection::{GoalOutlook, Projection, WeightOutlook};
use myos_core::ranges::Confidence;
use myos_core::units::Mass;
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar, page_with};
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::Sheet;
use crate::platform::Haptic;

/// N5.
#[derive(Clone, PartialEq)]
pub struct ProjectionScreen;

/// Weeks ahead the chart and the headline look.
const AHEAD_WEEKS: i64 = 8;
/// Weeks of history the chart shows.
const BACK_WEEKS: i64 = 12;

/// `kg` in the user's unit, number only.
fn weight_number(units: Units, kg: f64) -> String {
    Mass::from_kg(kg).map_or_else(String::new, |mass| crate::format::load_number(units, mass))
}

/// `kg` in the user's unit, as drawn.
#[expect(clippy::cast_possible_truncation, reason = "body weights fit f32")]
fn in_unit(units: Units, kg: f64) -> f32 {
    match units.mass {
        MassUnit::Kilogram => kg as f32,
        MassUnit::Pound => (kg / 0.453_592_37) as f32,
    }
}

fn add_weeks(day: Date, weeks: i64) -> Option<Date> {
    day.checked_add(jiff::Span::new().weeks(weeks)).ok()
}

/// The projected band `weeks` ahead, between the horizon points (week 0
/// is today's fitted level).
fn band_at(projection: &Projection, weeks: i64) -> Option<(f64, f64, f64)> {
    let mut points: Vec<(i64, f64, f64, f64)> = vec![(
        0,
        projection.level_kg.low,
        projection.level_kg.mid,
        projection.level_kg.high,
    )];
    for point in &projection.horizon {
        let days = projection
            .as_of
            .until(point.day)
            .map_or(0, |span| i64::from(span.get_days()));
        points.push((days / 7, point.kg.low, point.kg.mid, point.kg.high));
    }
    let after = points.iter().position(|(week, ..)| *week >= weeks)?;
    let (week_b, low_b, mid_b, high_b) = *points.get(after)?;
    if after == 0 || week_b == weeks {
        return Some((low_b, mid_b, high_b));
    }
    let (week_a, low_a, mid_a, high_a) = *points.get(after - 1)?;
    #[expect(clippy::cast_precision_loss, reason = "weeks are small")]
    let share = (weeks - week_a) as f64 / (week_b - week_a).max(1) as f64;
    let mix = |a: f64, b: f64| (b - a).mul_add(share, a);
    Some((mix(low_a, low_b), mix(mid_a, mid_b), mix(high_a, high_b)))
}

/// "76,5 – 77,5 kg" and "hacia el 15 de enero" of a projection, for N5 and
/// DB4.
#[must_use]
pub fn headline(view: &WeightView, units: Units) -> Option<(String, String)> {
    let WeightOutlook::Projected(projection) = &view.outlook else {
        return None;
    };
    let (low, _, high) = band_at(projection, AHEAD_WEEKS)?;
    let day = add_weeks(projection.as_of, AHEAD_WEEKS)?;
    Some((
        t!(
            "projection-band",
            low = weight_number(units, low),
            high = weight_number(units, high),
            unit = crate::format::mass_label(units)
        ),
        t!("projection-by", day = crate::format::day_month(day)),
    ))
}

/// History by week (the last trend point of each) and the band ahead.
fn chart(view: &WeightView, projection: &Projection, units: Units) -> Element {
    let as_of = projection.as_of;
    let mut weeks: Vec<Option<f64>> = vec![None; usize::try_from(BACK_WEEKS + 1).unwrap_or(13)];
    for point in &view.trend {
        let days = point
            .day
            .until(as_of)
            .map_or(0, |span| i64::from(span.get_days()));
        let back = days / 7;
        if (0..=BACK_WEEKS).contains(&back)
            && let Some(slot) = usize::try_from(BACK_WEEKS - back)
                .ok()
                .and_then(|at| weeks.get_mut(at))
        {
            // Points come oldest first: the last one of a week wins.
            *slot = Some(point.trend_kg);
        }
    }
    let first = weeks.iter().position(Option::is_some).unwrap_or(0);
    let mut values: Vec<f32> = Vec::new();
    let mut last = None;
    for week in weeks.iter().skip(first) {
        let value = week.or(last);
        last = value;
        if let Some(value) = value {
            values.push(in_unit(units, value));
        }
    }
    let projected: Vec<ui::Projected> = (1..=AHEAD_WEEKS)
        .filter_map(|week| band_at(projection, week))
        .map(|(low, mid, high)| ui::Projected {
            low: in_unit(units, low),
            mid: in_unit(units, mid),
            high: in_unit(units, high),
        })
        .collect();
    let back = i64::try_from(values.len().saturating_sub(1)).unwrap_or(0);
    let start = as_of
        .checked_sub(jiff::Span::new().weeks(back))
        .unwrap_or(as_of);
    let end = add_weeks(as_of, AHEAD_WEEKS).unwrap_or(as_of);
    let today_at = values.len().saturating_sub(1);
    let labels: Vec<(usize, Cow<'static, str>)> = vec![
        (0, crate::format::month_short(start).into()),
        (today_at, common::t("projection-today").into()),
        (
            today_at + projected.len(),
            crate::format::month_short(end).into(),
        ),
    ];
    let summary = headline(view, units)
        .map(|(band, by)| format!("{band} {by}"))
        .unwrap_or_default();
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::LineChart::new(values, summary)
                .projection(projected)
                .x_labels(labels)
                .height(180.),
        )
        .into_element()
}

fn goal_outlook_text(outlook: GoalOutlook) -> Option<String> {
    Some(match outlook {
        GoalOutlook::NoGoal => return None,
        GoalOutlook::Reached => common::t("projection-goal-reached"),
        GoalOutlook::Stalled => common::t("projection-goal-stalled"),
        GoalOutlook::WrongDirection => common::t("projection-goal-wrong-direction"),
        GoalOutlook::OutOfReach => common::t("projection-goal-out-of-reach"),
        GoalOutlook::Eta {
            day,
            earliest,
            latest,
            on_time,
        } => {
            let when = match latest {
                Some(latest) => t!(
                    "projection-goal-eta",
                    day = crate::format::day_month(day),
                    earliest = crate::format::day_month(earliest),
                    latest = crate::format::day_month(latest)
                ),
                None => t!(
                    "projection-goal-eta-open",
                    day = crate::format::day_month(day),
                    earliest = crate::format::day_month(earliest)
                ),
            };
            if on_time == Some(false) {
                t!("projection-goal-late", when = when)
            } else {
                when
            }
        }
    })
}

fn goal_card(view: &WeightView, units: Units, outlook: Option<GoalOutlook>) -> Element {
    let mut nav = use_nav();
    let goal = view.goal.map(|goal| {
        let weight = weight_number(
            units,
            f64::from(u32::try_from(goal.target).unwrap_or(0)) / 1_000.0,
        );
        let target = t!(
            "projection-goal-target",
            weight = weight,
            unit = crate::format::mass_label(units)
        );
        goal.by.map_or_else(
            || target.clone(),
            |by| {
                t!(
                    "projection-goal-by",
                    target = target,
                    day = crate::format::day_month(by)
                )
            },
        )
    });
    let text = outlook.and_then(goal_outlook_text);
    let has_goal = goal.is_some();
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::Text::new(common::t("projection-goal"))
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Subtle),
        )
        .child(
            ui::Text::new(goal.unwrap_or_else(|| common::t("projection-goal-none")))
                .role(ui::TextRole::CardTitle),
        )
        .maybe_child(text.map(|text| {
            ui::Text::new(text)
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
        }))
        .child(
            ui::Button::secondary(common::t(if has_goal {
                "projection-goal-change"
            } else {
                "projection-goal-set"
            }))
            .size(ui::ButtonSize::Medium)
            .on_press(move || nav.write().open(Sheet::WeightGoal)),
        )
        .into_element()
}

fn confidence_name(confidence: Confidence) -> String {
    common::t(match confidence {
        Confidence::Low => "projection-confidence-low",
        Confidence::Moderate => "projection-confidence-moderate",
        Confidence::High => "projection-confidence-high",
    })
}

/// "Lo que vemos en tus datos": intake and expenditure, the goal's pace
/// guidance, how far to trust it.
fn observations(projection: &Projection, units: Units, goal: Option<Goal>) -> Vec<Element> {
    let card = |icon: IconName, title: String, body: String| {
        ui::Card::new()
            .width(Size::fill())
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::MD)
                    .child(
                        ui::Icon::new(icon)
                            .size(22.)
                            .color(ui::use_theme().palette.accent),
                    )
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .spacing(ui::Space::XS)
                            .child(ui::Text::new(title).role(ui::TextRole::CardTitle))
                            .child(
                                ui::Text::new(body)
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Muted),
                            ),
                    ),
            )
            .into_element()
    };
    let mut out = vec![ui::SectionHeader::new(common::t("projection-seen")).into_element()];
    let energy = |kcal: f64| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "kcal per day"
        )]
        let kcal = kcal.abs().round().min(f64::from(u32::MAX)) as u32;
        crate::format::energy(units, kcal)
    };
    if let (Some(intake), Some(expenditure)) = (
        projection.energy.intake,
        projection.energy.expenditure_kcal_per_day,
    ) {
        out.push(card(
            IconName::Flame,
            t!(
                "projection-intake",
                intake = energy(intake.kcal_per_day),
                days = i64::from(intake.days)
            ),
            t!(
                "projection-expenditure",
                expenditure = energy(expenditure.mid)
            ),
        ));
    } else {
        out.push(card(
            IconName::Apple,
            common::t("projection-intake-none"),
            common::t("projection-intake-none-body"),
        ));
    }
    if let Some(goal) = goal
        && let Some(guidance) = myos_core::guidance::GuidanceModel::default().nutrition(goal)
        && let Some(weight) = Mass::from_kg(projection.level_kg.mid)
    {
        let limit = guidance.max_weekly_loss(weight);
        let loss_kg = -projection.rate_kg_per_week.mid;
        let limit_kg = f64::from(limit.grams()) / 1_000.0;
        let pace = t!(
            "projection-pace",
            rate = weight_number(units, loss_kg.abs()),
            unit = crate::format::mass_label(units)
        );
        let body = if loss_kg > limit_kg {
            t!(
                "projection-pace-fast",
                goal = super::suggestion::goal_name(goal),
                limit = weight_number(units, limit_kg),
                unit = crate::format::mass_label(units)
            )
        } else {
            t!(
                "projection-pace-ok",
                goal = super::suggestion::goal_name(goal)
            )
        };
        out.push(card(IconName::Bolt, pace, body));
    }
    out.push(card(
        IconName::Info,
        t!(
            "projection-confidence",
            level = confidence_name(projection.confidence)
        ),
        t!(
            "projection-confidence-body",
            points = i64::from(projection.points),
            days = i64::from(projection.span_days)
        ),
    ));
    out
}

impl Component for ProjectionScreen {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let weight = use_data(|core| core.body().weight());
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let goal = use_data(|core| {
            core.settings()
                .view()
                .data()
                .and_then(|view| view.goal.map(|period| period.goal))
        })();
        let bar = nav_bar(common::t("projection-title"))
            .trailing(
                ui::IconButton::new(IconName::Scale, common::t("me-weigh"))
                    .on_press(move || nav.write().open(Sheet::WeighIn)),
            )
            .into_element();
        let mut children = Vec::new();
        let weigh = |id: &str| {
            ui::Button::primary(common::t(id))
                .icon(IconName::Scale)
                .expanded()
                .on_press(move || nav.write().open(Sheet::WeighIn))
                .into_element()
        };
        match &*weight.read() {
            Read::Ready(view) => match &view.outlook {
                WeightOutlook::Projected(projection) => {
                    if let Some((band, by)) = headline(view, units) {
                        children.push(
                            rect()
                                .width(Size::fill())
                                .spacing(ui::Space::XS)
                                .child(
                                    ui::Text::new(common::t("projection-if").to_uppercase())
                                        .role(ui::TextRole::Tag)
                                        .tone(ui::Tone::Accent),
                                )
                                .child(ui::Text::new(band).role(ui::TextRole::Title1))
                                .child(
                                    ui::Text::new(by)
                                        .role(ui::TextRole::BodyStrong)
                                        .tone(ui::Tone::Muted),
                                )
                                .into_element(),
                        );
                    }
                    children.push(chart(view, projection, units));
                    let balance = projection.energy.imbalance_kcal_per_day.mid;
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "kcal per day"
                    )]
                    let magnitude = balance.abs().round().min(f64::from(u32::MAX)) as u32;
                    let sign = if balance < 0.0 { "\u{2212}" } else { "+" };
                    children.push(
                        ui::Text::new(t!(
                            "projection-basis",
                            balance = format!("{sign}{}", crate::format::energy(units, magnitude))
                        ))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Subtle)
                        .into_element(),
                    );
                    children.push(goal_card(view, units, Some(projection.goal)));
                    children.extend(observations(projection, units, goal));
                }
                WeightOutlook::TooFewPoints {
                    have,
                    need,
                    span_days,
                    need_span,
                } => {
                    let missing = need.saturating_sub(*have);
                    let days = need_span.saturating_sub(*span_days);
                    children.push(
                        ui::Card::new()
                            .width(Size::fill())
                            .child(
                                ui::EmptyState::new(
                                    common::t("projection-not-enough"),
                                    t!(
                                        "projection-not-enough-body",
                                        count = i64::from(missing),
                                        days = i64::from(days)
                                    ),
                                )
                                .art(ui::EmptyArt::Icon(IconName::Progress)),
                            )
                            .child(ui::ProgressBar::new(
                                f32::from(*have) / f32::from((*need).max(1)),
                            ))
                            .child(weigh("me-weigh"))
                            .into_element(),
                    );
                    children.push(goal_card(view, units, None));
                }
                WeightOutlook::Stale { last } => {
                    children.push(
                        ui::Card::new()
                            .width(Size::fill())
                            .child(
                                ui::EmptyState::new(
                                    common::t("projection-stale"),
                                    t!(
                                        "projection-stale-body",
                                        day = crate::format::day_month(*last)
                                    ),
                                )
                                .art(ui::EmptyArt::Icon(IconName::Clock)),
                            )
                            .child(weigh("me-weigh"))
                            .into_element(),
                    );
                    children.push(goal_card(view, units, None));
                }
                WeightOutlook::NoData => children.push(no_data(weigh("me-weigh"))),
            },
            Read::Empty(_) => children.push(no_data(weigh("me-weigh"))),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        children.push(
            ui::Text::new(common::t("projection-disclaimer"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Subtle)
                .align(TextAlign::Center)
                .width(Size::fill())
                .into_element(),
        );
        page_with(common::PAGE_WIDTH, vec![bar], children)
    }
}

fn no_data(weigh: Element) -> Element {
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::EmptyState::new(
                common::t("projection-no-data"),
                common::t("projection-no-data-body"),
            )
            .art(ui::EmptyArt::Icon(IconName::Scale)),
        )
        .child(weigh)
        .into_element()
}

/// The weight goal: a target in the user's unit and, optionally, a day.
#[derive(Clone, PartialEq)]
pub struct WeightGoalSheet;

impl Component for WeightGoalSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let weight = use_data(|core| core.body().weight());
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let today = crate::context::today();
        let current = weight.read().data().cloned();
        let goal = current.as_ref().and_then(|view| view.goal);
        let start = goal.map_or_else(
            || {
                current
                    .as_ref()
                    .and_then(|view| view.trend.last())
                    .map_or(70_000, |point| (point.trend_kg * 1_000.0).round() as i64)
            },
            |goal| goal.target,
        );
        let mut grams = use_state(move || start);
        let mut by = use_state(move || goal.and_then(|goal| goal.by));
        let mut picking = use_state(|| false);
        let step = match units.mass {
            MassUnit::Kilogram => 500,
            MassUnit::Pound => 454,
        };
        let (min, max) = MeasurementKind::Weight.range();
        let shown = Mass::from_kg(grams() as f64 / 1_000.0)
            .map_or_else(String::new, |mass| crate::format::load_number(units, mass));
        let save = {
            let shell = shell.clone();
            move || {
                let body_goal = BodyGoal {
                    from: today,
                    kind: MeasurementKind::Weight,
                    target: grams(),
                    by: by(),
                };
                match shell.core().body().set_goal(&body_goal) {
                    Ok(()) => {
                        shell.haptic(Haptic::Success);
                        nav.write().close();
                    }
                    Err(err) => {
                        log::warn!("cannot save the weight goal: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                }
            }
        };
        let remove = goal.map(|goal| {
            let shell = shell.clone();
            ui::Button::ghost(common::t("projection-goal-remove"))
                .icon(IconName::Trash)
                .on_press(move || {
                    match shell
                        .core()
                        .body()
                        .delete_goal(MeasurementKind::Weight, goal.from)
                    {
                        Ok(()) => {
                            shell.haptic(Haptic::Success);
                            nav.write().close();
                        }
                        Err(err) => {
                            log::warn!("cannot remove the weight goal: {err}");
                            common::toast(crate::messages::error_text(&err.user_error()));
                        }
                    }
                })
        });
        let calendar = (picking() || by().is_some())
            .then(|| crate::format::cldr(today))
            .flatten()
            .map(|cldr_today| {
                ui::DatePicker::new(by().and_then(crate::format::cldr), cldr_today)
                    .first_day(crate::format::calendar_first_day())
                    .min(cldr_today)
                    .on_select(move |date: istmo_i18n::Date| {
                        by.set(crate::format::civil(date));
                    })
            });
        ui::Sheet::new()
            .title(common::t("projection-goal-title"))
            .subtitle(common::t("projection-goal-subtitle"))
            .on_dismiss(move || nav.write().close())
            .child(
                ui::NumberStepper::new(
                    common::t("me-weight"),
                    shown,
                    crate::format::mass_label(units),
                )
                .at_min(grams() - step < min)
                .at_max(grams() + step > max)
                .on_decrement(move || grams.set((grams() - step).max(min)))
                .on_increment(move || grams.set((grams() + step).min(max))),
            )
            .child(
                ui::ListRow::new(common::t("projection-goal-date"))
                    .subtitle(by().map_or_else(
                        || common::t("projection-goal-no-date"),
                        crate::format::day_month,
                    ))
                    .trailing(ui::Trailing::Switch(picking() || by().is_some()))
                    .on_press(move || {
                        if picking() || by().is_some() {
                            picking.set(false);
                            by.set(None);
                        } else {
                            picking.set(true);
                        }
                    }),
            )
            .maybe_child(calendar)
            .maybe_child(remove)
            .footer(
                ui::Button::primary(common::t("action-save"))
                    .size(ui::ButtonSize::Large)
                    .expanded()
                    .on_press(save),
            )
            .into_element()
    }
}
