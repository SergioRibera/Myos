//! Sesión en vivo (M3), gym mode: one exercise at a time, its sets, big
//! steppers, effort, the rest timer, supersets, unilateral sides, cardio
//! and swimming entries, and finishing into the summary.

use std::time::Duration;

use freya::prelude::*;
use istmo_i18n::t;
use jiff::Timestamp;
use myos_app::Screen as Read;
use myos_app::SyncPhase;
use myos_app::quantity::Units;
use myos_app::training::{
    ExerciseDetail, ItemProgress, LiveSessionView, PlannedDay, PlannedItem, SessionView,
};
use myos_core::equipment::EquipmentSet;
use myos_core::exercise::{ExerciseId, Modality};
use myos_core::muscle::MuscleRole;
use myos_core::profile::EffortScale;
use myos_core::routine::EffortTarget;
use myos_core::session::{Effort, Rir, Rpe, SetId, SetRecord, Side, Stroke};
use myos_core::units::{Distance, Mass};
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed};
use super::load_entry::{LoadHelp, LoadKind, effort_meaning, effort_question, fields};
use crate::context::{Shell, use_data, use_nav, use_revision, use_shell};
use crate::nav::{LibraryPurpose, Nav, Route, Sheet};
use crate::platform::{Haptic, RestAlarm};

/// The live session screen.
#[derive(Clone, PartialEq)]
pub struct Live;

/// Default rest after a set.
pub const REST: Duration = Duration::from_secs(90);
/// Rest steps of the timer's −/+ buttons.
const REST_STEP: Duration = Duration::from_secs(15);

/// What the steppers hold before the set is logged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draft {
    /// External load.
    pub load: Option<Mass>,
    /// Repetitions.
    pub reps: u16,
    /// Effort chosen on the scale (index), if any.
    pub effort: Option<usize>,
    /// Side trained.
    pub side: Side,
    /// Cardio and swimming time, seconds.
    pub seconds: u32,
    /// Cardio and swimming distance, meters.
    pub meters: u32,
    /// Swimming stroke.
    pub stroke: Stroke,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            load: None,
            reps: 10,
            effort: None,
            side: Side::Both,
            seconds: 20 * 60,
            meters: 1_000,
            stroke: Stroke::Freestyle,
        }
    }
}

/// The scale shown for effort: RIR 0..4+ or RPE 6..10.
#[must_use]
pub fn effort_options(scale: EffortScale) -> Vec<String> {
    match scale {
        EffortScale::Rir => ["0", "1", "2", "3", "4+"].map(str::to_owned).to_vec(),
        EffortScale::Rpe => ["6", "7", "8", "9", "10"].map(str::to_owned).to_vec(),
    }
}

/// The effort of option `index` on `scale`.
#[must_use]
pub fn effort_of(scale: EffortScale, index: usize) -> Option<Effort> {
    let index = u8::try_from(index).ok()?;
    match scale {
        EffortScale::Rir => Rir::new(index).map(Effort::Rir),
        EffortScale::Rpe => Rpe::new(f64::from(index) + 6.0).map(Effort::Rpe),
    }
}

/// The option of a logged effort on `scale`.
#[must_use]
pub fn option_of(scale: EffortScale, effort: Effort) -> Option<usize> {
    let rir = effort.reps_in_reserve().round().clamp(0.0, 4.0);
    match scale {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=4"
        )]
        EffortScale::Rir => Some(rir as usize),
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=4"
        )]
        EffortScale::Rpe => Some(4 - rir as usize),
    }
}

/// The set the draft describes, for `exercise` measured as `modality`.
#[must_use]
pub fn record(
    exercise: ExerciseId,
    modality: Modality,
    draft: &Draft,
    scale: EffortScale,
    superset: Option<u16>,
) -> SetRecord {
    let mut set = SetRecord::new(exercise).with_side(draft.side);
    match modality {
        Modality::Strength | Modality::Calisthenics => {
            set = match draft.load {
                Some(load) => set.with_lift(load, draft.reps),
                None => set.with_reps(draft.reps),
            };
            if let Some(effort) = draft.effort.and_then(|index| effort_of(scale, index)) {
                set = set.with_effort(effort);
            }
        }
        Modality::Cardio => {
            set = set
                .with_duration(Duration::from_secs(u64::from(draft.seconds)))
                .with_distance(Distance::from_meters(draft.meters));
        }
        Modality::Swimming => {
            set = set
                .with_duration(Duration::from_secs(u64::from(draft.seconds)))
                .with_distance(Distance::from_meters(draft.meters))
                .with_stroke(draft.stroke);
        }
    }
    match superset {
        Some(group) => set.in_superset(group),
        None => set,
    }
}

/// The draft that repeats `set` (the next set starts as the last one).
#[must_use]
pub fn draft_of(set: &SetRecord, scale: EffortScale) -> Draft {
    Draft {
        load: set.load,
        reps: set.reps.unwrap_or(10),
        effort: set.effort.and_then(|effort| option_of(scale, effort)),
        side: set.side,
        seconds: set.duration.map_or(20 * 60, |duration| {
            u32::try_from(duration.as_secs()).unwrap_or(u32::MAX)
        }),
        meters: set.distance.map_or(1_000, Distance::meters),
        stroke: set.stroke.unwrap_or(Stroke::Freestyle),
    }
}

/// Weight step of the stepper in the user's unit (kg: 2.5, lb: 5).
#[must_use]
pub fn step_load(units: Units, load: Option<Mass>, up: bool) -> Option<Mass> {
    let delta = match units.mass {
        myos_core::profile::MassUnit::Kilogram => 2.5,
        myos_core::profile::MassUnit::Pound => 5.0,
    };
    let now = load.map_or(0.0, |load| units.mass(load).value);
    let next = if up { now + delta } else { now - delta };
    if next <= 0.0 {
        None
    } else {
        units.parse_mass((next / delta).round() * delta)
    }
}

