//! General settings: Apariencia (A1), Idioma, Unidades (A2) and
//! Notificaciones (A3) with the reminder sheet.

use freya::prelude::*;
use istmo_i18n::t;
use jiff::civil::Weekday;
use myos_app::platform::NotificationPermission;
use myos_app::settings::{DeviceToggle, PanelDensity};
use myos_app::{Action, Observable};
use myos_core::profile::{
    DistanceUnit, EnergyUnit, LengthUnit, MassUnit, Preferences, SwimUnit, Theme,
};
use myos_core::reminder::{NotificationKind, Reminder, ReminderKind, Schedule};
use myos_store::ReminderId;
use myos_uikit::{self as ui, IconName, ThemeMode};

use super::common;
use super::settings::{Frame, framed, group, note};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::messages::MessageId as _;
use crate::nav::{Section, Sheet};
use crate::platform::Haptic;

/// Schedule the notifications again after a change of what may notify.
fn reschedule(shell: &crate::context::Shell) {
    if let Err(err) = shell.core().reminders().reschedule() {
        log::warn!("notifications not rescheduled: {err}");
    }
}

/// Save `change` applied to the stored preferences.
pub(crate) fn change_preferences(
    shell: &crate::context::Shell,
    change: impl FnOnce(&mut Preferences),
) {
    let settings = shell.core().settings();
    let Some(mut preferences) = settings.view().data().map(|view| view.preferences.clone()) else {
        common::toast(common::t("settings-save-failed"));
        return;
    };
    change(&mut preferences);
    match settings.set_preferences(&preferences) {
        Ok(()) => shell.haptic(Haptic::Selection),
        Err(err) => {
            log::warn!("cannot save the preferences: {err}");
            common::toast(crate::messages::error_text(&err.user_error()));
        }
    }
}

const fn theme_mode(theme: Theme) -> ThemeMode {
    match theme {
        Theme::System => ThemeMode::System,
        Theme::Light => ThemeMode::Light,
        Theme::Dark => ThemeMode::Dark,
    }
}

/// A1: theme cards, what the choice means, and the details (text size and
/// motion from the system, vibration on this device).
#[derive(Clone, PartialEq)]
pub struct AppearanceSection(pub Frame);

impl Component for AppearanceSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let preferences = use_data(|core| {
            core.settings()
                .view()
                .data()
                .map(|view| view.preferences.clone())
        });
        let haptics = use_data(|core| {
            core.settings()
                .toggle(DeviceToggle::Haptics)
                .unwrap_or(true)
        });
        let density = use_data(|core| core.settings().panel_density().unwrap_or_default());
        let panel = use_data(|core| core.settings().panel_mode().unwrap_or_default());
        let environment = ui::use_environment();
        let current = preferences
            .read()
            .as_ref()
            .map_or(Theme::System, |preferences| preferences.theme);
        let compact = ui::use_width_class() == ui::WidthClass::Compact;
        let card = |theme: Theme| {
            let shell = shell.clone();
            rect()
                .width(if compact {
                    Size::flex(1.)
                } else {
                    Size::auto()
                })
                .child(
                    ui::ThemeCard::new(theme_mode(theme))
                        .selected(current == theme)
                        .on_press(move || {
                            change_preferences(&shell, |preferences| preferences.theme = theme);
                        }),
                )
                .into_element()
        };
        let explain = match current {
            Theme::System => common::t("settings-theme-follows"),
            theme => t!(
                "settings-theme-fixed",
                theme = super::settings::theme_name(theme)
            ),
        };
        let mut children = vec![
            ui::SectionHeader::new(common::t("settings-theme").to_uppercase()).into_element(),
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(if compact {
                    ui::Space::SM
                } else {
                    ui::Space::LG
                })
                .child(card(Theme::System))
                .child(card(Theme::Light))
                .child(card(Theme::Dark))
                .into_element(),
            note(explain),
        ];
        let percent = crate::format::percent(f64::from(environment.text_scale));
        let panel_shell = shell.clone();
        let professional = panel() == myos_app::settings::PanelMode::Professional;
        let toggle_shell = shell;
        let haptics_on = haptics();
        // Desktop panels: only a mouse on a wide window draws them tighter.
        let desk = environment.pointer == ui::Pointer::Fine && !compact;
        let mut nav = use_nav();
        let density = density_name(density());
        // Only where the device vibrates.
        let vibration = toggle_shell.platform().can_vibrate().then(|| {
            ui::ListRow::new(common::t("settings-vibration"))
                .subtitle(common::t("settings-vibration-detail"))
                .trailing(ui::Trailing::Switch(haptics_on))
                .on_press(move || {
                    if let Err(err) = toggle_shell.set_haptics(!toggle_shell.haptics_on()) {
                        log::warn!("vibration not changed: {err}");
                        common::toast(crate::messages::error_text(&err.user_error()));
                    }
                })
        });
        let mut desk_rows = Vec::new();
        if desk {
            desk_rows.push(
                ui::ListRow::new(common::t("settings-density"))
                    .subtitle(common::t("settings-density-detail"))
                    .value(density)
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || nav.write().open(Sheet::Density)),
            );
            desk_rows.push(
                ui::ListRow::new(common::t("shortcuts-title"))
                    .subtitle(common::t("shortcuts-row-detail"))
                    .value(common::t("shortcuts-row-value"))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || nav.write().open(Sheet::Shortcuts)),
            );
        }
        children.extend(group(
            "settings-details",
            vec![
                ui::ListRow::new(common::t("settings-text-size"))
                    .subtitle(common::t("settings-from-system-detail"))
                    .value(t!("settings-from-system-value", value = percent)),
                ui::ListRow::new(common::t("settings-reduce-motion"))
                    .subtitle(common::t("settings-from-system-detail"))
                    .value(t!(
                        "settings-from-system-value",
                        value = common::t(if environment.reduced_motion {
                            "settings-on"
                        } else {
                            "settings-off"
                        })
                    )),
                // The sidebar's "Panel profesional" switch, also here.
                ui::ListRow::new(common::t("settings-panel-mode"))
                    .subtitle(common::t("settings-panel-mode-detail"))
                    .trailing(ui::Trailing::Switch(professional))
                    .on_press(move || {
                        let target = if professional {
                            myos_app::settings::PanelMode::Personal
                        } else {
                            myos_app::settings::PanelMode::Professional
                        };
                        if let Err(err) = panel_shell.core().settings().set_panel_mode(target) {
                            log::warn!("the panel mode was not changed: {err}");
                            common::toast(crate::messages::error_text(&err.user_error()));
                        }
                    }),
            ]
            .into_iter()
            .chain(vibration)
            .chain(desk_rows)
            .collect(),
        ));
        if desk {
            // DB7's line under the details.
            children.push(note(super::search::summary(environment.shortcut_keys)));
        }
        framed(self.0, Section::Appearance, children)
    }
}

