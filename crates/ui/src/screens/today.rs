//! Hoy (M1) and its first day (E1): the week strip, the muscle week on the
//! body map, today's suggestion and the way into logging.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::Screen as Read;
use myos_app::insights::{Reply, SuggestionCard};
use myos_app::training::{HomeNotice, HomeView, MuscleLoad, RangeStatus, SessionCard, StarterView};
use myos_core::volume::DaySpan;
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, map_state, page_of};
use super::suggestion;
use super::today_focus;
use crate::context::{use_data, use_kept, use_nav, use_shell};
use crate::messages::MessageId as _;
use crate::nav::{Route, Sheet, Tab};
use crate::platform::Haptic;
use myos_app::plan::{ReducedWeek, TodayFocus};
use myos_core::routine::Weekdays;

/// Text scale above which side-by-side card content stacks.
pub const LARGE_TEXT: f32 = 1.3;

/// Whether text is shown above [`LARGE_TEXT`].
#[must_use]
pub fn large_text() -> bool {
    ui::use_environment().clamped_text_scale() > LARGE_TEXT
}

/// What Hoy's main button starts when the plan leads.
#[derive(Clone)]
enum FocusStart {
    /// The next calibration test.
    Test(myos_core::exercise::ExerciseId),
    /// A routine day, with its chip when the button names it.
    Day(
        myos_core::routine::RoutineVersionId,
        myos_core::routine::RoutineDayId,
        Option<String>,
    ),
}

/// The Hoy tab root.
#[derive(Clone, PartialEq)]
pub struct Today;

/// Muscles the legend lists: the most notable first (excess, deficits,
/// then the most trained), at most four.
#[must_use]
pub fn notable(muscles: &[MuscleLoad]) -> Vec<MuscleLoad> {
    let rank = |load: &MuscleLoad| match load.status {
        RangeStatus::Above => 0,
        RangeStatus::Below => 1,
        RangeStatus::Within => 2,
        RangeStatus::NoRange => 3,
    };
    let mut trained: Vec<MuscleLoad> = muscles
        .iter()
        .filter(|load| load.volume > 0.0 || load.status == RangeStatus::Below)
        .cloned()
        .collect();
    trained.sort_by(|a, b| rank(a).cmp(&rank(b)).then(b.volume.total_cmp(&a.volume)));
    trained.truncate(4);
    trained
}

/// Part of the week's range minimums reached: counted sets up to each
/// minimum over the sum of the minimums.
#[must_use]
pub fn goal_progress(muscles: &[MuscleLoad]) -> Option<(f64, f64)> {
    let (done, wanted) = muscles
        .iter()
        .filter_map(|load| load.range.map(|(min, _, _)| (load.volume.min(min), min)))
        .fold((0.0, 0.0), |(done, wanted), (part, min)| {
            (done + part, wanted + min)
        });
    (wanted > 0.0).then_some((done, wanted))
}

/// The week: trained days full, days the followed routine plans from today
/// on dashed (`planned`), the rest a dot.
pub fn week_strip(
    week: DaySpan,
    today: Date,
    sessions: &[SessionCard],
    planned: Weekdays,
) -> ui::WeekStrip {
    let mut days = Vec::new();
    let mut today_index = 0;
    let mut day = week.first();
    for index in 0..7 {
        let trained = sessions.iter().any(|session| session.day == day);
        if day == today {
            today_index = index;
        }
        let ahead = !trained && day >= today && planned.contains(day.weekday());
        let overline = crate::format::day_overline(day);
        days.push(ui::WeekDay {
            label: crate::format::weekday_initial(day).into(),
            state: if trained {
                ui::DayState::Done
            } else if ahead {
                ui::DayState::Planned
            } else {
                ui::DayState::Empty
            },
            description: if trained {
                t!("week-day-trained", day = overline)
            } else if ahead {
                t!("week-day-planned", day = overline)
            } else {
                t!("week-day-empty", day = overline)
            }
            .into(),
        });
        match day.tomorrow() {
            Ok(next) => day = next,
            Err(_) => break,
        }
    }
    ui::WeekStrip::new(days).today(today_index)
}