/// One line of a logged set: `24 × 10`, `20 min · 3,2 km`.
#[must_use]
pub fn set_line(set: &SetRecord, units: Units) -> String {
    match (set.load, set.reps, set.duration, set.distance) {
        (Some(load), Some(reps), _, _) => format!(
            "{} \u{00d7} {reps}",
            crate::format::load_number(units, load)
        ),
        (None, Some(reps), _, _) => t!("set-reps-only", count = i64::from(reps)),
        (_, _, Some(duration), Some(distance)) => format!(
            "{} \u{00b7} {}",
            crate::format::duration(duration.as_secs()),
            distance_text(distance, units)
        ),
        (_, _, Some(duration), None) => crate::format::duration(duration.as_secs()),
        (_, _, None, Some(distance)) => distance_text(distance, units),
        (_, None, None, None) => common::t("set-empty"),
    }
}

fn distance_text(distance: Distance, units: Units) -> String {
    let amount = units.distance(distance);
    let unit = match amount.unit {
        myos_core::profile::DistanceUnit::Kilometer => istmo_i18n::format::DistanceUnit::Kilometer,
        myos_core::profile::DistanceUnit::Mile => istmo_i18n::format::DistanceUnit::Mile,
    };
    let formatter = crate::format::formatter();
    format!(
        "{} {}",
        formatter.number(amount.value, istmo_i18n::Fraction::up_to(2)),
        formatter.distance_label(unit)
    )
}

/// The exercises of the session in order: the routine day's items when it
/// follows one, then those with sets, then the ones planned without a set
/// yet.
#[must_use]
pub fn exercises(view: &SessionView, planned: &[ExerciseId]) -> Vec<ExerciseId> {
    let mut order: Vec<ExerciseId> = Vec::new();
    let from_plan = view
        .plan
        .iter()
        .flat_map(|plan| &plan.items)
        .map(|planned| planned.item.exercise);
    let logged = view.groups.iter().map(|group| group.exercise.id);
    for exercise in from_plan.chain(logged).chain(planned.iter().copied()) {
        if !order.contains(&exercise) {
            order.push(exercise);
        }
    }
    order
}

/// The first exercise of `order` with planned sets left (where a routine
/// day resumes), else the first.
#[must_use]
pub fn resume_at(plan: Option<&PlannedDay>, order: &[ExerciseId]) -> usize {
    plan.and_then(|plan| {
        order.iter().position(|exercise| {
            plan.items
                .iter()
                .filter(|planned| planned.item.exercise == *exercise)
                .any(|planned| planned.done < planned.item.sets)
        })
    })
    .unwrap_or(0)
}

/// Targets of a routine item as a sentence: how many sets and reps, when to
/// stop and how long to rest.
#[must_use]
pub fn target_sentence(planned: &PlannedItem) -> String {
    let item = &planned.item;
    let sets = i64::from(item.sets);
    let mut parts = vec![match item.reps {
        Some((min, max)) if min == max => {
            t!("live-target-fixed", sets = sets, reps = i64::from(min))
        }
        Some((min, max)) => t!(
            "live-target-range",
            sets = sets,
            min = i64::from(min),
            max = i64::from(max)
        ),
        None => t!("live-target-sets", sets = sets),
    }];
    if let Some(full) = planned.full_sets {
        parts.push(t!("live-target-lighter", sets = i64::from(full)));
    }
    if let Some(effort) = item.effort {
        let left = match effort {
            EffortTarget::Rir(rir) => i64::from(rir.get()),
            EffortTarget::Rpe(rpe) => {
                #[expect(clippy::cast_possible_truncation, reason = "0 to 10")]
                let left = (10.0 - rpe.get()).round() as i64;
                left
            }
        };
        parts.push(if left <= 0 {
            common::t("live-target-limit")
        } else {
            t!("live-target-effort", count = left)
        });
    }
    if let Some(rest) = item.rest.or(planned.rest) {
        parts.push(t!("live-target-rest", rest = crate::format::rest(rest)));
    }
    parts.join(" ")
}

fn offline_pill() -> Option<Element> {
    let sync = use_data(|core| core.sync_status().get().phase);
    matches!(*sync.read(), SyncPhase::Offline).then(|| {
        ui::Banner::new(
            ui::Signal::Neutral,
            IconName::WifiOff,
            common::t("live-offline"),
        )
        .style(ui::BannerStyle::Pill)
        .into_element()
    })
}

/// End the session and show its summary.
fn finish(shell: &Shell, mut nav: State<Nav>, live: LiveSessionView) {
    match shell.core().training().end_session(live.id) {
        Ok(()) => {
            shell.haptic(Haptic::Success);
            shell.platform().cancel_rest_alarm();
            let mut nav = nav.write();
            nav.clear_plan();
            nav.replace(Route::Summary(live.id, live.day));
        }
        Err(err) => {
            log::warn!("cannot end the session: {err}");
            shell.haptic(Haptic::Warning);
            common::toast(crate::messages::error_text(&err.user_error()));
        }
    }
}

impl Component for Live {
    fn render(&self) -> impl IntoElement {
        let live = use_data(|core| core.training().live_session().ok().flatten());
        match live() {
            Some(live) => LiveLoaded(live).into_element(),
            None => NoLiveSession.into_element(),
        }
    }
}

/// The live session once found.
#[derive(Clone, PartialEq)]
struct LiveLoaded(LiveSessionView);