/// The name of a panel density ("Cómoda").
fn density_name(density: PanelDensity) -> String {
    common::t(match density {
        PanelDensity::Comfortable => "settings-density-comfortable",
        PanelDensity::Compact => "settings-density-compact",
    })
}

/// DB7's "Densidad del panel": comfortable or compact rows on this device.
#[derive(Clone, PartialEq)]
pub struct DensitySheet;

impl Component for DensitySheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let current = use_data(|core| core.settings().panel_density().unwrap_or_default());
        let current = current();
        let option = |density: PanelDensity, detail: &str| {
            let shell = shell.clone();
            ui::ListRow::new(density_name(density))
                .subtitle(common::t(detail))
                .trailing(ui::Trailing::Check(current == density))
                .on_press(
                    move || match shell.core().settings().set_panel_density(density) {
                        Ok(()) => shell.haptic(Haptic::Selection),
                        Err(err) => {
                            log::warn!("the panel density was not changed: {err}");
                            common::toast(crate::messages::error_text(&err.user_error()));
                        }
                    },
                )
        };
        ui::Sheet::new()
            .title(common::t("settings-density"))
            .subtitle(common::t("settings-density-sheet-subtitle"))
            .on_dismiss(move || nav.write().close())
            .child(
                ui::ListGroup::new()
                    .row(option(
                        PanelDensity::Comfortable,
                        "settings-density-comfortable-detail",
                    ))
                    .row(option(
                        PanelDensity::Compact,
                        "settings-density-compact-detail",
                    )),
            )
            .into_element()
    }
}

/// Idioma: follow the system or choose one of the languages the app
/// speaks (synced in the preferences; catalog names follow it).
#[derive(Clone, PartialEq)]
pub struct LanguageSection(pub Frame);

