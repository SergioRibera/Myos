//! The daily check-in ("¿Cómo amaneciste hoy?"): the card Hoy shows, the sheet
//! that asks for energy, mood, stress, soreness and sleep, and the earlier
//! days with what each one left for training.

use std::borrow::Cow;
use std::time::Duration;

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Date;
use myos_app::platform::NotificationPermission;
use myos_app::wellbeing::CheckInView;
use myos_app::{Action, Observable, PlatformError, Screen as Read};
use myos_core::wellbeing::{
    Capacity, CapacityReason, CheckInSource, DailyCheckIn, DayAvailability, Score,
};
use myos_uikit::{self as ui, IconName};

use super::common::{self, failed, nav_bar};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::nav::{Route, Section, Sheet};
use crate::platform::Haptic;

/// Days of earlier check-ins listed.
pub const HISTORY_DAYS: u16 = 30;

/// Longest night of sleep the sheet steps to (the check-in refuses more
/// than a day).
const MAX_SLEEP: Duration = Duration::from_secs(16 * 3600);
/// Step of the sleep stepper.
const SLEEP_STEP: Duration = Duration::from_secs(30 * 60);
/// Where the sleep stepper starts from nothing.
const SLEEP_START: Duration = Duration::from_secs(7 * 3600);

/// One rating of the check-in: its title and the words of each step, 1 to
/// 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rating {
    Energy,
    Mood,
    Stress,
    Soreness,
    SleepQuality,
}

impl Rating {
    const ALL: [Self; 5] = [
        Self::Energy,
        Self::SleepQuality,
        Self::Mood,
        Self::Stress,
        Self::Soreness,
    ];

    const fn title(self) -> &'static str {
        match self {
            Self::Energy => "check-in-energy",
            Self::Mood => "check-in-mood",
            Self::Stress => "check-in-stress",
            Self::Soreness => "check-in-soreness",
            Self::SleepQuality => "check-in-sleep-quality",
        }
    }

    const fn short(self) -> &'static str {
        match self {
            Self::Energy => "check-in-short-energy",
            Self::Mood => "check-in-short-mood",
            Self::Stress => "check-in-short-stress",
            Self::Soreness => "check-in-short-soreness",
            Self::SleepQuality => "check-in-short-sleep-quality",
        }
    }

    const fn steps(self) -> [&'static str; 5] {
        match self {
            Self::Energy => [
                "check-in-energy-1",
                "check-in-energy-2",
                "check-in-energy-3",
                "check-in-energy-4",
                "check-in-energy-5",
            ],
            Self::Mood => [
                "check-in-mood-1",
                "check-in-mood-2",
                "check-in-mood-3",
                "check-in-mood-4",
                "check-in-mood-5",
            ],
            Self::Stress => [
                "check-in-stress-1",
                "check-in-stress-2",
                "check-in-stress-3",
                "check-in-stress-4",
                "check-in-stress-5",
            ],
            Self::Soreness => [
                "check-in-soreness-1",
                "check-in-soreness-2",
                "check-in-soreness-3",
                "check-in-soreness-4",
                "check-in-soreness-5",
            ],
            Self::SleepQuality => [
                "check-in-sleep-quality-1",
                "check-in-sleep-quality-2",
                "check-in-sleep-quality-3",
                "check-in-sleep-quality-4",
                "check-in-sleep-quality-5",
            ],
        }
    }

    const fn get(self, check_in: &DailyCheckIn) -> Option<Score> {
        match self {
            Self::Energy => check_in.energy,
            Self::Mood => check_in.mood,
            Self::Stress => check_in.stress,
            Self::Soreness => check_in.soreness,
            Self::SleepQuality => check_in.sleep_quality,
        }
    }

    const fn set(self, check_in: &mut DailyCheckIn, score: Option<Score>) {
        match self {
            Self::Energy => check_in.energy = score,
            Self::Mood => check_in.mood = score,
            Self::Stress => check_in.stress = score,
            Self::Soreness => check_in.soreness = score,
            Self::SleepQuality => check_in.sleep_quality = score,
        }
    }
}

/// What a day's check-in leaves for training, in words.
const fn capacity_message(capacity: Capacity) -> &'static str {
    match capacity {
        Capacity::Usual => "check-in-capacity-usual",
        Capacity::Reduced => "check-in-capacity-reduced",
        Capacity::Low => "check-in-capacity-low",
    }
}

const fn capacity_signal(capacity: Capacity) -> ui::Signal {
    match capacity {
        Capacity::Usual => ui::Signal::Positive,
        Capacity::Reduced | Capacity::Low => ui::Signal::Neutral,
    }
}