impl Component for LiveLoaded {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let revision = use_revision();
        let live = self.0;
        let id = use_reactive(&live);
        let view = use_memo(move || {
            let _seen = *revision.read();
            let live = *id.read();
            shell.core().training().session(live.id, live.day)
        });
        let read = view.read().clone();
        match read {
            Read::Ready(view) => LiveBody { live, view }.into_element(),
            Read::Empty(_) => NoLiveSession.into_element(),
            Read::Failed(error) => rect()
                .expanded()
                .padding(ui::Space::XL)
                .child(
                    ui::NavBar::new(common::t("live-title"))
                        .back_label(common::t("action-back"))
                        .on_back(move || {
                            nav.write().back();
                        }),
                )
                .child(failed(&error, None))
                .into_element(),
        }
    }
}

/// No session is being logged (it was finished on another device, or
/// deleted): offer to start one.
#[derive(Clone, PartialEq)]
struct NoLiveSession;

impl Component for NoLiveSession {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        common::page(vec![
            common::nav_bar(common::t("live-title")).into_element(),
            ui::Card::new()
                .child(
                    ui::EmptyState::new(common::t("live-none-title"), common::t("live-none-body"))
                        .art(ui::EmptyArt::Icon(IconName::Dumbbell))
                        .action(
                            common::t("today-start-session"),
                            Some(IconName::Play),
                            move || {
                                nav.write().back();
                                super::today::start_session(&shell, nav);
                            },
                        ),
                )
                .into_element(),
        ])
    }
}

#[derive(Clone, PartialEq)]
struct LiveBody {
    live: LiveSessionView,
    view: SessionView,
}

impl Component for LiveBody {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let live = self.live;
        let planned = nav.read().planned().to_vec();
        let order = exercises(&self.view, &planned);
        let plan = self.view.plan.clone();
        let start_at = resume_at(plan.as_ref(), &order);
        let selected = use_state(move || start_at);
        let mut tick = use_state(|| 0_u64);
        let mut rest_until = use_state(|| None::<Timestamp>);
        let rest_total = use_state(|| REST);
        use_provide_context(|| LiveClock {
            tick,
            rest_until,
            rest_total,
        });
        let mut confirm_finish = use_state(|| false);
        use_hook(move || {
            spawn(async move {
                loop {
                    freya::prelude::timer(Duration::from_secs(1)).await;
                    let next = *tick.peek() + 1;
                    tick.set(next);
                }
            });
        });
        let title = match &plan {
            Some(plan) => super::routines::day_title(plan.day, &plan.name),
            None => self
                .view
                .groups
                .first()
                .and_then(|group| group.exercise.name.clone())
                .unwrap_or_else(|| common::t("live-title")),
        };
        let finish_shell = shell;
        let header = rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::flex())
            .spacing(ui::Space::MD)
            .child(
                ui::IconButton::new(IconName::ChevronDown, common::t("live-minimize")).on_press(
                    move || {
                        nav.write().back();
                    },
                ),
            )
            .child(
                rect()
                    .width(Size::flex(1.))
                    .cross_align(Alignment::Center)
                    .child(
                        ui::Text::new(title)
                            .role(ui::TextRole::BodyStrong)
                            .max_lines(1),
                    )
                    .child(Elapsed(live.started_at)),
            )
            .child(
                ui::Button::secondary(common::t("live-finish"))
                    .size(ui::ButtonSize::Medium)
                    .on_press(move || confirm_finish.set(true)),
            );

        let count = order.len();
        let current = selected().min(count.saturating_sub(1));
        let mut top = vec![header.into_element()];
        top.extend(offline_pill());
        let page = order.get(current).copied().map_or_else(
            || {
                common::page_with(
                    COLUMN,
                    top.clone(),
                    vec![
                        ui::Card::new()
                            .child(
                                ui::EmptyState::new(
                                    common::t("live-empty-title"),
                                    common::t("live-empty-body"),
                                )
                                .art(ui::EmptyArt::Icon(IconName::Dumbbell))
                                .action(
                                    common::t("live-add-exercise"),
                                    Some(IconName::Plus),
                                    move || {
                                        nav.write().push(Route::Library(
                                            LibraryPurpose::AddToSession(None),
                                        ));
                                    },
                                ),
                            )
                            .into_element(),
                    ],
                )
                .maybe_bottom(rest_until().map(|_| RestTimer))
                .into_element()
            },
            |exercise| {
                let mut top = top.clone();
                top.push(
                    ui::StepProgress::new(
                        count,
                        current,
                        t!(
                            "live-exercise-of",
                            current = (current + 1) as i64,
                            total = count as i64
                        ),
                    )
                    .into_element(),
                );
                rect()
                    .key(exercise.uuid())
                    .expanded()
                    .child(ExerciseLog {
                        live,
                        exercise,
                        planned: plan
                            .as_ref()
                            .and_then(|plan| plan.item_for(exercise))
                            .cloned(),
                        view: self.view.clone(),
                        index: current,
                        total: count,
                        selected,
                        top,
                    })
                    .into_element()
            },
        );
        let dialog = confirm_finish().then(|| {
            ui::Dialog::new(
                common::t("live-finish-title"),
                finish_text(plan.as_ref(), self.view.card.sets),
                common::t("live-finish"),
            )
            .icon(IconName::Check)
            .on_confirm(move || {
                confirm_finish.set(false);
                rest_until.set(None);
                finish(&finish_shell, nav, live);
            })
            .cancel(common::t("live-keep-going"), move || {
                confirm_finish.set(false);
            })
        });
        rect()
            .expanded()
            .background(ui::use_theme().palette.ground)
            .child(page)
            .maybe_child(dialog)
    }
}