impl Component for LanguageSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let chosen = use_data(|core| {
            core.settings()
                .view()
                .data()
                .and_then(|view| view.preferences.locale.clone())
        });
        let chosen = chosen.read().clone();
        let week_start = use_data(|core| {
            core.settings()
                .view()
                .data()
                .and_then(|view| view.preferences.week_start)
        });
        let languages = crate::catalog().languages();
        let mut rows = vec![{
            let shell = shell.clone();
            ui::ListRow::new(common::t("settings-language-system"))
                .subtitle(common::t("settings-language-system-detail"))
                .trailing(ui::Trailing::Check(chosen.is_none()))
                .on_press(move || choose_language(&shell, None))
        }];
        for language in languages {
            let tag = language.primary().to_owned();
            let on = chosen
                .as_deref()
                .is_some_and(|chosen| chosen.split('-').next() == Some(tag.as_str()));
            let shell = shell.clone();
            rows.push(
                ui::ListRow::new(super::settings::language_name(&tag))
                    .trailing(ui::Trailing::Check(on))
                    .on_press(move || choose_language(&shell, Some(tag.clone()))),
            );
        }
        let mut children = group("settings-language-choose", rows);
        children.push(note(common::t("settings-language-note")));
        children.extend(week_start_rows(&shell, *week_start.read()));
        framed(self.0, Section::Language, children)
    }
}

/// "Primer día de la semana": the region's (named), or Monday, Sunday or
/// Saturday (the first days in use around the world), synced.
fn week_start_rows(shell: &crate::context::Shell, chosen: Option<Weekday>) -> Vec<Element> {
    let region = crate::format::region_week_start();
    let name = |day: Weekday| crate::format::capitalized(&crate::format::weekday_long(day));
    let mut rows = vec![{
        let shell = shell.clone();
        ui::ListRow::new(common::t("settings-week-start-region"))
            .subtitle(name(region))
            .trailing(ui::Trailing::Check(chosen.is_none()))
            .on_press(move || {
                change_preferences(&shell, |preferences| preferences.week_start = None);
            })
    }];
    for day in [Weekday::Monday, Weekday::Sunday, Weekday::Saturday] {
        let shell = shell.clone();
        rows.push(
            ui::ListRow::new(name(day))
                .trailing(ui::Trailing::Check(chosen == Some(day)))
                .on_press(move || {
                    change_preferences(&shell, |preferences| preferences.week_start = Some(day));
                }),
        );
    }
    let mut children = group("settings-week-start", rows);
    children.push(note(common::t("settings-week-start-note")));
    children
}

/// Keep the language choice and switch the interface to it.
fn choose_language(shell: &crate::context::Shell, language: Option<String>) {
    let parsed = language
        .as_deref()
        .and_then(|tag| tag.parse::<istmo_i18n::Language>().ok());
    change_preferences(shell, |preferences| preferences.locale = language);
    istmo_i18n::I18n::global().set_language(parsed);
}

/// A2: weight, distance, body measurements, energy and swimming units,
/// each a two-way segmented control.
#[derive(Clone, PartialEq)]
pub struct UnitsSection(pub Frame);

/// One unit row: its label and the two choices.
fn unit_row(
    label: String,
    options: [String; 2],
    selected: usize,
    pick: impl FnMut(usize) + 'static,
) -> Element {
    let stack = super::today::large_text();
    // Narrow phones: the names keep their room, the choices give it.
    let choices = if stack {
        Size::fill()
    } else if common::narrow() {
        Size::px(150.)
    } else {
        Size::px(180.)
    };
    rect()
        .width(Size::fill())
        .spacing(ui::Space::MD)
        .maybe(!stack, |row| {
            row.horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
        })
        .child(
            rect()
                .width(if stack { Size::fill() } else { Size::flex(1.) })
                .child(ui::Text::new(label).role(ui::TextRole::BodyStrong)),
        )
        .child(
            rect().width(choices).child(
                ui::SegmentedControl::new(options.into_iter().map(Into::into).collect(), selected)
                    .on_select(pick),
            ),
        )
        .into_element()
}