const fn reason_message(reason: CapacityReason) -> &'static str {
    match reason {
        CapacityReason::LowEnergy => "check-in-reason-low-energy",
        CapacityReason::PoorSleep => "check-in-reason-poor-sleep",
        CapacityReason::ShortSleep => "check-in-reason-short-sleep",
        CapacityReason::HighStress => "check-in-reason-high-stress",
        CapacityReason::Soreness => "check-in-reason-soreness",
        CapacityReason::LowMood => "check-in-reason-low-mood",
        CapacityReason::CycleSymptoms => "check-in-reason-cycle",
    }
}

/// Hours and minutes of sleep (`7 h 30 min`).
fn sleep_text(sleep: Duration) -> String {
    crate::format::duration(sleep.as_secs())
}

/// One line of what was answered ("Energía 4 · Sueño 7 h · Estrés 2"),
/// at most `limit` answers.
#[must_use]
pub fn summary(check_in: &DailyCheckIn, limit: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    for rating in Rating::ALL {
        if let Some(score) = rating.get(check_in) {
            parts.push(t!(
                "check-in-part",
                name = common::t(rating.short()),
                score = i64::from(score.get())
            ));
        }
        if rating == Rating::Energy
            && let Some(sleep) = check_in.sleep
        {
            parts.push(t!("check-in-part-sleep", sleep = sleep_text(sleep)));
        }
    }
    if parts.is_empty() && check_in.note.is_some() {
        parts.push(common::t("check-in-note-only"));
    }
    parts.truncate(limit);
    parts.join(" \u{00b7} ")
}

/// Sleep that came from the health store and nothing else answered.
fn imported_sleep(check_in: &DailyCheckIn) -> bool {
    check_in.source == CheckInSource::Wearable && check_in.sleep.is_some()
}

/// The capacity pill of a day.
fn capacity_tag(availability: &DayAvailability) -> ui::Tag {
    common::tag(
        common::t(capacity_message(availability.capacity)),
        capacity_signal(availability.capacity),
    )
}

/// The check-in card of a day on Hoy (P5's too).
///
/// It asks when nothing is answered, else shows what was answered with
/// what it leaves for training; opens the sheet and, with `true`, offers
/// to be reminded of it and leads to the earlier days.
#[derive(Clone, PartialEq)]
pub struct CheckInCard(pub bool);

impl Component for CheckInCard {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let view = use_data(|core| core.wellbeing().check_in(core.today()));
        let today = crate::context::today();
        let history = self.0;
        let (body, answered, availability) = match &*view.read() {
            Read::Ready(CheckInView {
                check_in: Some(check_in),
                availability,
                ..
            }) if !check_in.is_empty() => {
                // A night from the health store alone answers nothing yet.
                let only_imported = imported_sleep(check_in)
                    && Rating::ALL.iter().all(|r| r.get(check_in).is_none());
                let text = if only_imported {
                    t!(
                        "check-in-imported-sleep",
                        sleep = check_in.sleep.map(sleep_text).unwrap_or_default()
                    )
                } else {
                    // Hoy keeps it short; the earlier days screen shows it all.
                    summary(check_in, if history { 3 } else { usize::MAX })
                };
                (text, !only_imported, availability.clone())
            }
            Read::Ready(_) | Read::Empty(_) => (common::t("check-in-body"), false, None),
            Read::Failed(error) => (crate::messages::error_text(error), false, None),
        };
        ui::Card::new()
            .outlined()
            .width(Size::fill())
            .child(
                rect()
                    .width(Size::fill())
                    .maybe(!super::today::large_text(), |row| {
                        row.horizontal()
                            .content(Content::flex())
                            .cross_align(Alignment::Center)
                    })
                    .spacing(ui::Space::MD)
                    .child(
                        rect()
                            .width(if super::today::large_text() {
                                Size::fill()
                            } else {
                                Size::flex(1.)
                            })
                            .spacing(ui::Space::XS)
                            .child(
                                ui::Text::new(common::t(if answered {
                                    "check-in-title-done"
                                } else {
                                    "check-in-title"
                                }))
                                .role(ui::TextRole::BodyStrong),
                            )
                            .child(
                                ui::Text::new(body)
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Muted),
                            )
                            .maybe_child(availability.as_ref().map(capacity_tag)),
                    )
                    .child(
                        ui::Button::secondary(common::t(if answered {
                            "check-in-change"
                        } else {
                            "check-in-tell"
                        }))
                        .size(ui::ButtonSize::Small)
                        .on_press(move || nav.write().open(Sheet::CheckIn(today))),
                    ),
            )
            .maybe_child((history && answered).then_some(ReminderOffer))
            .maybe_child(history.then(|| {
                ui::Button::plain(common::t("check-in-history-open"))
                    .size(ui::ButtonSize::Small)
                    .icon(IconName::Calendar)
                    .on_press(move || nav.write().push(Route::CheckIns))
            }))
            .into_element()
    }
}