/// Widest column of the session on tablets and desktops.
const COLUMN: f32 = 720.;

/// What ending the session now means: the exercises left, by name, and
/// that only what was logged counts.
fn finish_text(plan: Option<&PlannedDay>, sets: u32) -> String {
    let logged = t!("live-finish-body", count = i64::from(sets));
    let Some(plan) = plan else {
        return logged;
    };
    let left: Vec<String> = plan
        .items
        .iter()
        .filter(|item| item.progress() != ItemProgress::Finished)
        .map(|item| {
            item.name
                .clone()
                .unwrap_or_else(|| common::t("exercise-unnamed"))
        })
        .collect();
    if left.is_empty() {
        return logged;
    }
    let shown = left.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    let more = left.len().saturating_sub(3);
    let names = if more == 0 {
        shown
    } else {
        t!(
            "live-finish-more",
            names = shown,
            count = i64::try_from(more).unwrap_or(i64::MAX)
        )
    };
    format!(
        "{} {logged}",
        t!(
            "live-finish-left",
            left = i64::try_from(left.len()).unwrap_or(i64::MAX),
            total = i64::try_from(plan.items.len()).unwrap_or(i64::MAX),
            names = names
        )
    )
}

/// Time since the session started, redrawn every second.
#[derive(Clone, PartialEq)]
struct Elapsed(Timestamp);

impl Component for Elapsed {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let clock = use_consume::<LiveClock>();
        let _second = (clock.tick)();
        let elapsed = shell
            .core()
            .now()
            .duration_since(self.0)
            .unsigned_abs()
            .as_secs();
        ui::Text::new(crate::format::clock(elapsed))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Accent)
    }
}

/// The session's second hand and rest timer, shared by the parts that
/// redraw with them.
#[derive(Clone, Copy, PartialEq)]
struct LiveClock {
    /// Seconds since the screen opened.
    tick: State<u64>,
    /// When the rest ends; `None` when nobody rests.
    rest_until: State<Option<Timestamp>>,
    /// How long the rest was set to last.
    rest_total: State<Duration>,
}

/// Start (or restart) the rest timer: until `seconds` from now, with an
/// alarm.
fn start_rest(shell: &Shell, clock: LiveClock, seconds: Duration) {
    let (mut until, mut total) = (clock.rest_until, clock.rest_total);
    total.set(seconds.max(Duration::from_secs(1)));
    let Ok(end) = shell.core().now().checked_add(seconds) else {
        return;
    };
    until.set(Some(end));
    let alarm_on = shell
        .core()
        .settings()
        .toggle(myos_app::settings::DeviceToggle::RestAlarm)
        .unwrap_or(true);
    if !alarm_on {
        return;
    }
    shell.platform().schedule_rest_alarm(RestAlarm {
        at: end,
        title: common::t("rest-alarm-title"),
        body: common::t("rest-alarm-body"),
    });
}

/// The rest left, with a quarter minute less or more and a way out.
#[derive(Clone, PartialEq)]
struct RestTimer;

impl Component for RestTimer {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let clock = use_consume::<LiveClock>();
        let _second = (clock.tick)();
        let mut until = clock.rest_until;
        let Some(end) = until() else {
            return rect().into_element();
        };
        let left = end.duration_since(shell.core().now()).as_secs().max(0);
        let left = u64::try_from(left).unwrap_or(0);
        let fraction = (left as f32 / (clock.rest_total)().as_secs_f32()).clamp(0., 1.);
        let label = common::t(if left == 0 { "rest-done" } else { "rest-label" });
        let (minus, plus, skip) = (shell.clone(), shell.clone(), shell);
        // Side by side while it fits; the controls under the time with
        // large text.
        let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
        let time = rect()
            .width(if stack { Size::fill() } else { Size::flex(1.) })
            .child(
                ui::Text::new(label.clone())
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
                    .max_lines(1),
            )
            .child(
                ui::Text::new(crate::format::clock(left))
                    .role(ui::TextRole::Title1)
                    .max_lines(1),
            );
        let controls = rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(ui::Space::SM)
            .child(
                ui::IconButton::new(IconName::Minus, common::t("rest-less"))
                    .enabled(left > 0)
                    .on_press(move || {
                        let next = Duration::from_secs(left).saturating_sub(REST_STEP);
                        start_rest(&minus, clock, next);
                    }),
            )
            .child(
                ui::IconButton::new(IconName::Plus, common::t("rest-more")).on_press(move || {
                    start_rest(&plus, clock, Duration::from_secs(left) + REST_STEP);
                }),
            )
            .child(
                ui::IconButton::new(IconName::Close, common::t("rest-skip")).on_press(move || {
                    until.set(None);
                    skip.platform().cancel_rest_alarm();
                }),
            );
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .maybe(!stack, |row| {
                        row.horizontal()
                            .cross_align(Alignment::Center)
                            .content(Content::flex())
                    })
                    .child(time)
                    .child(controls),
            )
            .child(ui::ProgressBar::new(fraction))
            .into_element()
    }
}

#[derive(Clone, PartialEq)]
struct ExerciseLog {
    live: LiveSessionView,
    exercise: ExerciseId,
    /// The routine item it fulfils, when the session follows a day.
    planned: Option<PlannedItem>,
    view: SessionView,
    index: usize,
    total: usize,
    /// The exercise shown.
    selected: State<usize>,
    /// What stays above the exercise: the session's bar and its progress.
    top: Vec<Element>,
}