impl Component for UnitsSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let preferences = use_data(|core| {
            core.settings()
                .view()
                .data()
                .map(|view| view.preferences.clone())
        });
        let Some(current) = preferences.read().clone() else {
            return framed(
                self.0,
                Section::Units,
                vec![note(common::t("settings-unreadable"))],
            );
        };
        let stacked = ui::use_environment().text_scale > 1.3;
        let row = |label: &str,
                   options: [&str; 2],
                   selected: usize,
                   apply: fn(&mut Preferences, usize)| {
            let shell = shell.clone();
            let label = common::t(label);
            let options = options.map(common::t);
            let pick = move |index: usize| {
                change_preferences(&shell, |preferences| apply(preferences, index));
            };
            if stacked {
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::SM)
                    .child(ui::Text::new(label).role(ui::TextRole::BodyStrong))
                    .child(
                        ui::SegmentedControl::new(
                            options.into_iter().map(Into::into).collect(),
                            selected,
                        )
                        .on_select(pick),
                    )
                    .into_element()
            } else {
                unit_row(label, options, selected, pick)
            }
        };
        let children = vec![
            row(
                "settings-unit-weight",
                ["settings-unit-kg", "settings-unit-lb"],
                usize::from(current.mass_unit == MassUnit::Pound),
                |preferences, index| {
                    preferences.mass_unit = if index == 0 {
                        MassUnit::Kilogram
                    } else {
                        MassUnit::Pound
                    };
                },
            ),
            row(
                "settings-unit-distance",
                ["settings-unit-km", "settings-unit-mi"],
                usize::from(current.distance_unit == DistanceUnit::Mile),
                |preferences, index| {
                    preferences.distance_unit = if index == 0 {
                        DistanceUnit::Kilometer
                    } else {
                        DistanceUnit::Mile
                    };
                },
            ),
            row(
                "settings-unit-length",
                ["settings-unit-cm", "settings-unit-in"],
                usize::from(current.length_unit == LengthUnit::Inch),
                |preferences, index| {
                    preferences.length_unit = if index == 0 {
                        LengthUnit::Centimeter
                    } else {
                        LengthUnit::Inch
                    };
                },
            ),
            row(
                "settings-unit-energy",
                ["settings-unit-kcal", "settings-unit-kj"],
                usize::from(current.energy_unit == EnergyUnit::Kilojoule),
                |preferences, index| {
                    preferences.energy_unit = if index == 0 {
                        EnergyUnit::Kilocalorie
                    } else {
                        EnergyUnit::Kilojoule
                    };
                },
            ),
            row(
                "settings-unit-swim",
                ["settings-unit-m", "settings-unit-yd"],
                usize::from(current.swim_unit == SwimUnit::Yard),
                |preferences, index| {
                    preferences.swim_unit = if index == 0 {
                        SwimUnit::Meter
                    } else {
                        SwimUnit::Yard
                    };
                },
            ),
            row(
                "settings-unit-effort",
                ["settings-unit-rir", "settings-unit-rpe"],
                usize::from(current.effort_scale == myos_core::profile::EffortScale::Rpe),
                |preferences, index| {
                    preferences.effort_scale = if index == 0 {
                        myos_core::profile::EffortScale::Rir
                    } else {
                        myos_core::profile::EffortScale::Rpe
                    };
                },
            ),
            note(common::t("settings-units-note")),
        ];
        framed(self.0, Section::Units, children)
    }
}

/// Reminder kinds offered, in order (the period one only while the cycle
/// is tracked).
const KINDS: [ReminderKind; 5] = [
    ReminderKind::Workout,
    ReminderKind::CheckIn,
    ReminderKind::Meals,
    ReminderKind::WeighIn,
    ReminderKind::PeriodSoon,
];

/// The name of a reminder kind.
#[must_use]
pub fn kind_name(kind: ReminderKind) -> String {
    common::t(match kind {
        ReminderKind::Workout => "settings-reminder-workout",
        ReminderKind::CheckIn => "settings-reminder-check-in",
        ReminderKind::Meals => "settings-reminder-meals",
        ReminderKind::WeighIn => "settings-reminder-weigh-in",
        ReminderKind::PeriodSoon => "settings-reminder-period",
    })
}

/// The short name of a weekday (`lun`).
fn weekday_short(day: Weekday) -> String {
    let date = jiff::civil::date(2026, 11, 16)
        .checked_add(jiff::Span::new().days(i64::from(day.to_monday_zero_offset())))
        .unwrap_or_else(|_| jiff::civil::date(2026, 11, 16));
    crate::format::weekday_short(date)
}

pub(super) fn minute_of(time: jiff::civil::Time) -> u16 {
    u16::try_from(time.hour()).unwrap_or(0) * 60 + u16::try_from(time.minute()).unwrap_or(0)
}

/// When a reminder fires, in words (`Mar, Jue, Sáb · 18:30`).
#[must_use]
pub fn schedule_text(schedule: &Schedule) -> String {
    match schedule {
        Schedule::Daily(at) => t!(
            "settings-schedule-daily",
            time = crate::format::time_of_day(minute_of(*at))
        ),
        Schedule::Weekly { days, at } => t!(
            "settings-schedule-weekly",
            days = crate::format::user_week_days()
                .iter()
                .filter(|day| days.contains(day))
                .map(|day| weekday_short(*day))
                .collect::<Vec<_>>()
                .join(", "),
            time = crate::format::time_of_day(minute_of(*at))
        ),
        Schedule::BeforePeriod { days: 0, at } => t!(
            "settings-schedule-before-period-zero",
            time = crate::format::time_of_day(minute_of(*at))
        ),
        Schedule::BeforePeriod { days, at } => t!(
            "settings-schedule-before-period",
            count = i64::from(*days),
            time = crate::format::time_of_day(minute_of(*at))
        ),
    }
}

