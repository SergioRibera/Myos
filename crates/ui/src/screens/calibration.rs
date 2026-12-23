//! Test de calibración (P4): one exercise's working-load test, attempt by
//! attempt, with the reps in reserve on the scale and the estimate it
//! gives (`docs/science/calibration.md`).

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::Screen as Read;
use myos_app::plan::CalibrationTestView;
use myos_app::quantity::Units;
use myos_core::calibration::{Attempt, EASY_RIR, TARGET_REPS, TARGET_RIR, Verdict};
use myos_core::exercise::ExerciseId;
use myos_core::plan::CalibrationProtocol;
use myos_core::profile::EffortScale;
use myos_core::session::Rir;
use myos_core::units::Mass;
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed};
use super::live::step_load;
use super::load_entry::{LoadHelp, LoadKind, effort_meaning, fields};
use crate::context::{use_data, use_nav, use_shell};
use crate::nav::{Route, Sheet};
use crate::platform::Haptic;

/// The calibration test of one exercise.
#[derive(Clone, PartialEq)]
pub struct CalibrationScreen(pub ExerciseId);

/// What the user is about to log.
#[derive(Clone, Copy, PartialEq)]
struct Draft {
    load: Option<Mass>,
    reps: u16,
    rir: Option<u8>,
}

/// How an attempt went, in words ("Muy fácil (podías 14 o más)").
#[must_use]
pub fn attempt_feel(attempt: Attempt) -> String {
    let possible = i64::from(attempt.reps_possible());
    match attempt.verdict() {
        Verdict::TooEasy => t!("calibration-feel-easy", reps = possible),
        Verdict::AtLimit => common::t("calibration-feel-limit"),
        Verdict::OnTarget if attempt.rir.get() == TARGET_RIR => {
            common::t("calibration-feel-target")
        }
        Verdict::OnTarget if attempt.rir.get() > TARGET_RIR => {
            t!("calibration-feel-light", reps = possible)
        }
        Verdict::OnTarget => t!("calibration-feel-hard", reps = possible),
    }
}

/// `20 kg × 10`, or `× 8` without a load.
fn attempt_line(attempt: Attempt, units: Units) -> String {
    attempt.load.map_or_else(
        || t!("set-reps-only", count = i64::from(attempt.reps)),
        |load| {
            format!(
                "{} \u{00d7} {}",
                crate::format::load(units, load),
                attempt.reps
            )
        },
    )
}

fn attempt_row(number: usize, attempt: Attempt, units: Units) -> Element {
    let palette = ui::use_theme().palette;
    rect()
        .width(Size::fill())
        .padding((ui::Space::MD, ui::Space::LG))
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::Center)
        .spacing(ui::Space::LG)
        .corner_radius(ui::Radius::FIELD)
        .background(palette.surface)
        .child(ui::Text::new(number.to_string()).role(ui::TextRole::BodyStrong))
        .child(
            rect()
                .width(Size::flex(1.))
                .child(ui::Text::new(attempt_line(attempt, units)).role(ui::TextRole::BodyStrong)),
        )
        .child(
            ui::Text::new(attempt_feel(attempt))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

/// The load to start from: the next one the last attempt points to, its
/// own load, a working load from the best estimated 1RM, or a light one for
/// the equipment.
fn first_load(
    view: &CalibrationTestView,
    best: Option<f64>,
    kind: LoadKind,
    units: Units,
) -> Option<Mass> {
    if let Some(last) = view.last() {
        let step = step_load(units, Some(Mass::ZERO), true).unwrap_or(Mass::from_grams(2_500));
        return last.next_load(view.exercise.id, step).or(last.load);
    }
    let kg = best.map_or_else(
        || kind.first_try_kg(),
        |one_rep_max| one_rep_max / (1.0 + f64::from(TARGET_REPS + u16::from(TARGET_RIR)) / 30.0),
    );
    units.parse_mass((units.mass(Mass::from_kg(kg)?).value / 2.5).floor() * 2.5)
}

/// The screen's frame: the title stays, the test scrolls.
fn frame(top: Vec<Element>, children: Vec<Element>) -> ui::PageFrame {
    common::page_with(common::PAGE_WIDTH, top, children)
}

/// One numbered instruction.
fn step(number: usize, text: String) -> Element {
    let palette = ui::use_theme().palette;
    let circle = 28. * ui::use_environment().clamped_text_scale();
    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::flex())
        .spacing(ui::Space::MD)
        .child(
            rect()
                .width(Size::px(circle))
                .height(Size::px(circle))
                .center()
                .corner_radius(circle / 2.)
                .background(palette.ground)
                .child(ui::Text::new(number.to_string()).role(ui::TextRole::BodyStrong)),
        )
        .child(
            rect()
                .width(Size::flex(1.))
                .padding((ui::Space::XS, 0., 0., 0.))
                .child(ui::Text::new(text).role(ui::TextRole::Body)),
        )
        .into_element()
}