fn primary_muscles(detail: &ExerciseDetail) -> Vec<myos_core::muscle::Muscle> {
    detail
        .definition
        .as_ref()
        .map(|definition| {
            definition
                .targets
                .iter()
                .filter(|target| target.role == MuscleRole::Primary)
                .map(|target| target.muscle)
                .collect()
        })
        .unwrap_or_default()
}

impl Component for ExerciseLog {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let exercise = self.exercise;
        let session = self.live.id;
        let target = use_reactive(&exercise);
        let detail = use_data(move |core| core.training().exercise(*target.read()));
        let previous = use_data(move |core| {
            core.training()
                .previous_sets(*target.read(), session)
                .unwrap_or_default()
        });
        let settings = use_data(|core| core.settings().view());
        let (units, scale) = match &*settings.read() {
            Read::Ready(view) => (view.units, view.preferences.effort_scale),
            Read::Empty(_) | Read::Failed(_) => (Units::default(), EffortScale::Rir),
        };
        let detail = detail.read().clone();
        let modality = match &detail {
            Read::Ready(detail) => detail
                .definition
                .as_ref()
                .map_or(Modality::Strength, |definition| definition.modality),
            Read::Empty(_) | Read::Failed(_) => Modality::Strength,
        };
        let name = match &detail {
            Read::Ready(detail) => detail.exercise.name.clone(),
            Read::Empty(_) | Read::Failed(_) => None,
        }
        .unwrap_or_else(|| common::t("exercise-unnamed"));
        let done: Vec<(SetId, SetRecord)> = self
            .view
            .groups
            .iter()
            .find(|group| group.exercise.id == exercise)
            .map(|group| group.sets.clone())
            .unwrap_or_default();
        let previous = previous.read().clone();
        let start = done
            .last()
            .map(|(_, set)| set.clone())
            .or_else(|| previous.first().cloned());
        let target = self.planned.clone();
        let mut draft = use_state(move || {
            // Nothing logged before: the routine's target starts it.
            let fresh = start.is_none();
            let mut draft = start.map(|set| draft_of(&set, scale)).unwrap_or_default();
            if fresh && let Some(target) = &target {
                if let Some((min, _)) = target.item.reps {
                    draft.reps = min;
                }
                if draft.load.is_none() {
                    draft.load = target.item.load;
                }
            }
            draft
        });
        let mut editing = use_state(|| None::<SetId>);
        let planned_group = self.planned.as_ref().and_then(|planned| planned.superset);
        let superset = done
            .iter()
            .find_map(|(_, set)| set.superset)
            .or(planned_group);
        let mut grouped = use_state(move || superset.is_some());
        let group_number =
            planned_group.unwrap_or_else(|| u16::try_from(self.index / 2 + 1).unwrap_or(1));
        let item_id = self.planned.as_ref().map(|planned| planned.item.id);
        let rest_target = self
            .planned
            .as_ref()
            .and_then(|planned| planned.rest)
            .unwrap_or(REST);
        let current = *draft.read();
        let clock = use_consume::<LiveClock>();
        let mut one_side = use_state(move || draft.peek().side != Side::Both);
        let mut options = use_state(|| false);
        let mut extra = use_state(|| false);
        let mut selected = self.selected;
        let (index, total) = (self.index, self.total);