/// A3: the permission in each of its states, the reminders with their
/// schedule, add one, and the rest-timer alarm of this device.
#[derive(Clone, PartialEq)]
pub struct NotificationsSection(pub Frame);

impl Component for NotificationsSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let (action, progress) = use_observable(|| Observable::new(Action::Idle));
        let suggest = action.clone();
        let view = use_data(move |core| {
            let _asked = progress.read().clone();
            core.reminders().view()
        });
        let rest_alarm = use_data(|core| {
            core.settings()
                .toggle(DeviceToggle::RestAlarm)
                .unwrap_or(true)
        });
        let feeling_on = use_data(|core| {
            core.settings()
                .toggle(DeviceToggle::FeelingReminder)
                .unwrap_or(true)
        });
        let permission = use_data(move |core| {
            let _asked = progress.read().clone();
            core.reminders().permission()
        });
        let permission = permission();
        let mut children: Vec<Element> = Vec::new();
        let ask_core = shell.core().clone();
        match permission {
            NotificationPermission::Granted => children.push(
                ui::Banner::new(
                    ui::Signal::Positive,
                    IconName::Check,
                    common::t(permission.message_id()),
                )
                .into_element(),
            ),
            NotificationPermission::NotDetermined => children.push(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        ui::EmptyState::new(
                            common::t("settings-notifications-ask-title"),
                            common::t(permission.message_id()),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Bell))
                        .action(
                            common::t("settings-notifications-allow"),
                            Some(IconName::Bell),
                            move || {
                                ask_core.perform(&action, |app| {
                                    app.reminders().request_permission().map(|_| ())
                                });
                            },
                        ),
                    )
                    .into_element(),
            ),
            NotificationPermission::Denied | NotificationPermission::Unsupported => children.push(
                ui::Banner::new(
                    ui::Signal::Excess,
                    IconName::Alert,
                    common::t(permission.message_id()),
                )
                .into_element(),
            ),
        }
        if let Some(error) = super::settings::action_error(&progress.read()) {
            children.push(error);
        }
        let female = shell
            .core()
            .wellbeing()
            .cycle_unavailable()
            .is_ok_and(|unavailable| unavailable.is_none());
        let reminders = match &*view.read() {
            myos_app::Screen::Ready(view) => view.reminders.clone(),
            myos_app::Screen::Empty(_) => Vec::new(),
            myos_app::Screen::Failed(error) => {
                children.push(common::failed(error, None));
                Vec::new()
            }
        };
        // The morning check-in is offered until there is one.
        let suggested = (!reminders
            .iter()
            .any(|(_, reminder)| reminder.kind == ReminderKind::CheckIn))
        .then(|| {
            let core = shell.core().clone();
            ui::ListRow::new(kind_name(ReminderKind::CheckIn))
                .subtitle(t!(
                    "settings-reminder-suggested",
                    schedule =
                        schedule_text(&Schedule::Daily(myos_app::reminders::MORNING_CHECK_IN))
                ))
                .trailing(ui::Trailing::Switch(false))
                .on_press(move || super::check_in::remind_check_in(&core, &suggest))
        });
        let mut rows: Vec<ui::ListRow> = reminders
            .into_iter()
            .filter(|(_, reminder)| reminder.kind != ReminderKind::PeriodSoon || female)
            .map(|(id, reminder)| {
                let toggle = shell.clone();
                let on = reminder.enabled;
                ui::ListRow::new(kind_name(reminder.kind))
                    .subtitle(if on {
                        schedule_text(&reminder.schedule)
                    } else {
                        t!(
                            "settings-reminder-paused",
                            schedule = schedule_text(&reminder.schedule)
                        )
                    })
                    .trailing(ui::Trailing::Element(
                        rect()
                            .horizontal()
                            .cross_align(Alignment::Center)
                            .spacing(ui::Space::SM)
                            .child(
                                ui::IconButton::new(
                                    IconName::Edit,
                                    common::t("settings-reminder-edit"),
                                )
                                .on_press(move || nav.write().open(Sheet::Reminder(Some(id)))),
                            )
                            .child(ui::Switch::new(on).on_toggle(move || {
                                let reminders = toggle.core().reminders();
                                let Some(mut changed) = reminders.view().data().and_then(|view| {
                                    view.reminders
                                        .iter()
                                        .find(|(found, _)| *found == id)
                                        .map(|(_, reminder)| reminder.clone())
                                }) else {
                                    return;
                                };
                                changed.enabled = !changed.enabled;
                                match reminders.update(id, &changed) {
                                    Ok(()) => toggle.haptic(Haptic::Selection),
                                    Err(err) => {
                                        log::warn!("reminder not changed: {err}");
                                        common::toast(crate::messages::error_text(
                                            &err.user_error(),
                                        ));
                                    }
                                }
                            }))
                            .into_element(),
                    ))
            })
            .collect();
        rows.extend(suggested);
        let feeling_shell = shell.clone();
        rows.push(
            ui::ListRow::new(common::t("settings-reminder-feeling"))
                .subtitle(common::t("settings-reminder-feeling-detail"))
                .trailing(ui::Trailing::Switch(feeling_on()))
                .on_press(move || {
                    let settings = feeling_shell.core().settings();
                    match settings.set_toggle(DeviceToggle::FeelingReminder, !feeling_on()) {
                        Ok(()) => {
                            feeling_shell.haptic(Haptic::Selection);
                            reschedule(&feeling_shell);
                        }
                        Err(err) => {
                            log::warn!("session question not changed: {err}");
                            common::toast(crate::messages::error_text(&err.user_error()));
                        }
                    }
                }),
        );
        rows.push(
            ui::ListRow::new(common::t("settings-reminder-add"))
                .leading(ui::Leading::Icon(IconName::Plus))
                .trailing(ui::Trailing::Chevron)
                .on_press(move || nav.write().open(Sheet::Reminder(None))),
        );
        children.extend(group("settings-reminders", rows));
        if permission != NotificationPermission::Granted {
            children.push(note(common::t("settings-reminders-need-permission")));
        }
        // The weekly notices: synced with the preferences, scheduled on this
        // device with the reminders.
        let preferences = use_data(|core| {
            core.settings()
                .view()
                .data()
                .map(|view| view.preferences.clone())
        });
        let current = preferences.read().clone().unwrap_or_default();
        // On the first and last days of the user's week.
        let [suggestions_at, summary_at] = myos_app::reminders::weekly_notices(
            shell
                .core()
                .week_start()
                .unwrap_or(jiff::civil::Weekday::Monday),
        );
        let when = |(day, hour): (Weekday, i8)| {
            t!(
                "settings-weekly-when",
                day = crate::format::capitalized(&crate::format::weekday_long(day)),
                time = crate::format::time_of_day(u16::try_from(hour).unwrap_or(0) * 60)
            )
        };
        let notice = |kind: NotificationKind, title: &str, detail: String| {
            let notice_shell = shell.clone();
            ui::ListRow::new(common::t(title))
                .subtitle(detail)
                .trailing(ui::Trailing::Switch(current.notifications.contains(kind)))
                .on_press(move || {
                    change_preferences(&notice_shell, |preferences| {
                        preferences.notifications = if preferences.notifications.contains(kind) {
                            preferences.notifications.without(kind)
                        } else {
                            preferences.notifications.with(kind)
                        };
                    });
                    reschedule(&notice_shell);
                })
        };
        children.extend(group(
            "settings-weekly",
            vec![
                notice(
                    NotificationKind::Suggestions,
                    "settings-weekly-suggestions",
                    when(suggestions_at),
                ),
                notice(
                    NotificationKind::WeeklySummary,
                    "settings-weekly-summary",
                    when(summary_at),
                ),
            ],
        ));
        // What the server pushes, and whether it reaches this device.
        children.push(super::push::PushSection.into_element());
        let gym_shell = shell.clone();
        let alarm_shell = shell;
        let alarm_on = rest_alarm();
        children.extend(group(
            "settings-during-session",
            vec![
                ui::ListRow::new(common::t("settings-gym-mode"))
                    .subtitle(common::t("settings-gym-mode-detail"))
                    .trailing(ui::Trailing::Switch(current.gym_mode))
                    .on_press(move || {
                        change_preferences(&gym_shell, |preferences| {
                            preferences.gym_mode = !preferences.gym_mode;
                        });
                        reschedule(&gym_shell);
                    }),
                ui::ListRow::new(common::t("settings-rest-alarm"))
                    .subtitle(common::t("settings-rest-alarm-detail"))
                    .trailing(ui::Trailing::Switch(alarm_on))
                    .on_press(move || {
                        let settings = alarm_shell.core().settings();
                        let on = settings.toggle(DeviceToggle::RestAlarm).unwrap_or(true);
                        match settings.set_toggle(DeviceToggle::RestAlarm, !on) {
                            Ok(()) => alarm_shell.haptic(Haptic::Selection),
                            Err(err) => {
                                log::warn!("rest alarm not changed: {err}");
                                common::toast(crate::messages::error_text(&err.user_error()));
                            }
                        }
                    }),
            ],
        ));
        framed(self.0, Section::Notifications, children)
    }
}