/// The legend beside (or under) the figures: the notable muscles with
/// their status, never cut. The status goes beside the name when the
/// widest row fits ("5 sets to go"), in its short form when only that fits
/// ("5 to go"), else under the name.
#[derive(Clone, PartialEq)]
struct Legend {
    muscles: Vec<MuscleLoad>,
    week_complete: bool,
}

impl Component for Legend {
    fn render(&self) -> impl IntoElement {
        let mut room = use_state(|| f32::MAX);
        let mut widest = use_state(|| (0_f32, 0_f32));
        let (full, short) = *widest.read();
        let layout = if full <= *room.read() {
            Layout::Beside(Status::Full)
        } else if short <= *room.read() {
            Layout::Beside(Status::Short)
        } else {
            Layout::Stacked
        };
        // The rows at their natural width, unseen, in a room wider than any
        // of them: the widest of each form says which one fits.
        let probe = |form: Status, set: fn((f32, f32), f32) -> (f32, f32)| {
            rect()
                .on_sized(move |e: Event<SizedEventData>| {
                    let now = *widest.peek();
                    widest.set_if_modified(set(now, e.area.width()));
                })
                .children(
                    self.muscles
                        .iter()
                        .map(|load| legend_row(load, self.week_complete, Layout::Natural(form))),
                )
        };
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .on_sized(move |e: Event<SizedEventData>| room.set_if_modified(e.area.width()))
            .child(
                rect()
                    .position(Position::new_absolute())
                    .width(Size::px(PROBE_ROOM))
                    .opacity(0.)
                    .child(probe(Status::Full, |(_, short), full| (full, short)))
                    .child(probe(Status::Short, |(full, _), short| (full, short))),
            )
            .children(
                self.muscles
                    .iter()
                    .map(|load| legend_row(load, self.week_complete, layout)),
            )
    }
}

/// Room the legend's probe measures its rows in: wider than any row.
const PROBE_ROOM: f32 = 2_000.;

/// How a legend row says what is left to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// "5 sets to go".
    Full,
    /// "5 to go".
    Short,
}

/// How a legend row places the status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// Beside the name, the row as wide as the legend.
    Beside(Status),
    /// Under the name.
    Stacked,
    /// Beside the name, the row as wide as its content (the probe).
    Natural(Status),
}

fn legend_row(load: &MuscleLoad, week_complete: bool, layout: Layout) -> Element {
    let palette = ui::use_theme().palette;
    let signal = common::signal(load.status, week_complete);
    let color = match signal {
        ui::Signal::Excess => palette.excess,
        ui::Signal::Deficit => palette.deficit,
        ui::Signal::Positive | ui::Signal::Neutral => palette.accent,
    };
    let form = match layout {
        Layout::Beside(form) | Layout::Natural(form) => form,
        Layout::Stacked => Status::Full,
    };
    let status = match (load.status, week_complete, form) {
        (RangeStatus::Below, false, Status::Full) => common::to_go(load),
        (RangeStatus::Below, false, Status::Short) => common::to_go_short(load),
        _ => common::status_text(load, true),
    };
    let tone = match signal {
        ui::Signal::Excess => ui::Tone::Excess,
        ui::Signal::Deficit => ui::Tone::Deficit,
        ui::Signal::Positive | ui::Signal::Neutral => ui::Tone::Primary,
    };
    let dot = rect()
        .width(Size::px(8.))
        .height(Size::px(8.))
        .corner_radius(4.)
        .background(color);
    let name = ui::Text::new(crate::format::muscle(load.muscle)).role(ui::TextRole::Detail);
    let status = ui::Text::new(status).role(ui::TextRole::Detail).tone(tone);
    match layout {
        Layout::Stacked => rect()
            .width(Size::fill())
            .horizontal()
            .spacing(ui::Space::SM)
            .content(Content::flex())
            .child(rect().padding((5., 0., 0., 0.)).child(dot))
            .child(rect().width(Size::flex(1.)).child(name).child(status))
            .into_element(),
        Layout::Natural(_) => rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(ui::Space::SM)
            .child(dot)
            .child(name)
            .child(status)
            .into_element(),
        Layout::Beside(_) => rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(ui::Space::SM)
            .child(dot)
            .child(rect().width(Size::flex(1.)).child(name.max_lines(1)))
            .child(status)
            .content(Content::flex())
            .into_element(),
    }
}