/// Once the check-in is answered: whether to be reminded of it every
/// morning. The permission is asked only on yes; declined, it does not come
/// back. Nothing when there is nothing to offer.
#[derive(Clone, PartialEq)]
struct ReminderOffer;

impl Component for ReminderOffer {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let (accept, accepting) = use_observable(|| Observable::new(Action::Idle));
        let offered = use_data(|core| {
            core.reminders().offers_check_in().unwrap_or_else(|err| {
                log::warn!("cannot tell whether the check-in has a reminder: {err}");
                false
            })
        });
        let time = morning_time();
        let state = accepting.read().clone();
        if matches!(state, Action::Done) {
            return rect()
                .width(Size::fill())
                .spacing(ui::Space::XS)
                .child(
                    ui::Text::new(t!("check-in-offer-done", time = time))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
                .child(
                    ui::Button::plain(common::t("check-in-offer-time"))
                        .size(ui::ButtonSize::Small)
                        .on_press(move || {
                            nav.write().open_settings(Some(Section::Notifications));
                        }),
                )
                .into_element();
        }
        if !offered() {
            return rect().into_element();
        }
        let ask = shell.core().clone();
        let decline = shell;
        rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(
                ui::Text::new(t!("check-in-offer", time = time))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
            )
            .maybe_child(super::settings::action_error(&state))
            .child(
                rect()
                    .horizontal()
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Button::secondary(common::t("check-in-offer-accept"))
                            .size(ui::ButtonSize::Small)
                            .icon(IconName::Bell)
                            .loading(matches!(state, Action::Running))
                            .on_press(move || remind_check_in(&ask, &accept)),
                    )
                    .child(
                        ui::Button::plain(common::t("check-in-offer-decline"))
                            .size(ui::ButtonSize::Small)
                            .on_press(move || {
                                if let Err(err) = decline.core().reminders().decline_check_in() {
                                    common::report(&decline, "offer not declined", &err);
                                }
                            }),
                    ),
            )
            .into_element()
    }
}

/// The time the morning reminder starts with, as the user reads times.
pub(super) fn morning_time() -> String {
    crate::format::time_of_day(super::settings_general::minute_of(
        myos_app::reminders::MORNING_CHECK_IN,
    ))
}

/// Turn the morning reminder on, asking for the permission; refused is a
/// failure of `action`.
pub(super) fn remind_check_in(core: &crate::context::Core, action: &Observable<Action>) {
    core.perform(action, |app| match app.reminders().remind_check_in()? {
        NotificationPermission::Granted => Ok(()),
        NotificationPermission::NotDetermined | NotificationPermission::Denied => {
            Err(PlatformError::Denied {
                service: "notifications",
            }
            .into())
        }
        NotificationPermission::Unsupported => Err(PlatformError::Unavailable {
            service: "notifications",
        }
        .into()),
    });
}

/// Index on the scale of a stored rating.
fn index(score: Score) -> usize {
    usize::from(score.get() - 1)
}

/// The rating at `index` on the scale.
fn score(index: Option<usize>) -> Option<Score> {
    index
        .and_then(|index| u8::try_from(index + 1).ok())
        .and_then(Score::new)
}

/// The check-in sheet of a day: five ratings, the night's sleep and a
/// note; every answer optional. Imported sleep is named as such, the
/// day's capacity shows once answered, and a saved day can be cleared.
#[derive(Clone, PartialEq)]
pub struct CheckInSheet(pub Date);