/// Which schedule a reminder uses while it is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    Daily,
    Weekly,
    BeforePeriod,
}

/// The reminder being written.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Draft {
    kind: ReminderKind,
    repeat: Repeat,
    days: Vec<Weekday>,
    minute: u16,
    before: u8,
    enabled: bool,
}

impl Draft {
    fn of(reminder: &Reminder) -> Self {
        let (repeat, days, at, before) = match &reminder.schedule {
            Schedule::Daily(at) => (Repeat::Daily, Vec::new(), *at, 2),
            Schedule::Weekly { days, at } => (Repeat::Weekly, days.clone(), *at, 2),
            Schedule::BeforePeriod { days, at } => (Repeat::BeforePeriod, Vec::new(), *at, *days),
        };
        Self {
            kind: reminder.kind,
            repeat,
            days,
            minute: minute_of(at),
            before,
            enabled: reminder.enabled,
        }
    }

    fn fresh() -> Self {
        Self {
            kind: ReminderKind::Workout,
            repeat: Repeat::Weekly,
            days: vec![Weekday::Monday, Weekday::Wednesday, Weekday::Friday],
            minute: 18 * 60 + 30,
            before: 2,
            enabled: true,
        }
    }

    fn reminder(&self) -> Option<Reminder> {
        let at = jiff::civil::Time::new(
            i8::try_from(self.minute / 60).ok()?,
            i8::try_from(self.minute % 60).ok()?,
            0,
            0,
        )
        .ok()?;
        let schedule = match self.repeat {
            Repeat::Daily => Schedule::Daily(at),
            Repeat::Weekly if self.days.is_empty() => return None,
            Repeat::Weekly => Schedule::Weekly {
                days: self.days.clone(),
                at,
            },
            Repeat::BeforePeriod => Schedule::BeforePeriod {
                days: self.before,
                at,
            },
        };
        Some(Reminder {
            kind: self.kind,
            schedule,
            enabled: self.enabled,
        })
    }
}