        let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
        // Muscles of the exercise.
        let chips = match &detail {
            Read::Ready(detail) => primary_muscles(detail)
                .into_iter()
                .map(|muscle| {
                    ui::Chip::new(crate::format::muscle(muscle))
                        .kind(ui::ChipKind::Neutral)
                        .into_element()
                })
                .collect(),
            Read::Empty(_) | Read::Failed(_) => Vec::new(),
        };
        let heading = rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(
                ui::Text::new(
                    t!(
                        "live-exercise-overline",
                        current = (self.index + 1) as i64,
                        total = self.total as i64
                    )
                    .to_uppercase(),
                )
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Muted),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .maybe(!stack, |row| {
                        row.horizontal()
                            .cross_align(Alignment::Center)
                            .content(Content::flex())
                    })
                    .child(
                        rect()
                            .width(if stack { Size::fill() } else { Size::flex(1.) })
                            .child(ui::Text::new(name).role(ui::TextRole::Title1)),
                    )
                    .child(
                        ui::Button::ghost(common::t("live-how"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Play)
                            .on_press(move || nav.write().open(Sheet::Technique(exercise))),
                    ),
            )
            .child(rect().horizontal().spacing(ui::Space::SM).children(chips))
            .maybe_child(self.planned.as_ref().map(|planned| {
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::XS)
                    .child(
                        ui::Text::new(target_sentence(planned))
                            .role(ui::TextRole::BodyStrong)
                            .tone(ui::Tone::Accent),
                    )
                    .maybe_child(planned.item.note.as_ref().map(|note| {
                        ui::Text::new(note.clone())
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted)
                    }))
            }));

        // Sets table: logged sets, then the one being entered.
        let previous_line = |index: usize| {
            previous
                .get(index)
                .map_or_else(|| "\u{2014}".to_owned(), |set| set_line(set, units))
        };
        let effort_text = |set: &SetRecord| {
            set.effort
                .and_then(|effort| option_of(scale, effort))
                .and_then(|index| effort_options(scale).get(index).cloned())
                .unwrap_or_else(|| "\u{00b7}".to_owned())
        };
        let strength = matches!(modality, Modality::Strength | Modality::Calisthenics);
        let row = |number: usize, result: String, reps: String| {
            let row = ui::SetRow::new(u16::try_from(number).unwrap_or(u16::MAX), result);
            if strength { row.reps(reps) } else { row }
        };
        let mut rows: Vec<ui::SetRow> = done
            .iter()
            .enumerate()
            .map(|(index, (set_id, set))| {
                let set_id = *set_id;
                let set = set.clone();
                let (weight, reps) = if strength {
                    (
                        set.load.map_or_else(
                            || "\u{2014}".to_owned(),
                            |load| crate::format::load_number(units, load),
                        ),
                        set.reps.map_or_else(String::new, |reps| reps.to_string()),
                    )
                } else {
                    (set_line(&set, units), String::new())
                };
                row(index + 1, weight, reps)
                    .previous(previous_line(index))
                    .effort(effort_text(&set))
                    .state(if editing() == Some(set_id) {
                        ui::SetState::Active
                    } else {
                        ui::SetState::Done
                    })
                    .on_toggle(move || {
                        draft.set(draft_of(&set, scale));
                        one_side.set(set.side != Side::Both);
                        editing.set(Some(set_id));
                    })
            })
            .collect();
        if editing().is_none() {
            let next = done.len();
            let preview = record(exercise, modality, &current, scale, None);
            let (weight, reps) = if strength {
                (
                    current.load.map_or_else(
                        || "\u{2014}".to_owned(),
                        |load| crate::format::load_number(units, load),
                    ),
                    current.reps.to_string(),
                )
            } else {
                (set_line(&preview, units), String::new())
            };
            rows.push(
                row(next + 1, weight, reps)
                    .previous(previous_line(next))
                    .state(ui::SetState::Active),
            );
            // The routine's sets still to do after this one.
            let planned_sets = self
                .planned
                .as_ref()
                .map_or(0, |planned| usize::from(planned.item.sets));
            for later in (next + 1)..planned_sets {
                let (weight, reps) = if strength {
                    (
                        current.load.map_or_else(
                            || "\u{2014}".to_owned(),
                            |load| crate::format::load_number(units, load),
                        ),
                        current.reps.to_string(),
                    )
                } else {
                    (set_line(&preview, units), String::new())
                };
                rows.push(
                    row(later + 1, weight, reps)
                        .previous(previous_line(later))
                        .state(ui::SetState::Pending),
                );
            }
        }
        let effort_column = common::t(if scale == EffortScale::Rir {
            "sets-col-rir"
        } else {
            "sets-col-rpe"
        });
        let columns = if strength {
            ui::SetColumns::new(
                common::t("sets-col-set"),
                common::t("sets-col-previous"),
                crate::format::mass_label(units),
                effort_column,
            )
            .reps(common::t("sets-col-reps"))
        } else {
            ui::SetColumns::new(
                common::t("sets-col-set"),
                common::t("sets-col-previous"),
                common::t("sets-col-result"),
                effort_column,
            )
        };
        let table = ui::SetTable::new(columns).rows(rows);

        // Entry: steppers by modality, side, effort.
        let mass_label = crate::format::mass_label(units);
        let entry: Element = match modality {
            Modality::Strength | Modality::Calisthenics => fields(vec![
                ui::NumberStepper::new(
                    common::t(if modality == Modality::Calisthenics {
                        "live-ballast"
                    } else {
                        "live-weight"
                    }),
                    current.load.map_or_else(
                        || "0".to_owned(),
                        |load| crate::format::load_number(units, load),
                    ),
                    mass_label,
                )
                .at_min(current.load.is_none())
                .on_decrement({
                    let shell = shell.clone();
                    move || {
                        let now = draft.read().load;
                        if now.is_none() {
                            shell.haptic(Haptic::Boundary);
                        } else {
                            draft.write().load = step_load(units, now, false);
                            shell.haptic(Haptic::Selection);
                        }
                    }
                })
                .on_increment({
                    let shell = shell.clone();
                    move || {
                        let now = draft.read().load;
                        draft.write().load = step_load(units, now, true);
                        shell.haptic(Haptic::Selection);
                    }
                })
                .on_typed(move |text: String| {
                    if let Some(value) = crate::format::parse_positive(&text) {
                        draft.write().load = units.parse_mass(value);
                    } else if text.trim() == "0" {
                        draft.write().load = None;
                    }
                })
                .into_element(),
                ui::NumberStepper::new(
                    common::t("live-reps"),
                    current.reps.to_string(),
                    common::t("live-reps-unit"),
                )
                .at_min(current.reps <= 1)
                .on_decrement({
                    let shell = shell.clone();
                    move || {
                        let reps = draft.read().reps;
                        if reps <= 1 {
                            shell.haptic(Haptic::Boundary);
                        } else {
                            draft.write().reps = reps - 1;
                            shell.haptic(Haptic::Selection);
                        }
                    }
                })
                .on_increment({
                    let shell = shell.clone();
                    move || {
                        let reps = draft.read().reps;
                        draft.write().reps = reps.saturating_add(1);
                        shell.haptic(Haptic::Selection);
                    }
                })
                .on_typed(move |text: String| {
                    if let Ok(reps) = text.trim().parse::<u16>()
                        && reps >= 1
                    {
                        draft.write().reps = reps;
                    }
                })
                .into_element(),
            ]),
            Modality::Cardio | Modality::Swimming => {
                // Pools count in the swimming unit (25 m or 25 yd lengths);
                // the set is stored in meters either way.
                let yards = modality == Modality::Swimming
                    && units.swim == myos_app::quantity::SwimUnit::Yard;
                let (distance_step, distance_unit) = match modality {
                    Modality::Swimming if yards => (25, common::t("unit-yards")),
                    Modality::Swimming => (25, common::t("unit-meters")),
                    _ => (100, common::t("unit-meters")),
                };
                let shown = move |meters: u32| -> u32 {
                    if yards {
                        units
                            .swim_distance(Distance::from_meters(meters))
                            .value
                            .round()
                            .clamp(0.0, f64::from(u32::MAX)) as u32
                    } else {
                        meters
                    }
                };
                let stored = move |value: u32| -> u32 {
                    if yards {
                        units
                            .parse_swim(f64::from(value))
                            .map_or(value, Distance::meters)
                    } else {
                        value
                    }
                };
                fields(vec![
                    ui::NumberStepper::new(
                        common::t("live-time"),
                        (current.seconds / 60).to_string(),
                        common::t("unit-minutes"),
                    )
                    .at_min(current.seconds <= 60)
                    .on_decrement(move || {
                        let seconds = draft.read().seconds;
                        draft.write().seconds = seconds.saturating_sub(60).max(60);
                    })
                    .on_increment(move || {
                        let seconds = draft.read().seconds;
                        draft.write().seconds = seconds.saturating_add(60);
                    })
                    .on_typed(move |text: String| {
                        if let Ok(minutes) = text.trim().parse::<u32>()
                            && minutes >= 1
                        {
                            draft.write().seconds = minutes.saturating_mul(60);
                        }
                    })
                    .into_element(),
                    ui::NumberStepper::new(
                        common::t("live-distance"),
                        crate::format::integer(i64::from(shown(current.meters))),
                        distance_unit,
                    )
                    .at_min(shown(current.meters) <= distance_step)
                    .on_decrement(move || {
                        let value = shown(draft.read().meters);
                        draft.write().meters =
                            stored(value.saturating_sub(distance_step).max(distance_step));
                    })
                    .on_increment(move || {
                        let value = shown(draft.read().meters);
                        draft.write().meters = stored(value.saturating_add(distance_step));
                    })
                    .on_typed(move |text: String| {
                        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                        if let Ok(value) = digits.parse::<u32>()
                            && value >= 1
                        {
                            draft.write().meters = stored(value);
                        }
                    })
                    .into_element(),
                ])
            }
        };
        // One side at a time: only the two sides, "both" is the switch off.
        let side_control = (strength && one_side()).then(|| {
            ui::SegmentedControl::new(
                vec![
                    common::t("side-left").into(),
                    common::t("side-right").into(),
                ],
                usize::from(current.side == Side::Right),
            )
            .on_select(move |index: usize| {
                draft.write().side = if index == 1 { Side::Right } else { Side::Left };
            })
        });
        let strokes = (modality == Modality::Swimming).then(|| {
            let options = vec![
                common::t("stroke-freestyle").into(),
                common::t("stroke-backstroke").into(),
                common::t("stroke-breaststroke").into(),
                common::t("stroke-butterfly").into(),
            ];
            let at = match current.stroke {
                Stroke::Backstroke => 1,
                Stroke::Breaststroke => 2,
                Stroke::Butterfly => 3,
                _ => 0,
            };
            ui::SegmentedControl::new(options, at).on_select(move |index: usize| {
                draft.write().stroke = match index {
                    1 => Stroke::Backstroke,
                    2 => Stroke::Breaststroke,
                    3 => Stroke::Butterfly,
                    _ => Stroke::Freestyle,
                };
            })
        });
        let effort = strength.then(|| {
            let question = effort_question(scale);
            rect()
                .width(Size::fill())
                .spacing(ui::Space::SM)
                .child(ui::Text::new(question.clone()).role(ui::TextRole::BodyStrong))
                .child(
                    ui::ScaleSelector::new(
                        question,
                        effort_options(scale).into_iter().map(Into::into).collect(),
                    )
                    .selected(current.effort)
                    .on_select(move |index: usize| {
                        let now = draft.read().effort;
                        draft.write().effort = if now == Some(index) {
                            None
                        } else {
                            Some(index)
                        };
                    }),
                )
                .child(
                    ui::Text::new(effort_meaning(scale, current.effort))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
        });
        let load_help = strength.then(|| {
            let equipment = match &detail {
                Read::Ready(detail) => detail
                    .definition
                    .as_ref()
                    .map_or(EquipmentSet::EMPTY, |definition| definition.equipment),
                Read::Empty(_) | Read::Failed(_) => EquipmentSet::EMPTY,
            };
            LoadHelp::new(
                LoadKind::of(modality, equipment),
                units,
                current.load,
                move |load: Mass| draft.write().load = Some(load),
            )
        });
        // What few sets need stays folded, each option saying what it is.
        let more = strength.then(|| {
            let shown = options() || one_side() || grouped();
            let mut group = ui::ListGroup::new().row(
                ui::ListRow::new(common::t("live-one-side"))
                    .subtitle(common::t("live-one-side-detail"))
                    .trailing(ui::Trailing::Switch(one_side()))
                    .on_press(move || {
                        one_side.toggle();
                        draft.write().side = if one_side() { Side::Left } else { Side::Both };
                    }),
            );
            if total > 1 {
                group = group.row(
                    ui::ListRow::new(common::t("live-superset"))
                        .subtitle(common::t("live-superset-detail"))
                        .trailing(ui::Trailing::Switch(grouped()))
                        .on_press(move || grouped.toggle()),
                );
            }
            rect()
                .width(Size::fill())
                .spacing(ui::Space::SM)
                .maybe_child((!shown).then(|| {
                    ui::Button::ghost(common::t("live-more-options"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::ChevronDown)
                        .expanded()
                        .on_press(move || options.set(true))
                }))
                .maybe_child(shown.then_some(group))
        });

        // Log, save an edit, or delete it.
        let log_shell = shell.clone();
        let log = move || {
            let draft_now = *draft.read();
            let set = record(
                exercise,
                modality,
                &draft_now,
                scale,
                grouped().then_some(group_number),
            );
            let training = log_shell.core().training();
            let result = match editing() {
                Some(set_id) => training.update_set(set_id, &set).map(|()| set_id),
                None => training.log_set(session, &set, item_id),
            };
            match result {
                Ok(_) => {
                    log_shell.haptic(Haptic::Success);
                    // One side after the other: the first one goes straight
                    // to the second, without a rest.
                    let first_side = editing().is_none() && draft_now.side == Side::Left;
                    if editing().is_none() && !first_side {
                        start_rest(&log_shell, clock, rest_target);
                    }
                    if editing().is_none() && one_side() {
                        draft.write().side = if first_side { Side::Right } else { Side::Left };
                    }
                    editing.set(None);
                    extra.set(false);
                    nav.write().unplan(exercise);
                }
                Err(err) => {
                    log::warn!("cannot log the set: {err}");
                    log_shell.haptic(Haptic::Warning);
                    common::toast(crate::messages::error_text(&err.user_error()));
                }
            }
        };
        let delete_shell = shell;
        let finished = self
            .planned
            .as_ref()
            .is_some_and(|planned| planned.progress() == ItemProgress::Finished);
        let actions = match editing() {
            Some(set_id) => rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::SM)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Button::destructive(common::t("live-delete-set"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .icon(IconName::Trash)
                            .on_press(move || {
                                match delete_shell.core().training().delete_set(set_id) {
                                    Ok(()) => delete_shell.haptic(Haptic::Success),
                                    Err(err) => log::warn!("cannot delete the set: {err}"),
                                }
                                editing.set(None);
                            }),
                    ),
                )
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Button::primary(common::t("live-save-set"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .icon(IconName::Check)
                            .on_press(log),
                    ),
                )
                .into_element(),
            // The planned sets are done: go on, or do another one.
            None if finished && !extra() && index + 1 < total => rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::SM)
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Button::secondary(common::t("live-another-set"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(move || extra.set(true)),
                    ),
                )
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Button::primary(common::t("live-next"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .icon(IconName::ChevronRight)
                            .on_press(move || selected.set(index + 1)),
                    ),
                )
                .into_element(),
            None => ui::Button::primary(common::t("live-set-done"))
                .size(ui::ButtonSize::Large)
                .expanded()
                .icon(IconName::Check)
                .on_press(log)
                .into_element(),
        };
        let entry_card = ui::Card::new()
            .width(Size::fill())
            .child(entry)
            .maybe_child(load_help)
            .maybe_child(strokes)
            .maybe_child(side_control)
            .maybe_child(effort)
            .maybe_child(more);
        let steps = rect()
            .width(Size::fill())
            .horizontal()
            .spacing(ui::Space::SM)
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .child(
                ui::IconButton::new(IconName::ChevronLeft, common::t("live-previous"))
                    .enabled(index > 0)
                    .on_press(move || selected.set(index.saturating_sub(1))),
            )
            .child(
                rect().width(Size::flex(1.)).child(
                    ui::Button::ghost(common::t("live-add-exercise"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Plus)
                        .expanded()
                        .on_press(move || {
                            nav.write()
                                .push(Route::Library(LibraryPurpose::AddToSession(None)));
                        }),
                ),
            )
            .child(
                ui::IconButton::new(IconName::ChevronRight, common::t("live-next"))
                    .enabled(index + 1 < total)
                    .on_press(move || selected.set(index + 1)),
            );
        let resting = (clock.rest_until)().is_some();
        common::page_with(
            COLUMN,
            self.top.clone(),
            vec![
                heading.into_element(),
                entry_card.into_element(),
                table.into_element(),
                steps.into_element(),
            ],
        )
        .bottom(
            rect()
                .width(Size::fill())
                .spacing(ui::Space::MD)
                .maybe_child(resting.then_some(RestTimer))
                .child(actions),
        )
        .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_round_trips_on_both_scales() {
        for scale in [EffortScale::Rir, EffortScale::Rpe] {
            for index in 0..5 {
                let effort = effort_of(scale, index).expect("on the scale");
                assert_eq!(option_of(scale, effort), Some(index), "{scale:?} {index}");
            }
        }
    }

    #[test]
    fn the_draft_becomes_the_set_of_its_kind() {
        let exercise = ExerciseId::from(uuid::Uuid::from_u128(3));
        let draft = Draft {
            load: Mass::from_kg(24.0),
            reps: 10,
            effort: Some(2),
            side: Side::Left,
            ..Draft::default()
        };
        let set = record(
            exercise,
            Modality::Strength,
            &draft,
            EffortScale::Rir,
            Some(1),
        );
        assert_eq!(set.load, Mass::from_kg(24.0));
        assert_eq!(set.reps, Some(10));
        assert_eq!(set.side, Side::Left);
        assert_eq!(set.superset, Some(1));
        assert_eq!(set.effort, Rir::new(2).map(Effort::Rir));
        assert_eq!(draft_of(&set, EffortScale::Rir), draft);
        let swim = record(exercise, Modality::Swimming, &draft, EffortScale::Rir, None);
        assert_eq!(swim.distance, Some(Distance::from_meters(1_000)));
        assert_eq!(swim.stroke, Some(Stroke::Freestyle));
        assert_eq!(swim.load, None);
    }

    #[test]
    fn the_weight_steps_in_the_users_unit() {
        let kg = Units::default();
        assert_eq!(step_load(kg, None, true), Mass::from_kg(2.5));
        assert_eq!(step_load(kg, Mass::from_kg(2.5), false), None);
        assert_eq!(
            step_load(kg, Mass::from_kg(22.0), true),
            Mass::from_kg(25.0)
        );
    }
}