impl Component for CheckInSheet {
    fn render(&self) -> impl IntoElement {
        let day = self.0;
        let shell = use_shell();
        let mut nav = use_nav();
        let view = use_data(move |core| core.wellbeing().check_in(day));
        let stored = view.read().data().and_then(|view| view.check_in.clone());
        let first = stored.clone();
        let mut ratings = use_state(move || {
            Rating::ALL.map(|rating| {
                first
                    .as_ref()
                    .and_then(|check_in| rating.get(check_in))
                    .map(index)
            })
        });
        let first = stored.clone();
        let mut sleep = use_state(move || first.as_ref().and_then(|check_in| check_in.sleep));
        let first = stored.clone();
        let note = use_state(move || {
            first
                .as_ref()
                .and_then(|check_in| check_in.note.clone())
                .unwrap_or_default()
        });
        let mut confirm = use_state(|| false);
        let note_long = note.read().chars().count() > DailyCheckIn::MAX_NOTE;
        let today = crate::context::today();
        let title = if day == today {
            common::t("check-in-title")
        } else {
            t!(
                "check-in-title-day",
                day = crate::format::relative_day(day, today)
            )
        };
        if let Read::Failed(error) = &*view.read() {
            return ui::Sheet::new()
                .title(title)
                .on_dismiss(move || nav.write().close())
                .child(failed(error, None))
                .into_element();
        }
        let save_shell = shell.clone();
        let save = move || {
            let read = view.read().data().and_then(|view| view.check_in.clone());
            let mut check_in = read.clone().unwrap_or_else(|| DailyCheckIn::new(day));
            let chosen = *ratings.read();
            for (rating, chosen) in Rating::ALL.into_iter().zip(chosen) {
                rating.set(&mut check_in, score(chosen));
            }
            let night = *sleep.read();
            // A night changed by hand makes the whole check-in the user's.
            if night != check_in.sleep || check_in.source != CheckInSource::Wearable {
                check_in.source = CheckInSource::Manual;
            }
            check_in.sleep = night;
            let text = note.read().trim().to_owned();
            check_in.note = (!text.is_empty()).then_some(text);
            let wellbeing = save_shell.core().wellbeing();
            let result = if check_in.is_empty() {
                if read.is_some() {
                    wellbeing.delete_check_in(day)
                } else {
                    Ok(())
                }
            } else {
                wellbeing.save_check_in(&check_in)
            };
            match result {
                Ok(()) => {
                    save_shell.haptic(Haptic::Success);
                    nav.write().close();
                }
                Err(err) => {
                    log::warn!("cannot save the check-in: {err}");
                    save_shell.haptic(Haptic::Warning);
                    common::toast(crate::messages::error_text(&err.user_error()));
                }
            }
        };
        let mut body = rect().width(Size::fill()).spacing(ui::Space::LG);
        if stored.as_ref().is_some_and(imported_sleep) {
            body = body.child(ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Sync,
                common::t("check-in-imported-note"),
            ));
        }
        for (at, rating) in Rating::ALL.into_iter().enumerate() {
            let options: Vec<Cow<'static, str>> = rating
                .steps()
                .iter()
                .map(|id| common::t(id).into())
                .collect();
            body = body
                .child(ui::Text::new(common::t(rating.title())).role(ui::TextRole::BodyStrong))
                .child(
                    ui::ScaleSelector::new(common::t(rating.title()), options)
                        .selected(ratings.read()[at])
                        .on_select(move |chosen: usize| {
                            // The same answer again clears it.
                            let mut write = ratings.write();
                            write[at] = (write[at] != Some(chosen)).then_some(chosen);
                        }),
                );
            if rating == Rating::Energy {
                let night = *sleep.read();
                body = body.child(
                    ui::NumberStepper::new(
                        common::t("check-in-sleep"),
                        night.map_or_else(|| common::t("check-in-sleep-none"), sleep_text),
                        String::new(),
                    )
                    .at_min(night.is_none())
                    .at_max(night.is_some_and(|night| night >= MAX_SLEEP))
                    .on_decrement(move || {
                        let night = *sleep.read();
                        // Below zero clears the night.
                        sleep.set(night.and_then(|night| night.checked_sub(SLEEP_STEP)));
                    })
                    .on_increment(move || {
                        let night = *sleep.read();
                        sleep.set(Some(
                            night.map_or(SLEEP_START, |night| (night + SLEEP_STEP).min(MAX_SLEEP)),
                        ));
                    }),
                );
            }
        }
        body = body.child(
            ui::TextField::new(note)
                .label(common::t("check-in-note"))
                .placeholder(common::t("check-in-note-hint"))
                .error(note_long.then(|| common::t("check-in-note-long"))),
        );
        let availability = view
            .read()
            .data()
            .and_then(|view| view.availability.clone());
        if let Some(availability) = availability.filter(|_| stored.is_some()) {
            let reasons: Vec<String> = availability
                .reasons
                .iter()
                .map(|reason| common::t(reason_message(*reason)))
                .collect();
            body = body.child(
                ui::Card::new()
                    .width(Size::fill())
                    .child(capacity_tag(&availability))
                    .maybe_child((!reasons.is_empty()).then(|| {
                        ui::Text::new(reasons.join(" \u{00b7} "))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted)
                    }))
                    .child(
                        ui::Text::new(common::t("check-in-capacity-note"))
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Subtle),
                    ),
            );
        }
        if stored.is_some() {
            body = body.child(
                ui::Button::ghost(common::t("check-in-clear"))
                    .size(ui::ButtonSize::Medium)
                    .icon(IconName::Trash)
                    .expanded()
                    .on_press(move || confirm.set(true)),
            );
        }
        if confirm() {
            let clear = shell;
            body = body.child(
                ui::Dialog::new(
                    common::t("check-in-clear-title"),
                    common::t("check-in-clear-body"),
                    common::t("check-in-clear"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Trash)
                .on_confirm(move || {
                    confirm.set(false);
                    match clear.core().wellbeing().delete_check_in(day) {
                        Ok(()) => {
                            clear.haptic(Haptic::Success);
                            nav.write().close();
                        }
                        Err(err) => {
                            log::warn!("cannot clear the check-in: {err}");
                            common::toast(crate::messages::error_text(&err.user_error()));
                        }
                    }
                })
                .cancel(common::t("action-cancel"), move || confirm.set(false)),
            );
        }
        ui::Sheet::new()
            .title(title)
            .subtitle(common::t("check-in-subtitle"))
            .detents(vec![ui::Detent::Expanded], 0)
            .on_dismiss(move || nav.write().close())
            .child(body)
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

/// Earlier check-ins: today's card, then the last
/// [`HISTORY_DAYS`] days with what each one left for training; a row
/// opens its sheet.
#[derive(Clone, PartialEq)]
pub struct CheckInsScreen;

impl Component for CheckInsScreen {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let history = use_data(|core| core.wellbeing().check_in_history(HISTORY_DAYS));
        let today = crate::context::today();
        let mut children = vec![
            ui::Text::new(common::t("check-in-history-subtitle"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
            CheckInCard(false).into_element(),
        ];
        match &*history.read() {
            Read::Ready(days) => {
                children.push(
                    ui::SectionHeader::new(t!(
                        "check-in-history-days",
                        count = i64::from(HISTORY_DAYS)
                    ))
                    .into_element(),
                );
                let rows = days.iter().map(|view| {
                    let day = view.day;
                    let check_in = view.check_in.as_ref();
                    let subtitle =
                        check_in.map_or_else(String::new, |check_in| summary(check_in, usize::MAX));
                    let mut row = ui::ListRow::new(crate::format::relative_day_title(day, today))
                        .subtitle(subtitle)
                        .leading(ui::Leading::Tile(
                            if check_in.is_some_and(imported_sleep) {
                                IconName::Sync
                            } else {
                                IconName::Calendar
                            },
                            ui::Signal::Neutral,
                        ))
                        .on_press(move || nav.write().open(Sheet::CheckIn(day)));
                    row = match &view.availability {
                        Some(availability) => row.trailing(ui::Trailing::Element(
                            capacity_tag(availability).into_element(),
                        )),
                        None => row.trailing(ui::Trailing::Chevron),
                    };
                    row.into_element()
                });
                children.push(
                    ui::Card::new()
                        .width(Size::fill())
                        .children(rows)
                        .into_element(),
                );
            }
            Read::Empty(_) => children.push(
                ui::Card::new()
                    .child(
                        ui::EmptyState::new(
                            common::t("check-in-history-empty-title"),
                            common::t("check-in-history-empty-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Calendar)),
                    )
                    .into_element(),
            ),
            Read::Failed(error) => children.push(failed(error, None)),
        }
        children.push(
            ui::Text::new(common::t("check-in-capacity-note"))
                .role(ui::TextRole::Caption)
                .tone(ui::Tone::Subtle)
                .into_element(),
        );
        let bar = nav_bar(common::t("check-in-history-title")).into_element();
        common::page_with(common::PAGE_WIDTH, vec![bar], children).into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_round_trip_through_the_scale() {
        for value in 1..=5 {
            let stored = Score::new(value);
            assert_eq!(score(stored.map(index)), stored);
        }
        assert_eq!(score(None), None);
    }

    #[test]
    fn sleep_only_from_the_health_store_counts_as_imported() {
        let day = Date::constant(2026, 11, 18);
        let mut check_in = DailyCheckIn::new(day);
        check_in.sleep = Some(SLEEP_START);
        assert!(!imported_sleep(&check_in));
        check_in.source = CheckInSource::Wearable;
        assert!(imported_sleep(&check_in));
    }
}