/// A3's reminder sheet: what it reminds of, how it repeats, at what time;
/// delete a saved one.
#[derive(Clone, PartialEq)]
pub struct ReminderSheet(pub Option<ReminderId>);

impl Component for ReminderSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let id = self.0;
        let saved = use_data(move |core| {
            id.and_then(|id| {
                core.reminders().view().data().and_then(|view| {
                    view.reminders
                        .iter()
                        .find(|(found, _)| *found == id)
                        .map(|(_, reminder)| reminder.clone())
                })
            })
        });
        let female = use_data(|core| {
            core.wellbeing()
                .cycle_unavailable()
                .is_ok_and(|unavailable| unavailable.is_none())
        });
        let mut draft =
            use_state(move || saved.read().as_ref().map_or_else(Draft::fresh, Draft::of));
        let mut missing_days = use_state(|| false);
        let mut confirm = use_state(|| false);
        let current = draft.read().clone();
        let mut content: Vec<Element> = Vec::new();
        if id.is_none() {
            content.push(
                ui::SectionHeader::new(common::t("settings-reminder-what").to_uppercase())
                    .into_element(),
            );
            content.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::wrap_spacing(ui::Space::SM))
                    .spacing(ui::Space::SM)
                    .children(
                        KINDS
                            .iter()
                            .filter(|kind| **kind != ReminderKind::PeriodSoon || female())
                            .map(|kind| {
                                let kind = *kind;
                                ui::Chip::new(kind_name(kind))
                                    .kind(if current.kind == kind {
                                        ui::ChipKind::Selected
                                    } else {
                                        ui::ChipKind::Neutral
                                    })
                                    .on_press(move || {
                                        let mut draft = draft.write();
                                        draft.kind = kind;
                                        draft.repeat = if kind == ReminderKind::PeriodSoon {
                                            Repeat::BeforePeriod
                                        } else if draft.repeat == Repeat::BeforePeriod {
                                            Repeat::Weekly
                                        } else {
                                            draft.repeat
                                        };
                                    })
                                    .into_element()
                            }),
                    )
                    .into_element(),
            );
        }
        if current.kind == ReminderKind::PeriodSoon {
            content.push(
                ui::NumberStepper::new(
                    common::t("settings-reminder-before"),
                    crate::format::integer(i64::from(current.before)),
                    common::t("settings-reminder-days"),
                )
                .at_min(current.before == 0)
                .at_max(current.before >= 14)
                .on_decrement(move || {
                    let before = draft.read().before;
                    draft.write().before = before.saturating_sub(1);
                })
                .on_increment(move || {
                    let before = draft.read().before;
                    draft.write().before = (before + 1).min(14);
                })
                .into_element(),
            );
            content.push(note(common::t("settings-reminder-period-note")));
        } else {
            content.push(
                ui::SegmentedControl::new(
                    vec![
                        common::t("settings-reminder-every-day").into(),
                        common::t("settings-reminder-some-days").into(),
                    ],
                    usize::from(current.repeat == Repeat::Weekly),
                )
                .on_select(move |index: usize| {
                    draft.write().repeat = if index == 0 {
                        Repeat::Daily
                    } else {
                        Repeat::Weekly
                    };
                })
                .into_element(),
            );
            if current.repeat == Repeat::Weekly {
                content.push(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::wrap_spacing(ui::Space::SM))
                        .spacing(ui::Space::SM)
                        .children(crate::format::user_week_days().into_iter().map(|day| {
                            let on = current.days.contains(&day);
                            ui::Chip::new(weekday_short(day))
                                .kind(if on {
                                    ui::ChipKind::Selected
                                } else {
                                    ui::ChipKind::Neutral
                                })
                                .on_press(move || {
                                    missing_days.set(false);
                                    let mut draft = draft.write();
                                    if on {
                                        draft.days.retain(|kept| *kept != day);
                                    } else {
                                        draft.days.push(day);
                                    }
                                })
                                .into_element()
                        }))
                        .into_element(),
                );
                if missing_days() {
                    content.push(
                        ui::Text::new(common::t("settings-reminder-no-days"))
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Excess)
                            .into_element(),
                    );
                }
            }
        }
        content.push(
            ui::SectionHeader::new(common::t("settings-reminder-time").to_uppercase())
                .into_element(),
        );
        if let Ok(time) = istmo_i18n::Time::new(
            u8::try_from(current.minute / 60).unwrap_or(0),
            u8::try_from(current.minute % 60).unwrap_or(0),
            0,
        ) {
            content.push(
                ui::TimePicker::new(time)
                    .minute_step(5)
                    .on_change(move |time: istmo_i18n::Time| {
                        draft.write().minute =
                            u16::from(time.hour()) * 60 + u16::from(time.minute());
                    })
                    .into_element(),
            );
        }
        let save_shell = shell.clone();
        content.push(
            ui::Button::primary(common::t("action-save"))
                .size(ui::ButtonSize::Large)
                .expanded()
                .on_press(move || {
                    let Some(reminder) = draft.read().reminder() else {
                        missing_days.set(true);
                        save_shell.haptic(Haptic::Warning);
                        return;
                    };
                    let reminders = save_shell.core().reminders();
                    let saved = match id {
                        Some(id) => reminders.update(id, &reminder),
                        None => reminders.add(&reminder).map(drop),
                    };
                    match saved {
                        Ok(()) => {
                            save_shell.haptic(Haptic::Success);
                            nav.write().close();
                        }
                        Err(err) => {
                            log::warn!("reminder not saved: {err}");
                            common::toast(crate::messages::error_text(&err.user_error()));
                        }
                    }
                })
                .into_element(),
        );
        if let Some(id) = id {
            content.push(
                ui::Button::destructive(common::t("settings-reminder-delete"))
                    .size(ui::ButtonSize::Medium)
                    .expanded()
                    .on_press(move || confirm.set(true))
                    .into_element(),
            );
            if confirm() {
                let delete_shell = shell;
                content.push(
                    ui::Dialog::new(
                        common::t("settings-reminder-delete-title"),
                        common::t("settings-reminder-delete-body"),
                        common::t("settings-reminder-delete"),
                    )
                    .kind(ui::DialogKind::Destructive)
                    .icon(IconName::Trash)
                    .on_confirm(move || {
                        confirm.set(false);
                        match delete_shell.core().reminders().delete(id) {
                            Ok(()) => nav.write().close(),
                            Err(err) => {
                                log::warn!("reminder not deleted: {err}");
                                common::toast(crate::messages::error_text(&err.user_error()));
                            }
                        }
                    })
                    .cancel(common::t("action-cancel"), move || confirm.set(false))
                    .into_element(),
                );
            }
        }
        ui::Sheet::new()
            .title(common::t(if id.is_some() {
                "settings-reminder-edit"
            } else {
                "settings-reminder-add"
            }))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .children(content),
            )
            .into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weekly_reminder_needs_a_day() {
        let mut draft = Draft::fresh();
        assert!(matches!(
            draft.reminder().map(|reminder| reminder.schedule),
            Some(Schedule::Weekly { .. })
        ));
        draft.days.clear();
        assert_eq!(draft.reminder(), None);
        draft.repeat = Repeat::Daily;
        assert!(draft.reminder().is_some());
        let back = Draft::of(&draft.reminder().expect("daily"));
        assert_eq!(back.repeat, Repeat::Daily);
        assert_eq!(back.minute, 18 * 60 + 30);
    }
}