/// The "Tu semana muscular" card: both views, the goal ring and the legend.
fn week_card(home: &HomeView) -> Element {
    let mut nav = use_nav();
    let class = ui::use_width_class();
    let state = map_state(&home.muscles, home.week_complete);
    // Large text or a narrow phone: the legend goes under the figures.
    let stack = common::narrow() || large_text();
    let (figure_w, figure_h) = match class {
        ui::WidthClass::Compact => (78., 150.),
        ui::WidthClass::Medium => (110., 210.),
        ui::WidthClass::Expanded => (150., 288.),
    };
    let figure = |view: ui::BodyView| {
        ui::MuscleMap::new(view)
            .state(state)
            .width(Size::px(figure_w))
            .height(Size::px(figure_h))
            .on_region_press(move |hit: ui::MuscleHit| {
                if let Some(muscle) = common::muscle_of(hit.region) {
                    nav.write().push(Route::Muscle(muscle));
                }
            })
    };
    let progress = goal_progress(&home.muscles);
    let ring = progress.map(|(done, wanted)| {
        rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(ui::Space::MD)
            .child(
                ui::ProgressRing::new(
                    (done / wanted) as f32,
                    t!(
                        "week-goal-summary",
                        done = crate::format::sets(done),
                        wanted = crate::format::sets(wanted)
                    ),
                )
                .center(crate::format::percent(done / wanted)),
            )
            .child(
                rect()
                    .child(
                        ui::Text::new(common::t("week-goal"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted),
                    )
                    .child(
                        ui::Text::new(t!(
                            "week-goal-sets",
                            done = crate::format::sets(done.floor()),
                            wanted = crate::format::sets(wanted.ceil())
                        ))
                        .role(ui::TextRole::BodyStrong),
                    ),
            )
            .into_element()
    });
    let legend = notable(&home.muscles);
    ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(common::t("week-title")).role(ui::TextRole::CardTitle))
        .child(
            ui::Text::new(common::t("week-subtitle"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .child(
            rect()
                .width(Size::fill())
                .spacing(ui::Space::LG)
                .maybe(!stack, |row| row.horizontal().content(Content::flex()))
                .child(
                    rect()
                        .horizontal()
                        .spacing(ui::Space::XS)
                        .child(figure(ui::BodyView::Front))
                        .child(figure(ui::BodyView::Back)),
                )
                .child(
                    rect()
                        .width(if stack { Size::fill() } else { Size::flex(1.) })
                        .spacing(ui::Space::SM)
                        .maybe_child(ring)
                        .child(Legend {
                            muscles: legend,
                            week_complete: home.week_complete,
                        })
                        .child(
                            ui::Button::plain(common::t("week-see-map"))
                                .size(ui::ButtonSize::Small)
                                .on_press(move || nav.write().select(Tab::Map)),
                        ),
                ),
        )
        .into_element()
}

/// Ask for the health store and import from it, off the UI thread.
pub(super) fn start_health_import(shell: &crate::context::Shell) {
    let core = shell.core().clone();
    common::in_background("myos-health-import", "health import failed", move || {
        core.health().connect().map(drop)
    });
}

/// The empty map card of the first day (E1).
#[derive(Clone, PartialEq)]
struct FirstDayCard;

impl Component for FirstDayCard {
    fn render(&self) -> impl IntoElement {
        first_day_card()
    }
}

fn first_day_card() -> Element {
    let shell = use_shell();
    let health = use_data(|core| core.health().availability());
    let import = matches!(health(), myos_app::health::HealthAvailability::Available);
    let state = ui::EmptyState::new(common::t("first-map-title"), common::t("first-map-body"))
        .art(ui::EmptyArt::Element(
            ui::MuscleMap::new(ui::BodyView::Front)
                .width(Size::px(90.))
                .height(Size::px(172.))
                .into_element(),
        ))
        .horizontal();
    let state = if import {
        state
            .action(
                common::t("first-map-import"),
                Some(IconName::Sync),
                move || start_health_import(&shell),
            )
            .note(common::t("first-map-import-note"))
    } else {
        state
    };
    ui::Card::new()
        .width(Size::fill())
        .child(state)
        .into_element()
}

/// A suggestion as Hoy and MD1 show it: will do, why, not now.
pub(super) fn suggestion_card(card: &SuggestionCard) -> Element {
    let shell = use_shell();
    let mut nav = use_nav();
    let id = card.id;
    let accept = shell.clone();
    let dismiss = shell;
    ui::SuggestionCard::new(suggestion::title(card), suggestion::body(card))
        .on_accept(
            move || match accept.core().insights().answer(id, Reply::Accept) {
                Ok(()) => accept.haptic(Haptic::Success),
                Err(err) => common::report(&accept, "answer failed", &err),
            },
        )
        .on_explain(move || nav.write().open(Sheet::Why(id)))
        .on_dismiss(move || {
            if let Err(err) = dismiss.core().insights().answer(id, Reply::Ignore(None)) {
                common::report(&dismiss, "answer failed", &err);
            }
        })
        .into_element()
}

/// The latest session, opening its detail.
fn last_session(card: &SessionCard) -> Element {
    let mut nav = use_nav();
    let (id, day) = (card.id, card.day);
    let names: Vec<String> = card
        .exercises
        .iter()
        .take(3)
        .filter_map(|exercise| exercise.name.clone())
        .collect();
    ui::Card::new()
        .width(Size::fill())
        .child(ui::Text::new(common::t("today-last-session")).role(ui::TextRole::CardTitle))
        .child(
            ui::ListRow::new(crate::format::relative_day_title(
                card.day,
                crate::context::today(),
            ))
            .subtitle(names.join(" \u{00b7} "))
            .value(t!("sets-count", count = i64::from(card.sets)))
            .leading(ui::Leading::Tile(IconName::Dumbbell, ui::Signal::Neutral))
            .trailing(ui::Trailing::Chevron)
            .on_press(move || nav.write().push(Route::Session(id, day))),
        )
        .into_element()
}

/// Start a session (or return to the one being logged).
pub fn start_session(shell: &crate::context::Shell, mut nav: State<Nav>) {
    let training = shell.core().training();
    let live = training.live_session().ok().flatten();
    if live.is_none()
        && let Err(err) = training.start_session()
    {
        common::report(shell, "cannot start a session", &err);
        return;
    }
    nav.write().push(Route::Live);
}

use crate::nav::Nav;

impl Component for Today {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let home = use_kept(|core| core.training().home());
        let suggestions = use_data(|core| core.insights().suggestions());
        let live = use_data(|core| core.training().live_session().ok().flatten());
        let starter = use_kept(|core| core.training().starter());
        let routines = use_kept(|core| core.training().routine_list());
        let focus = use_kept(|core| core.plan().today_focus());
        let diet = use_data(|core| {
            let today = core.today();
            core.diet().day_view(today)
        });
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let week = use_kept(|core| {
            let today = core.today();
            core.training().history(core.week_of(today))
        });
        let today = crate::context::today();
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let title = if wide {
            ui::LargeTitle::new(common::t("today-greeting"))
                .subtitle(crate::format::day_overline(today))
        } else {
            ui::LargeTitle::new(common::t("today-greeting"))
                .overline(crate::format::day_overline(today).to_uppercase())
        };
        let title_element = title.into_element();
        let day_load = super::day_load::day_load_card();
        let mut children = Vec::new();
        let mut action = None;
        match &*home.read() {
            Read::Ready(home) => {
                let sessions = match &*week.read() {
                    Read::Ready(sessions) => sessions.clone(),
                    Read::Empty(_) | Read::Failed(_) => Vec::new(),
                };
                let mut notices: Vec<Element> = home
                    .notices
                    .iter()
                    .filter(|notice| **notice != HomeNotice::NothingRecent)
                    .map(|notice| {
                        ui::Banner::new(
                            ui::Signal::Neutral,
                            IconName::Info,
                            common::t(notice.message_id()),
                        )
                        .into_element()
                    })
                    .collect();
                let first_day =
                    home.notices.contains(&HomeNotice::NothingRecent) && home.counted_sets == 0;
                let map_card = if first_day {
                    FirstDayCard.into_element()
                } else {
                    week_card(home)
                };
                let focus = match &*focus.read() {
                    Read::Ready(focus) => focus.clone(),
                    Read::Empty(_) | Read::Failed(_) => TodayFocus::Normal,
                };
                // A professional's routine is the one to follow: no
                // starter routine next to it.
                let starter_card = if first_day
                    && !matches!(focus, TodayFocus::Professional(_) | TodayFocus::Own(_))
                {
                    super::starter::starter_card(&starter.read())
                } else {
                    None
                };
                // What today asks for, then a new version of the starter
                // routine once nobody is training.
                notices.extend(day_load);
                if live().is_none() && !matches!(focus, TodayFocus::Professional(_)) {
                    notices.extend(super::starter::update_card(&starter.read()));
                }
                // Once saved, the first session follows the starter
                // routine's first day.
                let first_routine = match (&*starter.read(), first_day && live().is_none()) {
                    (Read::Ready(StarterView::Created(created)), true) => {
                        Some((created.version, created.content.clone()))
                    }
                    _ => None,
                };
                let suggestion = match &*suggestions.read() {
                    Read::Ready(cards) => cards.first().map(|card| {
                        let count = cards.len();
                        // Keyed: the next suggestion gets its own handlers.
                        rect()
                            .width(Size::fill())
                            .key(card.id.uuid().to_string())
                            .spacing(ui::Space::XS)
                            .child(suggestion_card(card))
                            // More than one waits: M6 lists them all.
                            .maybe_child((count > 1).then(|| {
                                rect().width(Size::fill()).center().child(
                                    ui::Button::plain(super::answer::count_text(count))
                                        .size(ui::ButtonSize::Small)
                                        .on_press(move || nav.write().push(Route::Missing)),
                                )
                            }))
                            .into_element()
                    }),
                    Read::Empty(_) | Read::Failed(_) => None,
                };
                // A routine being followed: the main action starts its next
                // day.
                let next_day = match (
                    &*routines.read(),
                    first_routine.is_none() && live().is_none(),
                ) {
                    (Read::Ready(view), true) => view.active.and_then(|active| {
                        let card = view.card(active.routine)?;
                        let day = card.days.get(active.next_day)?;
                        Some((
                            card.version,
                            day.id,
                            super::routines::day_chip(active.next_day, &day.name),
                        ))
                    }),
                    _ => None,
                };
                // What the main button starts when Hoy leads with the plan.
                let focused_start = match &focus {
                    TodayFocus::Calibration(week) => {
                        today_focus::next_test(week).map(FocusStart::Test)
                    }
                    TodayFocus::Reduced(week) => week
                        .day
                        .as_ref()
                        .map(|day| FocusStart::Day(day.version, day.day, None)),
                    TodayFocus::Professional(day) | TodayFocus::Own(day) => Some(FocusStart::Day(
                        day.version,
                        day.day,
                        Some(today_focus::day_heading(day)),
                    )),
                    TodayFocus::Normal => None,
                };
                let focused_start = if live().is_some() {
                    None
                } else {
                    focused_start
                };
                let label = if live().is_some() {
                    common::t("today-resume-session")
                } else if let Some(start) = &focused_start {
                    match start {
                        FocusStart::Test(_) => common::t("today-calibration-start"),
                        FocusStart::Day(_, _, Some(day)) => {
                            t!("routines-start-day", day = day.clone())
                        }
                        FocusStart::Day(_, _, None) => common::t("today-start-session"),
                    }
                } else if let Some((_, _, day)) = &next_day {
                    t!("routines-start-day", day = day.clone())
                } else if first_day {
                    common::t("today-first-session")
                } else {
                    common::t("today-start-session")
                };
                let start = shell.clone();
                let skip_shell_diet = shell.clone();
                let skip = shell;
                let cta = ui::Button::primary(label)
                    .size(if wide {
                        ui::ButtonSize::Medium
                    } else {
                        ui::ButtonSize::Large
                    })
                    .icon(IconName::Play)
                    .on_press(move || match (&focused_start, &first_routine, &next_day) {
                        (Some(FocusStart::Test(exercise)), _, _) => {
                            nav.write().push(Route::Calibration(*exercise));
                        }
                        (Some(FocusStart::Day(version, day, _)), _, _)
                        | (None, None, Some((version, day, _))) => {
                            super::routines::start_day(&start, nav, *version, *day);
                        }
                        (None, Some((version, content)), _) => {
                            super::starter::start_first_day(&start, nav, *version, content);
                        }
                        (None, None, None) => start_session(&start, nav),
                    });
                let log_past = rect()
                    .width(Size::fill())
                    .center()
                    .child(
                        ui::Button::plain(common::t("today-log-past"))
                            .size(ui::ButtonSize::Small)
                            .on_press(move || nav.write().open(Sheet::Register)),
                    )
                    .into_element();
                // Weekdays the followed routine plans: dashed on the strip.
                let planned = match &focus {
                    TodayFocus::Professional(day)
                    | TodayFocus::Own(day)
                    | TodayFocus::Reduced(ReducedWeek { day: Some(day), .. }) => day.planned,
                    TodayFocus::Calibration(_) | TodayFocus::Reduced(_) | TodayFocus::Normal => {
                        match &*routines.read() {
                            Read::Ready(view) => view.active_weekdays(),
                            Read::Empty(_) | Read::Failed(_) => Weekdays::default(),
                        }
                    }
                };
                let strip = week_strip(home.week, today, &sessions, planned);
                let skip_shell = skip;
                let skip_calibration = matches!(focus, TodayFocus::Calibration(_)).then(|| {
                    rect()
                        .width(Size::fill())
                        .center()
                        .child(
                            ui::Button::plain(common::t("today-calibration-skip"))
                                .size(ui::ButtonSize::Small)
                                .on_press(move || super::plan::skip_calibration(&skip_shell)),
                        )
                        .into_element()
                });
                let focus_element = match &focus {
                    TodayFocus::Calibration(week) => {
                        Some(today_focus::CalibrationFocus(week.clone()).into_element())
                    }
                    TodayFocus::Reduced(week) => {
                        Some(today_focus::ReducedFocus(week.clone()).into_element())
                    }
                    TodayFocus::Professional(day) => {
                        Some(today_focus::ProfessionalFocus(day.clone()).into_element())
                    }
                    TodayFocus::Own(day) => Some(today_focus::OwnFocus(day.clone()).into_element()),
                    TodayFocus::Normal => None,
                };
                // The plan's focus takes the map's place; a professional's
                // day keeps today's suggestion under it.
                let suggestion = match &focus {
                    TodayFocus::Calibration(_) | TodayFocus::Reduced(_) => None,
                    TodayFocus::Professional(_) | TodayFocus::Own(_) | TodayFocus::Normal => {
                        suggestion
                    }
                };
                let map_card = focus_element.unwrap_or(map_card);
                // The day's check-in (P5 carries its own in the focus).
                let check_in = (!first_day && !matches!(focus, TodayFocus::Reduced(_)))
                    .then(|| super::check_in::CheckInCard(true).into_element());
                if wide && first_day {
                    // DB9: the empty map at full height on the left; what
                    // the plan leads with (or the starter routine) and the
                    // first steps on the right.
                    let lead = if matches!(focus, TodayFocus::Normal) {
                        starter_card
                    } else {
                        Some(map_card)
                    };
                    children = vec![
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .cross_align(Alignment::Center)
                            .content(Content::flex())
                            .child(rect().width(Size::flex(1.)).child(title_element))
                            .child(cta)
                            .into_element(),
                    ];
                    children.extend(notices);
                    children.push(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .spacing(ui::Space::XL)
                            .child(
                                rect()
                                    .width(Size::flex(1.))
                                    .child(super::first_use::EmptyMapCard),
                            )
                            .child(
                                rect()
                                    .width(Size::flex(1.))
                                    .spacing(ui::Space::LG)
                                    .maybe_child(lead)
                                    .child(super::first_use::GettingStartedCard)
                                    .maybe_child(skip_calibration)
                                    .child(log_past),
                            )
                            .into_element(),
                    );
                    return page_of(common::GRID_WIDTH, children);
                }
                if wide {
                    // DB1: title and the main action on one row, the map on
                    // the left, the week and the suggestion on the right.
                    children = vec![
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .cross_align(Alignment::Center)
                            .content(Content::flex())
                            .child(rect().width(Size::flex(1.)).child(title_element))
                            .child(cta)
                            .into_element(),
                    ];
                    children.extend(notices);
                    children.push(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .spacing(ui::Space::XXL)
                            .child(
                                rect()
                                    .width(Size::flex(1.))
                                    .spacing(ui::Space::LG)
                                    .child(map_card)
                                    .maybe_child(starter_card)
                                    // DB1: today's eating under the map.
                                    .child(super::me::diet_card(
                                        &skip_shell_diet,
                                        &diet.read(),
                                        units(),
                                    )),
                            )
                            .child(
                                rect()
                                    .width(Size::flex(1.))
                                    .spacing(ui::Space::LG)
                                    .child(
                                        ui::Card::new()
                                            .width(Size::fill())
                                            .child(
                                                ui::Text::new(common::t("week-strip-title"))
                                                    .role(ui::TextRole::CardTitle),
                                            )
                                            .child(strip),
                                    )
                                    .maybe_child(suggestion)
                                    .maybe_child(check_in)
                                    .maybe_child(home.last_session.as_ref().map(last_session))
                                    .maybe_child(skip_calibration)
                                    .child(log_past),
                            )
                            .into_element(),
                    );
                    return page_of(common::GRID_WIDTH, children);
                }
                children.push(strip.into_element());
                children.extend(notices);
                children.push(map_card);
                children.extend(starter_card);
                children.extend(suggestion);
                children.extend(check_in);
                action = Some(cta.expanded());
                match skip_calibration {
                    Some(skip) => children.push(skip),
                    None => children.push(log_past),
                }
            }
            Read::Empty(empty) => children.push(
                ui::Card::new()
                    .child(ui::EmptyState::new(
                        common::t(empty.message_id()),
                        common::t("today-empty-body"),
                    ))
                    .into_element(),
            ),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        // The greeting and what to do next stay; the day scrolls between.
        common::page_with(common::PAGE_WIDTH, vec![title_element], children)
            .maybe_bottom(action)
            .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myos_core::muscle::Muscle;

    fn load(muscle: Muscle, volume: f64, status: RangeStatus) -> MuscleLoad {
        MuscleLoad {
            muscle,
            volume,
            estimated: 0.0,
            sides: (volume, volume),
            range: Some((10.0, 14.0, 18.0)),
            status,
        }
    }

    #[test]
    fn the_legend_leads_with_what_needs_attention() {
        let muscles = [
            load(Muscle::Chest, 14.0, RangeStatus::Within),
            load(Muscle::LowerBack, 20.0, RangeStatus::Above),
            load(Muscle::Hamstrings, 2.0, RangeStatus::Below),
            load(Muscle::Calves, 0.0, RangeStatus::NoRange),
        ];
        let shown: Vec<Muscle> = notable(&muscles).iter().map(|load| load.muscle).collect();
        assert_eq!(
            shown,
            [Muscle::LowerBack, Muscle::Hamstrings, Muscle::Chest]
        );
    }

    #[test]
    fn goal_progress_counts_each_muscle_up_to_its_minimum() {
        let muscles = [
            load(Muscle::Chest, 14.0, RangeStatus::Within),
            load(Muscle::Hamstrings, 2.0, RangeStatus::Below),
        ];
        assert_eq!(goal_progress(&muscles), Some((12.0, 20.0)));
    }
}