impl Component for CalibrationScreen {
    #[expect(
        clippy::too_many_lines,
        reason = "one screen: the attempts, the next attempt and the result"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let exercise = self.0;
        let test = use_data(move |core| core.plan().calibration_test(exercise));
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let known = use_data(move |core| {
            let detail = core.training().exercise(exercise);
            let detail = detail.data();
            let kind = detail
                .and_then(|detail| detail.definition.as_ref())
                .map_or(LoadKind::Other, |definition| {
                    LoadKind::of(definition.modality, definition.equipment)
                });
            (
                kind,
                detail.and_then(|detail| detail.best.map(|best| best.kg)),
            )
        });
        let (kind, best) = known();
        let units = units();
        let read = test.read().clone();
        let start = match &read {
            Read::Ready(view) => first_load(view, best, kind, units),
            Read::Empty(_) | Read::Failed(_) => None,
        };
        let mut draft = use_state(move || Draft {
            load: start,
            reps: TARGET_REPS,
            rir: None,
        });
        let back = ui::IconButton::new(IconName::Back, common::t("action-back"))
            .on_press(move || {
                nav.write().back();
            })
            .into_element();
        let view = match read {
            Read::Ready(view) => view,
            Read::Empty(_) => return frame(vec![back], Vec::new()).into_element(),
            Read::Failed(error) => {
                return frame(vec![back], vec![failed(&error, None)]).into_element();
            }
        };
        let protocol = view.protocol;
        let loaded = protocol == CalibrationProtocol::WorkingLoad;
        let position = view.sequence.iter().position(|id| *id == exercise);
        let next = position.and_then(|at| view.sequence.get(at + 1)).copied();
        let header = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .child(back)
            .child(
                rect()
                    .width(Size::flex(1.))
                    .cross_align(Alignment::Center)
                    .child(
                        ui::Text::new(common::t(if loaded {
                            "calibration-title-strength"
                        } else {
                            "calibration-title-reps"
                        }))
                        .role(ui::TextRole::BodyStrong),
                    )
                    .maybe_child(position.map(|at| {
                        ui::Text::new(t!(
                            "calibration-position",
                            number = i64::try_from(at + 1).unwrap_or(0),
                            total = i64::try_from(view.sequence.len()).unwrap_or(0)
                        ))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Deficit)
                    })),
            )
            .child(rect().width(Size::px(ui::Dimen::ICON_BUTTON)))
            .into_element();
        let reps = i64::from(TARGET_REPS);
        let left = i64::from(TARGET_RIR);
        let steps = if loaded {
            vec![
                common::t("calibration-step-load"),
                t!("calibration-step-reps", reps = reps),
                t!("calibration-step-answer", easy = i64::from(EASY_RIR)),
            ]
        } else {
            vec![
                t!("calibration-step-own", left = left),
                common::t("calibration-step-own-answer"),
            ]
        };
        let explain = ui::Card::new()
            .width(Size::fill())
            .child(
                ui::Text::new(if loaded {
                    t!("calibration-goal-load", reps = reps, left = left)
                } else {
                    common::t("calibration-goal-reps")
                })
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted),
            )
            .children(
                steps
                    .into_iter()
                    .enumerate()
                    .map(|(index, text)| step(index + 1, text)),
            )
            .child(
                ui::Button::secondary(common::t("calibration-how"))
                    .icon(IconName::Play)
                    .size(ui::ButtonSize::Medium)
                    .on_press(move || nav.write().open(Sheet::Technique(exercise))),
            );
        let current = draft();
        let mut children = vec![
            ui::Text::new(
                view.exercise
                    .name
                    .clone()
                    .unwrap_or_else(|| common::t("exercise-unnamed")),
            )
            .role(ui::TextRole::Title1)
            .into_element(),
            explain.into_element(),
        ];
        if !view.attempts.is_empty() {
            children.push(
                ui::Text::new(common::t("calibration-attempts").to_uppercase())
                    .role(ui::TextRole::Tag)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            );
            children.extend(
                view.attempts
                    .iter()
                    .enumerate()
                    .map(|(index, (_, attempt))| attempt_row(index + 1, *attempt, units)),
            );
        }
        // The next attempt.
        let mass_label = crate::format::mass_label(units);
        let mut steppers: Vec<Element> = Vec::new();
        if loaded {
            steppers.push(
                ui::NumberStepper::new(
                    common::t("live-weight"),
                    current.load.map_or_else(
                        || "0".to_owned(),
                        |load| crate::format::load_number(units, load),
                    ),
                    mass_label,
                )
                .at_min(current.load.is_none())
                .on_decrement(move || {
                    let now = draft.read().load;
                    draft.write().load = step_load(units, now, false);
                })
                .on_increment(move || {
                    let now = draft.read().load;
                    draft.write().load = step_load(units, now, true);
                })
                .into_element(),
            );
        }
        steppers.push(
            ui::NumberStepper::new(
                common::t("live-reps"),
                current.reps.to_string(),
                common::t("live-reps-unit"),
            )
            .at_min(current.reps <= 1)
            .on_decrement(move || {
                let reps = draft.read().reps;
                draft.write().reps = reps.saturating_sub(1).max(1);
            })
            .on_increment(move || {
                let reps = draft.read().reps;
                draft.write().reps = (reps + 1).min(50);
            })
            .into_element(),
        );
        children.push(
            ui::Text::new(t!(
                "calibration-attempt-number",
                number = i64::try_from(view.attempts.len() + 1).unwrap_or(0)
            ))
            .role(ui::TextRole::Tag)
            .tone(ui::Tone::Accent)
            .into_element(),
        );
        children.push(fields(steppers));
        if loaded {
            children.push(
                LoadHelp::new(kind, units, current.load, move |load: Mass| {
                    draft.write().load = Some(load);
                })
                .into_element(),
            );
        }
        let options = (0..=EASY_RIR)
            .map(|rir| {
                if rir == EASY_RIR {
                    t!("calibration-rir-more", rir = i64::from(rir)).into()
                } else {
                    rir.to_string().into()
                }
            })
            .collect();
        children.push(
            ui::Text::new(common::t("calibration-rir-question"))
                .role(ui::TextRole::BodyStrong)
                .into_element(),
        );
        children.push(
            ui::ScaleSelector::new(common::t("calibration-rir-question"), options)
                .selected(current.rir.map(usize::from))
                .on_select(move |index: usize| {
                    draft.write().rir = u8::try_from(index).ok();
                })
                .into_element(),
        );
        children.push(
            ui::Text::new(current.rir.map_or_else(
                || common::t("calibration-answer-first"),
                |left| effort_meaning(EffortScale::Rir, Some(usize::from(left))),
            ))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted)
            .into_element(),
        );
        let ready = current.rir.is_some() && (!loaded || current.load.is_some());
        let record_shell = shell.clone();
        let record = move || {
            let draft_now = draft();
            let Some(rir) = draft_now.rir.and_then(Rir::new) else {
                return;
            };
            let attempt = Attempt {
                load: if loaded { draft_now.load } else { None },
                reps: draft_now.reps,
                rir,
            };
            match record_shell
                .core()
                .plan()
                .record_attempt(exercise, protocol, attempt)
            {
                Ok(_) => {
                    record_shell.haptic(Haptic::Success);
                    let step =
                        step_load(units, Some(Mass::ZERO), true).unwrap_or(Mass::from_grams(2_500));
                    draft.set(Draft {
                        load: attempt.next_load(exercise, step).or(attempt.load),
                        reps: draft_now.reps,
                        rir: None,
                    });
                }
                Err(err) => {
                    log::warn!("cannot record the attempt: {err}");
                    record_shell.haptic(Haptic::Warning);
                    common::toast(crate::messages::error_text(&err.user_error()));
                }
            }
        };
        // The result so far.
        let last = view.last();
        if let Some(last) = last {
            let estimate = view.estimate();
            let (title, value) = match (loaded, estimate) {
                (true, Some(estimate)) => (
                    common::t("calibration-result-load"),
                    t!(
                        "calibration-result-value",
                        load = crate::format::load(units, estimate.working),
                        max = Mass::from_kg(estimate.one_rep_max.kg)
                            .map_or_else(String::new, |max| crate::format::load(units, max))
                    ),
                ),
                (true, None) => (
                    common::t("calibration-result-load"),
                    common::t("calibration-result-unknown"),
                ),
                (false, _) => (
                    common::t("calibration-result-reps"),
                    t!(
                        "calibration-result-reps-value",
                        reps = i64::from(last.reps),
                        rir = i64::from(last.rir.get())
                    ),
                ),
            };
            let hint = match last.verdict() {
                Verdict::TooEasy => Some(common::t("calibration-hint-easy")),
                Verdict::AtLimit => Some(common::t("calibration-hint-limit")),
                Verdict::OnTarget => None,
            };
            children.push(
                ui::Card::new()
                    .outlined()
                    .width(Size::fill())
                    .child(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .cross_align(Alignment::Center)
                            .spacing(ui::Space::SM)
                            .child(
                                rect()
                                    .width(Size::flex(1.))
                                    .spacing(ui::Space::XS)
                                    .child(
                                        ui::Text::new(title)
                                            .role(ui::TextRole::Detail)
                                            .tone(ui::Tone::Muted),
                                    )
                                    .child(ui::Text::new(value).role(ui::TextRole::Headline)),
                            )
                            .child(ui::Tag::new(
                                ui::Signal::Neutral,
                                common::t("muscle-estimated-short"),
                            )),
                    )
                    .maybe_child(hint.map(|hint| {
                        ui::Text::new(hint)
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted)
                    }))
                    .into_element(),
            );
        }
        let done = !view.attempts.is_empty();
        let finish_shell = shell;
        // One action at a time: save what was just answered, else go on.
        let action = if ready || !done {
            ui::Button::primary(common::t("calibration-record"))
                .size(ui::ButtonSize::Large)
                .enabled(ready)
                .expanded()
                .on_press(record)
        } else {
            ui::Button::primary(common::t(if next.is_some() {
                "calibration-next"
            } else {
                "calibration-finish"
            }))
            .size(ui::ButtonSize::Large)
            .expanded()
            .on_press(move || {
                if let Some(next) = next {
                    nav.write().replace(Route::Calibration(next));
                    return;
                }
                if let Err(err) = finish_shell.core().plan().finish_calibration() {
                    common::report(&finish_shell, "cannot finish the calibration session", &err);
                    return;
                }
                finish_shell.haptic(Haptic::Success);
                nav.write().back();
            })
        };
        if !done {
            children.push(
                rect()
                    .width(Size::fill())
                    .center()
                    .child(
                        ui::Button::plain(common::t(if next.is_some() {
                            "calibration-skip-exercise"
                        } else {
                            "calibration-close"
                        }))
                        .size(ui::ButtonSize::Small)
                        .on_press(move || {
                            if let Some(next) = next {
                                nav.write().replace(Route::Calibration(next));
                            } else {
                                nav.write().back();
                            }
                        }),
                    )
                    .into_element(),
            );
        }
        frame(vec![header], children).bottom(action).into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attempt_reads_against_the_target() {
        let attempt = |rir| Attempt {
            load: Mass::from_kg(20.0),
            reps: 10,
            rir: Rir::new(rir).expect("rir"),
        };
        assert_eq!(attempt(2).verdict(), Verdict::OnTarget);
        assert_eq!(attempt(4).verdict(), Verdict::TooEasy);
        assert_eq!(attempt(0).verdict(), Verdict::AtLimit);
    }
}
