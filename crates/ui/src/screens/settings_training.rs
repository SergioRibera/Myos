//! Training settings: Objetivo y nivel (A4), Tu cuerpo, Equipo (A5),
//! Rangos de volumen (A6) with the muscle sheet and the sources, the cycle
//! settings and the cycle screen they lead to.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::state::Remote;
use myos_app::{AuthState, Observable};
use myos_core::code::CodeSet;
use myos_core::cycle::{CycleSettings, FertileOutlook, Outlook, Toggle};
use myos_core::equipment::{Equipment, EquipmentItem, EquipmentProfile, EquipmentProfileId};
use myos_core::exercise::Modality;
use myos_core::muscle::Muscle;
use myos_core::profile::{GoalPeriod, Level, Profile, Sex, TrainingHabits};
use myos_core::ranges::{OverrideAuthor, RangeNote, RangeSource, VolumeRange};
use myos_core::units::Length;
use myos_uikit::{self as ui, IconName};

use super::common::{self, nav_bar, page};
use super::settings::{Frame, framed, group, note};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::messages::MessageId as _;
use crate::nav::{Route, Section, Sheet};
use crate::platform::Haptic;

/// Kinds of training offered (O3's).
const MODALITIES: [(Modality, IconName); 4] = [
    (Modality::Strength, IconName::Dumbbell),
    (Modality::Cardio, IconName::Run),
    (Modality::Calisthenics, IconName::Calibration),
    (Modality::Swimming, IconName::Swim),
];

const LEVELS: [Level; 3] = [Level::Beginner, Level::Intermediate, Level::Advanced];

/// Report a failed write as a toast.
fn report(err: &myos_app::AppError) {
    log::warn!("setting not saved: {err}");
    common::toast(crate::messages::error_text(&err.user_error()));
}

/// A4: the goal (O2's options, guidance for recomposition), the level,
/// what is trained and how often, and a new calibration.
#[derive(Clone, PartialEq)]
pub struct GoalSection(pub Frame);

impl Component for GoalSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let goal = use_data(|core| core.settings().view().data().and_then(|view| view.goal));
        let habits = use_data(|core| core.settings().habits().unwrap_or_default());
        let today = crate::context::today();
        let current = goal();
        let level = current.map_or(Level::Beginner, |period| period.level);
        let set = {
            let shell = shell.clone();
            move |goal: Option<myos_core::profile::Goal>, level: Option<Level>| {
                // What is stored when pressed: a goal row keeps the level
                // chosen since it last drew, and the other way round.
                let stored = shell
                    .core()
                    .settings()
                    .view()
                    .data()
                    .and_then(|view| view.goal);
                let Some(goal) = goal.or_else(|| stored.map(|period| period.goal)) else {
                    return;
                };
                let period = GoalPeriod {
                    from: today,
                    goal,
                    level: level
                        .or_else(|| stored.map(|period| period.level))
                        .unwrap_or(Level::Beginner),
                };
                match shell.core().settings().set_goal(period) {
                    Ok(()) => shell.haptic(Haptic::Selection),
                    Err(err) => report(&err),
                }
            }
        };
        let mut children = vec![
            ui::SectionHeader::new(common::t("settings-goal-goal").to_uppercase()).into_element(),
        ];
        for (option, icon, detail) in super::onboarding::GOALS {
            let set = set.clone();
            children.push(
                ui::SelectOption::new(icon, super::suggestion::goal_name(option))
                    .description(common::t(detail))
                    .selected(current.map(|period| period.goal) == Some(option))
                    .on_press(move || set(Some(option), None))
                    .into_element(),
            );
        }
        if let Some(period) = current
            && let Some(text) = super::suggestion::goal_guidance(period.goal)
        {
            children
                .push(ui::Banner::new(ui::Signal::Neutral, IconName::Info, text).into_element());
        }
        children.push(
            ui::SectionHeader::new(common::t("settings-goal-level").to_uppercase()).into_element(),
        );
        let level_set = set;
        children.push(
            ui::SegmentedControl::new(
                LEVELS
                    .iter()
                    .map(|level| crate::format::level(*level).into())
                    .collect(),
                LEVELS.iter().position(|item| *item == level).unwrap_or(0),
            )
            .on_select(move |index: usize| {
                if current.is_some()
                    && let Some(level) = LEVELS.get(index)
                {
                    let set = level_set.clone();
                    set(None, Some(*level));
                }
            })
            .into_element(),
        );
        if current.is_none() {
            children.push(note(common::t("settings-goal-level-needs-goal")));
        }
        children.push(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("settings-goal-change-note"),
            )
            .into_element(),
        );
        // What is trained and how often (synced with the preferences).
        let now: TrainingHabits = habits();
        children.push(
            ui::SectionHeader::new(common::t("settings-goal-kinds").to_uppercase()).into_element(),
        );
        children.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(MODALITIES.iter().map(|(modality, icon)| {
                    let modality = *modality;
                    let on = now.modalities.contains(modality);
                    let shell = shell.clone();
                    ui::Chip::new(crate::format::modality(modality))
                        .icon(if on { IconName::Check } else { *icon })
                        .kind(if on {
                            ui::ChipKind::Selected
                        } else {
                            ui::ChipKind::Neutral
                        })
                        .on_press(move || {
                            let now = shell.core().settings().habits().unwrap_or_default();
                            let on = now.modalities.contains(modality);
                            let mut kinds = CodeSet::default();
                            for kind in now.modalities.iter() {
                                if kind != modality {
                                    kinds.insert(kind);
                                }
                            }
                            if !on {
                                kinds.insert(modality);
                            }
                            if kinds.is_empty() {
                                shell.haptic(Haptic::Boundary);
                                return;
                            }
                            let habits = TrainingHabits {
                                modalities: kinds,
                                ..now
                            };
                            match shell.core().settings().set_habits(habits) {
                                Ok(()) => shell.haptic(Haptic::Selection),
                                Err(err) => report(&err),
                            }
                        })
                        .into_element()
                }))
                .into_element(),
        );
        children.push(
            ui::SectionHeader::new(common::t("onboarding-days").to_uppercase()).into_element(),
        );
        let days_shell = shell.clone();
        children.push(
            ui::NumberPicker::new(
                TrainingHabits::DAYS.map(u32::from),
                Some(u32::from(now.days_per_week)),
                common::t("onboarding-days"),
            )
            .on_select(move |days: u32| {
                let habits = TrainingHabits {
                    days_per_week: u8::try_from(days).unwrap_or(3),
                    ..now
                };
                match days_shell.core().settings().set_habits(habits) {
                    Ok(()) => days_shell.haptic(Haptic::Selection),
                    Err(err) => report(&err),
                }
            })
            .into_element(),
        );
        let calibrate = shell;
        children.extend(group(
            "settings-goal-calibration",
            vec![
                ui::ListRow::new(common::t("settings-recalibrate"))
                    .subtitle(common::t("settings-recalibrate-detail"))
                    .leading(ui::Leading::Icon(IconName::Timer))
                    .trailing(ui::Trailing::Chevron)
                    .on_press(move || match calibrate.core().settings().recalibrate() {
                        Ok(true) => {
                            calibrate.haptic(Haptic::Success);
                            common::toast(common::t("settings-recalibrate-started"));
                        }
                        Ok(false) => common::toast(common::t("settings-recalibrate-running")),
                        Err(err) => report(&err),
                    }),
            ],
        ));
        framed(self.0, Section::Goal, children)
    }
}

/// A number typed with the user's decimal separator.
fn parse_number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return None;
    }
    text.parse()
        .ok()
        .filter(|value: &f64| value.is_finite() && *value > 0.0)
}

/// Tu cuerpo: year of birth, sex (the cycle settings follow it) and
/// height, the ranges and the energy estimates use them.
#[derive(Clone, PartialEq)]
pub struct BodySection(pub Frame);

impl Component for BodySection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let saved = use_data(|core| {
            core.settings()
                .view()
                .data()
                .map(|view| (view.profile, view.units))
        });
        let (profile, units) = saved().unwrap_or_default();
        let year = use_state(move || {
            profile
                .birth_year
                .map_or_else(String::new, |year| year.to_string())
        });
        let height = use_state(move || {
            profile.height.map_or_else(String::new, |height| {
                crate::format::length_number(units, i64::from(height.millimeters()))
            })
        });
        let mut sex = use_state(move || profile.sex);
        let mut error = use_state(|| None::<String>);
        let mut height_error = use_state(|| None::<String>);
        let sexes = vec![
            common::t("sex-female").into(),
            common::t("sex-male").into(),
            common::t("sex-other").into(),
        ];
        let sex_index = match sex() {
            Some(Sex::Female) => 0,
            Some(Sex::Male) => 1,
            Some(Sex::Other) | None => 2,
        };
        let save = shell;
        let children = vec![
            ui::TextField::new(year)
                .label(common::t("onboarding-body-year"))
                .placeholder(common::t("onboarding-body-year-hint"))
                .error(error.read().clone())
                .into_element(),
            ui::TextField::new(height)
                .label(t!(
                    "settings-body-height",
                    unit = crate::format::length_label(units)
                ))
                .placeholder(common::t("onboarding-body-height-hint"))
                .error(height_error.read().clone())
                .into_element(),
            ui::SectionHeader::new(common::t("onboarding-body-sex").to_uppercase()).into_element(),
            ui::SegmentedControl::new(sexes, sex_index)
                .on_select(move |index: usize| {
                    sex.set(match index {
                        0 => Some(Sex::Female),
                        1 => Some(Sex::Male),
                        _ => Some(Sex::Other),
                    });
                })
                .into_element(),
            note(common::t("settings-body-sex-note")),
            ui::Button::primary(common::t("action-save"))
                .size(ui::ButtonSize::Large)
                .expanded()
                .on_press(move || {
                    let text = year.read().trim().to_owned();
                    let birth_year = if text.is_empty() {
                        None
                    } else if let Ok(year) = text.parse::<i16>() {
                        Some(year)
                    } else {
                        error.set(Some(common::t("onboarding-body-year-error")));
                        save.haptic(Haptic::Warning);
                        return;
                    };
                    let typed = height.read().trim().to_owned();
                    let height_mm = if typed.is_empty() {
                        None
                    } else if let Some(mm) =
                        parse_number(&typed).and_then(|value| units.parse_body_length(value))
                    {
                        Some(mm)
                    } else {
                        height_error.set(Some(common::t("settings-body-height-error")));
                        save.haptic(Haptic::Warning);
                        return;
                    };
                    height_error.set(None);
                    let changed = Profile {
                        birth_year,
                        sex: sex(),
                        height: height_mm
                            .and_then(|mm| u32::try_from(mm).ok())
                            .map(Length::from_millimeters),
                        ..profile
                    };
                    match save.core().settings().set_profile(&changed) {
                        Ok(()) => {
                            error.set(None);
                            save.haptic(Haptic::Success);
                            common::toast(common::t("settings-saved"));
                        }
                        Err(err) => {
                            log::info!("profile refused: {err}");
                            error.set(Some(common::t("onboarding-body-year-error")));
                            save.haptic(Haptic::Warning);
                        }
                    }
                })
                .into_element(),
            rect()
                .horizontal()
                .spacing(ui::Space::SM)
                .child(ui::Icon::new(IconName::Lock).color(ui::use_theme().palette.ink_subtle))
                .child(
                    ui::Text::new(common::t("onboarding-body-private"))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Subtle),
                )
                .into_element(),
        ];
        framed(self.0, Section::Body, children)
    }
}

/// Pieces whose heaviest load limits exercises (A5's "Mancuernas hasta").
const LOADED: [Equipment; 3] = [
    Equipment::Dumbbell,
    Equipment::Barbell,
    Equipment::Kettlebell,
];

/// The pieces of a profile in words.
fn pieces_text(profile: &EquipmentProfile) -> String {
    if profile.items.is_empty() {
        return common::t("equipment-none");
    }
    profile
        .items
        .iter()
        .map(|item| crate::format::equipment(item.equipment))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A5: the equipment profiles, the default one marked; the chosen one
/// edited below (name, pieces, heaviest loads, default, delete).
#[derive(Clone, PartialEq)]
pub struct EquipmentSection(pub Frame);

impl Component for EquipmentSection {
    fn render(&self) -> impl IntoElement {
        let _shell = use_shell();
        let mut nav = use_nav();
        let profiles = use_data(|core| {
            core.settings()
                .view()
                .data()
                .map(|view| (view.equipment.clone(), view.units))
        });
        let mut chosen = use_state(|| None::<EquipmentProfileId>);
        let Some((profiles, units)) = profiles.read().clone() else {
            return framed(
                self.0,
                Section::Equipment,
                vec![note(common::t("settings-unreadable"))],
            );
        };
        let open = chosen()
            .and_then(|id| profiles.iter().find(|(found, _)| *found == id))
            .or_else(|| profiles.first())
            .cloned();
        let new_button = ui::Button::secondary(common::t("settings-equipment-new"))
            .size(ui::ButtonSize::Small)
            .icon(IconName::Plus)
            .on_press(move || nav.write().open(Sheet::NewEquipment))
            .into_element();
        let mut children = vec![
            ui::Text::new(super::settings::equipment_summary(profiles.len()))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
        ];
        if profiles.is_empty() {
            children.push(
                ui::Card::new()
                    .outlined()
                    .width(Size::fill())
                    .child(
                        ui::EmptyState::new(
                            common::t("settings-equipment-empty-title"),
                            common::t("settings-equipment-empty-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Dumbbell))
                        .action(
                            common::t("settings-equipment-new"),
                            Some(IconName::Plus),
                            move || nav.write().open(Sheet::NewEquipment),
                        ),
                    )
                    .into_element(),
            );
        }
        let open_id = open.as_ref().map(|(id, _)| *id);
        for (id, profile) in &profiles {
            let id = *id;
            let selected = open_id == Some(id);
            children.push(
                if selected {
                    ui::Card::new().outlined()
                } else {
                    ui::Card::new()
                }
                .width(Size::fill())
                .on_press(move || chosen.set(Some(id)))
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .cross_align(Alignment::Center)
                        .child(
                            rect()
                                .width(Size::flex(1.))
                                .spacing(ui::Space::XS)
                                .child(
                                    ui::Text::new(profile.name.clone())
                                        .role(ui::TextRole::CardTitle),
                                )
                                .child(
                                    ui::Text::new(pieces_text(profile))
                                        .role(ui::TextRole::Detail)
                                        .tone(ui::Tone::Muted),
                                )
                                .maybe_child(profile.is_default.then(|| {
                                    ui::Tag::new(
                                        ui::Signal::Positive,
                                        common::t("settings-equipment-default"),
                                    )
                                    .dot(true)
                                })),
                        )
                        .child(
                            ui::Icon::new(IconName::ChevronRight)
                                .size(18.)
                                .color(ui::use_theme().palette.ink_muted),
                        ),
                )
                .into_element(),
            );
        }
        children.push(note(common::t("settings-equipment-note")));
        if let Some((id, profile)) = open {
            children.push(
                rect()
                    .width(Size::fill())
                    .key(id.uuid().to_string())
                    .child(ProfileEditor {
                        id,
                        profile,
                        units,
                        only: profiles.len() == 1,
                    })
                    .into_element(),
            );
        }
        super::settings::framed_with(self.0, Section::Equipment, Some(new_button), children)
    }
}

/// The chosen equipment profile, edited in place.
#[derive(Clone, PartialEq)]
struct ProfileEditor {
    id: EquipmentProfileId,
    profile: EquipmentProfile,
    units: myos_app::quantity::Units,
    only: bool,
}

/// Heaviest-load steps, in kilograms or pounds.
const fn load_step(units: myos_app::quantity::Units) -> f64 {
    match units.mass {
        myos_core::profile::MassUnit::Kilogram => 2.0,
        myos_core::profile::MassUnit::Pound => 5.0,
    }
}

impl Component for ProfileEditor {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let id = self.id;
        let profile = self.profile.clone();
        let units = self.units;
        let name = use_state({
            let name = profile.name.clone();
            move || name
        });
        let mut name_error = use_state(|| false);
        let mut confirm = use_state(|| false);
        // Changes apply to the profile as stored when pressed (a control
        // that did not re-render must not write an older copy back).
        let save = {
            let shell = shell.clone();
            move |change: &dyn Fn(&mut EquipmentProfile)| {
                let settings = shell.core().settings();
                let Some(mut stored) = settings.view().data().and_then(|view| {
                    view.equipment
                        .iter()
                        .find(|(found, _)| *found == id)
                        .map(|(_, profile)| profile.clone())
                }) else {
                    return;
                };
                change(&mut stored);
                match settings.update_equipment(id, &stored) {
                    Ok(()) => shell.haptic(Haptic::Selection),
                    Err(err) => report(&err),
                }
            }
        };
        let have = profile.available();
        let chips: Vec<Element> = Equipment::ALL
            .iter()
            .map(|piece| {
                let piece = *piece;
                let on = have.contains(piece);
                let save = save.clone();
                ui::Chip::new(crate::format::equipment(piece))
                    .icon(if on { IconName::Check } else { IconName::Plus })
                    .kind(if on {
                        ui::ChipKind::Selected
                    } else {
                        ui::ChipKind::Neutral
                    })
                    .on_press(move || {
                        save(&|stored: &mut EquipmentProfile| {
                            if stored.available().contains(piece) {
                                stored.items.retain(|item| item.equipment != piece);
                            } else {
                                stored.items.push(EquipmentItem {
                                    equipment: piece,
                                    max_load: None,
                                });
                            }
                        });
                    })
                    .into_element()
            })
            .collect();
        let mut children = vec![
            ui::SectionHeader::new(
                t!("settings-equipment-editing", name = profile.name).to_uppercase(),
            )
            .into_element(),
        ];
        let rename = {
            let save = save.clone();
            move || {
                let typed = name.read().trim().to_owned();
                if typed.is_empty() || typed.chars().count() > 60 {
                    name_error.set(true);
                    return;
                }
                name_error.set(false);
                save(&|stored: &mut EquipmentProfile| stored.name.clone_from(&typed));
            }
        };
        let mut rename_on_submit = rename.clone();
        children.push(
            ui::TextField::new(name)
                .label(common::t("settings-equipment-name"))
                .error(name_error().then(|| common::t("settings-equipment-name-error")))
                .on_submit(move |_text: String| rename_on_submit())
                .into_element(),
        );
        let rename_button = rename;
        children.push(
            ui::Button::secondary(common::t("settings-equipment-rename"))
                .size(ui::ButtonSize::Small)
                .on_press(rename_button)
                .into_element(),
        );
        children.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(chips)
                .into_element(),
        );
        for piece in LOADED {
            let Some(item) = profile.items.iter().find(|item| item.equipment == piece) else {
                continue;
            };
            let step = load_step(units);
            let value = item.max_load.map(|mass| units.mass(mass).value);
            let shown = value.map_or_else(
                || common::t("settings-equipment-no-limit"),
                crate::format::decimal,
            );
            let change = |delta: f64| {
                let save = save.clone();
                move || {
                    save(&|stored: &mut EquipmentProfile| {
                        for item in &mut stored.items {
                            if item.equipment != piece {
                                continue;
                            }
                            let value = item.max_load.map(|mass| units.mass(mass).value);
                            let next = value
                                .map_or(if delta > 0.0 { step * 5.0 } else { 0.0 }, |value| {
                                    value + delta
                                });
                            item.max_load = if next <= 0.0 {
                                None
                            } else {
                                units.parse_mass(next)
                            };
                        }
                    });
                }
            };
            children.push(
                ui::NumberStepper::new(
                    t!(
                        "settings-equipment-up-to",
                        piece = crate::format::equipment(piece)
                    ),
                    shown,
                    crate::format::mass_label(units),
                )
                .at_min(value.is_none())
                .on_decrement(change(-step))
                .on_increment(change(step))
                .into_element(),
            );
        }
        let mut actions = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(ui::Space::SM))
            .spacing(ui::Space::SM);
        if !profile.is_default {
            let save = save.clone();
            actions = actions.child(
                ui::Button::secondary(common::t("settings-equipment-make-default"))
                    .size(ui::ButtonSize::Small)
                    .on_press(move || {
                        save(&|stored: &mut EquipmentProfile| stored.is_default = true);
                    }),
            );
        }
        if !self.only {
            actions = actions.child(
                ui::Button::destructive(common::t("settings-equipment-delete"))
                    .size(ui::ButtonSize::Small)
                    .on_press(move || confirm.set(true)),
            );
        }
        children.push(actions.into_element());
        if confirm() {
            let delete = shell;
            children.push(
                ui::Dialog::new(
                    t!("settings-equipment-delete-title", name = profile.name),
                    common::t("settings-equipment-delete-body"),
                    common::t("settings-equipment-delete"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Trash)
                .on_confirm(move || {
                    confirm.set(false);
                    match delete.core().settings().delete_equipment(id) {
                        Ok(()) => delete.haptic(Haptic::Success),
                        Err(err) => report(&err),
                    }
                })
                .cancel(common::t("action-cancel"), move || confirm.set(false))
                .into_element(),
            );
        }
        rect()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .children(children)
    }
}

/// A5's "Nuevo": name a new profile.
#[derive(Clone, PartialEq)]
pub struct NewEquipmentSheet;

impl Component for NewEquipmentSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let name = use_state(String::new);
        let mut invalid = use_state(|| false);
        let create = move || {
            let typed = name.read().trim().to_owned();
            if typed.is_empty() || typed.chars().count() > 60 {
                invalid.set(true);
                shell.haptic(Haptic::Warning);
                return;
            }
            let profile = EquipmentProfile {
                name: typed,
                is_default: false,
                items: Vec::new(),
            };
            match shell.core().settings().add_equipment(&profile) {
                Ok(_) => {
                    shell.haptic(Haptic::Success);
                    nav.write().close();
                }
                Err(err) => report(&err),
            }
        };
        let mut submit = create.clone();
        let press = create;
        ui::Sheet::new()
            .title(common::t("settings-equipment-new-title"))
            .subtitle(common::t("settings-equipment-new-subtitle"))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .child(
                        ui::TextField::new(name)
                            .label(common::t("settings-equipment-name"))
                            .placeholder(common::t("settings-equipment-name-hint"))
                            .error(invalid().then(|| common::t("settings-equipment-name-error")))
                            .on_submit(move |_text: String| submit()),
                    )
                    .child(
                        ui::Button::primary(common::t("settings-equipment-create"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(press),
                    ),
            )
            .into_element()
    }
}

/// Sets of a range bound, `12` or `12,5`.
fn sets(milli: u32) -> String {
    crate::format::decimal(f64::from(milli) / 1_000.0)
}

/// `10–18`.
fn range_text(range: VolumeRange) -> String {
    let (min, _, upper) = range.milli();
    t!("settings-range-span", min = sets(min), upper = sets(upper))
}

/// Track and range bar of A6's rows: 0 to 30 sets.
fn range_track(range: VolumeRange) -> Element {
    let palette = ui::use_theme().palette;
    let (min, _, upper) = range.milli();
    let scale = 30_000.0_f32;
    let start = (min as f32 / scale).clamp(0.0, 1.0);
    let end = (upper as f32 / scale).clamp(start, 1.0);
    let thumb = || {
        rect()
            .width(Size::px(16.))
            .height(Size::px(16.))
            .corner_radius(8.)
            .background(palette.ink)
    };
    rect()
        .width(Size::fill())
        .height(Size::px(16.))
        .child(
            rect()
                .position(Position::new_absolute().left(0.).top(6.))
                .width(Size::percent(100.))
                .height(Size::px(4.))
                .corner_radius(2.)
                .background(palette.surface_raised),
        )
        .child(
            rect()
                .width(Size::fill())
                .height(Size::px(16.))
                .horizontal()
                .child(
                    rect()
                        .width(Size::percent(start * 100.))
                        .height(Size::px(16.)),
                )
                .child(
                    rect()
                        .width(Size::percent((end - start) * 100.))
                        .height(Size::px(16.))
                        .horizontal()
                        .content(Content::flex())
                        .child(thumb())
                        .child(
                            rect()
                                .width(Size::flex(1.))
                                .height(Size::px(4.))
                                .margin((6., 0., 0., 0.))
                                .background(palette.accent),
                        )
                        .child(thumb()),
                ),
        )
        .into_element()
}

/// Who set a range, for its chip.
fn author(source: RangeSource, names: &[(uuid::Uuid, String)]) -> Option<String> {
    match source {
        RangeSource::Reference(_) => None,
        RangeSource::Override(OverrideAuthor::User) => Some(common::t("settings-range-by-you")),
        RangeSource::Override(OverrideAuthor::Professional(account)) => {
            Some(names.iter().find(|(id, _)| *id == account).map_or_else(
                || common::t("settings-range-by-pro"),
                |(_, name)| name.clone(),
            ))
        }
    }
}

/// A6: by goal or personalized, the professionals who adjusted ranges,
/// each muscle's weekly range (tap to adjust), the sources and what a set
/// equivalent is.
#[derive(Clone, PartialEq)]
pub struct RangesSection(pub Frame);

impl Component for RangesSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let ranges = use_data(|core| core.settings().ranges());
        let mut confirm = use_state(|| false);
        let mut sources = use_state(|| false);
        let core = shell.core().clone();
        let (links, links_state) =
            use_observable(|| Observable::new(Remote::<Vec<myos_api::links::LinkInfo>>::Idle));
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let view = match &*ranges.read() {
            myos_app::Screen::Ready(view) => view.clone(),
            myos_app::Screen::Empty(_) => {
                return framed(
                    self.0,
                    Section::Ranges,
                    vec![
                        ui::Card::new()
                            .width(Size::fill())
                            .child(
                                ui::EmptyState::new(
                                    common::t("settings-ranges-no-goal-title"),
                                    common::t("empty-no-goal"),
                                )
                                .art(ui::EmptyArt::Icon(IconName::Progress))
                                .action(
                                    common::t("settings-goal"),
                                    Some(IconName::Progress),
                                    move || nav.write().push(Route::Settings(Some(Section::Goal))),
                                ),
                            )
                            .into_element(),
                    ],
                );
            }
            myos_app::Screen::Failed(error) => {
                return framed(self.0, Section::Ranges, vec![common::failed(error, None)]);
            }
        };
        let professionals = view.professionals();
        let signed_in = matches!(*auth.read(), AuthState::SignedIn(_));
        let wants_names = !professionals.is_empty() && signed_in;
        use_side_effect(move || {
            if wants_names && matches!(*links_state.read(), Remote::Idle) {
                core.consent().load_links(&links);
            }
        });
        let names: Vec<(uuid::Uuid, String)> = links_state
            .read()
            .data()
            .map(|links| {
                links
                    .iter()
                    .filter_map(|link| {
                        link.professional_name
                            .clone()
                            .map(|name| (link.professional_id, name))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let own = view.set_by_user();
        let mut children = vec![
            ui::SegmentedControl::new(
                vec![
                    common::t("settings-ranges-goal").into(),
                    common::t("settings-ranges-custom").into(),
                ],
                usize::from(own > 0),
            )
            .on_select(move |index: usize| {
                if index == 0 && own > 0 {
                    confirm.set(true);
                }
            })
            .into_element(),
        ];
        if own == 0 {
            children.push(note(common::t("settings-ranges-tap-to-adjust")));
        }
        for professional in &professionals {
            let count = view
                .rows
                .iter()
                .filter(|row| {
                    row.source == RangeSource::Override(OverrideAuthor::Professional(*professional))
                })
                .count();
            let name = names
                .iter()
                .find(|(id, _)| id == professional)
                .map(|(_, name)| name.clone());
            let text = match name {
                Some(name) => t!(
                    "settings-ranges-pro-named",
                    name = name,
                    count = count as i64
                ),
                None => t!("settings-ranges-pro", count = count as i64),
            };
            children
                .push(ui::Banner::new(ui::Signal::Neutral, IconName::Users, text).into_element());
        }
        children.push(
            rect()
                .width(Size::fill())
                .spacing(ui::Space::XS)
                .child(ui::SectionHeader::new(
                    common::t("settings-ranges-header").to_uppercase(),
                ))
                .child(
                    ui::Text::new(t!(
                        "settings-ranges-for",
                        goal = super::suggestion::goal_name(view.goal.goal),
                        level = crate::format::level(view.goal.level)
                    ))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
                )
                .into_element(),
        );
        let palette = ui::use_theme().palette;
        let mut list = Vec::new();
        for row in &view.rows {
            let muscle = row.muscle;
            let chip = author(row.source, &names);
            list.push(
                rect()
                    .width(Size::fill())
                    .padding((8., 14., 10., 14.))
                    .spacing(10.)
                    .corner_radius(16.)
                    .background(palette.surface)
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_focusable(true)
                    .on_press(move |_| nav.write().open(Sheet::Range(muscle)))
                    .child(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .cross_align(Alignment::Center)
                            .spacing(ui::Space::SM)
                            .child(
                                rect().width(Size::flex(1.)).child(
                                    ui::Text::new(crate::format::muscle(muscle))
                                        .role(ui::TextRole::BodyStrong),
                                ),
                            )
                            .maybe_child(chip.map(|chip| ui::Tag::new(ui::Signal::Neutral, chip)))
                            .child(
                                ui::Text::new(range_text(row.range)).role(ui::TextRole::BodyStrong),
                            ),
                    )
                    .child(range_track(row.range))
                    .into_element(),
            );
        }
        children.push(
            rect()
                .width(Size::fill())
                .spacing(8.)
                .children(list)
                .into_element(),
        );
        children.push(note(common::t("settings-ranges-estimate")));
        children.push(note(common::t("settings-ranges-set-equivalent")));
        children.push(
            ui::ListGroup::new()
                .row(
                    ui::ListRow::new(common::t("settings-ranges-sources"))
                        .subtitle(t!(
                            "settings-ranges-model",
                            version = i64::from(myos_core::code::Code::code(view.model))
                        ))
                        .leading(ui::Leading::Icon(IconName::Document))
                        .trailing(ui::Trailing::Element(
                            ui::Icon::new(if sources() {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .size(18.)
                            .into_element(),
                        ))
                        .on_press(move || sources.toggle()),
                )
                .into_element(),
        );
        if sources() {
            for id in RANGE_SOURCES {
                children.push(
                    ui::Text::new(common::t(id))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
            }
        }
        if confirm() {
            let reset = shell;
            children.push(
                ui::Dialog::new(
                    common::t("settings-ranges-reset-title"),
                    t!("settings-ranges-reset-body", count = own as i64),
                    common::t("settings-ranges-reset"),
                )
                .icon(IconName::Calibration)
                .on_confirm(move || {
                    confirm.set(false);
                    match reset.core().settings().reset_ranges() {
                        Ok(_) => reset.haptic(Haptic::Success),
                        Err(err) => report(&err),
                    }
                })
                .cancel(common::t("action-cancel"), move || confirm.set(false))
                .into_element(),
            );
        }
        framed(self.0, Section::Ranges, children)
    }
}

/// The references behind the reference table (`docs/science/volume-ranges.md`).
const RANGE_SOURCES: [&str; 7] = [
    "settings-ranges-source-acsm",
    "settings-ranges-source-baz-valle",
    "settings-ranges-source-pelland",
    "settings-ranges-source-schoenfeld-2017",
    "settings-ranges-source-schoenfeld-2019",
    "settings-ranges-source-ralston",
    "settings-ranges-source-who",
];

/// The explanation of a range note.
const fn note_id(note: RangeNote) -> &'static str {
    match note {
        RangeNote::General => "settings-range-note-general",
        RangeNote::Indirect => "settings-range-note-indirect",
        RangeNote::Neck => "settings-range-note-neck",
        RangeNote::Calibration => "settings-range-note-calibration",
        RangeNote::Deload => "settings-range-note-deload",
        RangeNote::Taper => "settings-range-note-taper",
        RangeNote::Maintenance => "settings-range-note-maintenance",
        RangeNote::Intensification => "settings-range-note-intensification",
        RangeNote::StrengthVolume => "settings-range-note-strength",
        RangeNote::Performance => "settings-range-note-performance",
        RangeNote::EnduranceUpperBody => "settings-range-note-endurance",
        RangeNote::OlderAdults => "settings-range-note-older",
        RangeNote::Cycle => "settings-range-note-cycle",
        RangeNote::SetByUser => "settings-range-note-by-you",
        RangeNote::SetByProfessional => "settings-range-note-by-pro",
        RangeNote::Recomposition => "settings-range-note-recomposition",
    }
}

/// A half set in thousandths.
const HALF: u32 = 500;
/// Highest bound offered (sets per week).
const MOST: u32 = 40_000;

/// A6's muscle sheet: min, target and upper in half sets, the reference
/// for the goal, its notes; save as the user's own or back to the
/// reference.
#[derive(Clone, PartialEq)]
pub struct RangeSheet(pub Muscle);

impl Component for RangeSheet {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let muscle = self.0;
        let row = use_data(move |core| {
            core.settings()
                .ranges()
                .data()
                .and_then(|view| view.rows.iter().find(|row| row.muscle == muscle).cloned())
        });
        let start = row
            .read()
            .as_ref()
            .map_or((6_000, 10_000, 16_000), |row| row.range.milli());
        let mut bounds = use_state(move || start);
        let Some(row) = row.read().clone() else {
            return ui::Sheet::new()
                .title(crate::format::muscle(muscle))
                .on_dismiss(move || nav.write().close())
                .child(ui::Text::new(common::t("empty-no-goal")))
                .into_element();
        };
        let (min, target, upper) = bounds();
        let stepper = |label: &str, value: u32, low: u32, high: u32, which: u8| {
            ui::NumberStepper::new(common::t(label), sets(value), common::t("unit-sets"))
                .at_min(value <= low)
                .at_max(value >= high)
                .on_decrement(move || {
                    let (min, target, upper) = bounds();
                    bounds.set(match which {
                        0 => (min.saturating_sub(HALF), target, upper),
                        1 => (min, target.saturating_sub(HALF).max(min), upper),
                        _ => (min, target, upper.saturating_sub(HALF).max(target)),
                    });
                })
                .on_increment(move || {
                    let (min, target, upper) = bounds();
                    bounds.set(match which {
                        0 => ((min + HALF).min(target), target, upper),
                        1 => (min, (target + HALF).min(upper), upper),
                        _ => (min, target, (upper + HALF).min(MOST)),
                    });
                })
                .into_element()
        };
        let mut content = vec![
            ui::Text::new(t!(
                "settings-range-reference",
                range = range_text(row.reference)
            ))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted)
            .into_element(),
            stepper("settings-range-min", min, 0, target, 0),
            stepper("settings-range-target", target, min, upper, 1),
            stepper("settings-range-upper", upper, target, MOST, 2),
        ];
        for item in &row.notes {
            content.push(note(common::t(note_id(*item))));
        }
        let save = shell.clone();
        content.push(
            ui::Button::primary(common::t("action-save"))
                .size(ui::ButtonSize::Large)
                .expanded()
                .on_press(move || {
                    let (min, target, upper) = bounds();
                    let Some(range) = VolumeRange::from_milli(min, target, upper) else {
                        save.haptic(Haptic::Warning);
                        return;
                    };
                    match save.core().settings().set_range(muscle, range) {
                        Ok(()) => {
                            save.haptic(Haptic::Success);
                            nav.write().close();
                        }
                        Err(err) => report(&err),
                    }
                })
                .into_element(),
        );
        if row.source != RangeSource::Reference(myos_core::ranges::RangeModel::default())
            && !matches!(row.source, RangeSource::Reference(_))
        {
            let reset = shell;
            content.push(
                ui::Button::secondary(common::t("settings-range-reset"))
                    .size(ui::ButtonSize::Medium)
                    .expanded()
                    .on_press(move || match reset.core().settings().reset_range(muscle) {
                        Ok(()) => {
                            reset.haptic(Haptic::Success);
                            nav.write().close();
                        }
                        Err(err) => report(&err),
                    })
                    .into_element(),
            );
        }
        ui::Sheet::new()
            .title(crate::format::muscle(muscle))
            .subtitle(common::t("settings-range-subtitle"))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::MD)
                    .children(content),
            )
            .into_element()
    }
}

/// Typical cycle lengths offered.
const CYCLE_DAYS: std::ops::RangeInclusive<u8> = 15..=60;
const PERIOD_DAYS: std::ops::RangeInclusive<u8> = 1..=15;

/// The cycle settings (female profiles): tracking on or off, the typical
/// lengths that seed the forecast, whether symptoms lower the day's
/// training, the cycle screen, and erasing every cycle record.
#[derive(Clone, PartialEq)]
pub struct CycleSection(pub Frame);

impl Component for CycleSection {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let female = use_data(|core| {
            core.settings()
                .view()
                .data()
                .is_some_and(|view| view.profile.sex == Some(Sex::Female))
        });
        let settings = use_data(|core| core.wellbeing().cycle_settings().ok());
        let mut confirm = use_state(|| false);
        if !female() {
            return framed(
                self.0,
                Section::Cycle,
                vec![
                    ui::Card::new()
                        .width(Size::fill())
                        .child(
                            ui::EmptyState::new(
                                common::t("settings-cycle-not-female-title"),
                                common::t("settings-cycle-not-female-body"),
                            )
                            .art(ui::EmptyArt::Icon(IconName::Calendar))
                            .action(
                                common::t("settings-body"),
                                Some(IconName::Body),
                                move || nav.write().push(Route::Settings(Some(Section::Body))),
                            ),
                        )
                        .into_element(),
                ],
            );
        }
        let Some(current) = settings() else {
            return framed(
                self.0,
                Section::Cycle,
                vec![note(common::t("settings-unreadable"))],
            );
        };
        let on = current.tracking == Some(Toggle::On);
        // Changes apply to the settings as stored when pressed.
        let apply = {
            let shell = shell.clone();
            move |change: &dyn Fn(&mut CycleSettings)| {
                let wellbeing = shell.core().wellbeing();
                let mut stored = match wellbeing.cycle_settings() {
                    Ok(stored) => stored,
                    Err(err) => return report(&err),
                };
                change(&mut stored);
                match wellbeing.set_cycle_settings(&stored) {
                    Ok(()) => shell.haptic(Haptic::Selection),
                    Err(err) => report(&err),
                }
            }
        };
        let toggle = apply.clone();
        let mut children = group(
            "settings-cycle-tracking",
            vec![
                ui::ListRow::new(common::t("settings-cycle-track"))
                    .subtitle(common::t("settings-cycle-track-detail"))
                    .trailing(ui::Trailing::Switch(on))
                    .on_press(move || {
                        toggle(&|stored: &mut CycleSettings| {
                            stored.tracking = Some(if stored.tracking == Some(Toggle::On) {
                                Toggle::Off
                            } else {
                                Toggle::On
                            });
                        });
                    }),
            ],
        );
        if on {
            let cycle = current.typical_cycle_days.unwrap_or(28);
            let period = current.typical_period_days.unwrap_or(5);
            let lengths = |value: u8,
                           range: std::ops::RangeInclusive<u8>,
                           label: &str,
                           get: fn(&CycleSettings) -> u8,
                           set: fn(&mut CycleSettings, u8)| {
                let apply = apply.clone();
                let apply_up = apply.clone();
                let low = *range.start();
                let high = *range.end();
                ui::NumberStepper::new(
                    common::t(label),
                    crate::format::integer(i64::from(value)),
                    common::t("settings-reminder-days"),
                )
                .at_min(value <= low)
                .at_max(value >= high)
                .on_decrement(move || {
                    apply(&|stored: &mut CycleSettings| {
                        let value = get(stored);
                        set(stored, value.saturating_sub(1).max(low));
                    });
                })
                .on_increment(move || {
                    apply_up(&|stored: &mut CycleSettings| {
                        let value = get(stored);
                        set(stored, (value + 1).min(high));
                    });
                })
                .into_element()
            };
            children.push(lengths(
                cycle,
                CYCLE_DAYS,
                "settings-cycle-length",
                |settings| settings.typical_cycle_days.unwrap_or(28),
                |settings, days| {
                    settings.typical_cycle_days = Some(days);
                },
            ));
            children.push(lengths(
                period,
                PERIOD_DAYS,
                "settings-cycle-period",
                |settings| settings.typical_period_days.unwrap_or(5),
                |settings, days| {
                    settings.typical_period_days = Some(days);
                },
            ));
            children.push(note(common::t("settings-cycle-lengths-note")));
            let adjust = current.adjust_training == Some(Toggle::On);
            let adjust_apply = apply;
            let flip = |stored: &mut CycleSettings| {
                stored.adjust_training = Some(if stored.adjust_training == Some(Toggle::On) {
                    Toggle::Off
                } else {
                    Toggle::On
                });
            };
            children.extend(group(
                "settings-cycle-training",
                vec![
                    ui::ListRow::new(common::t("settings-cycle-adjust"))
                        .subtitle(common::t("settings-cycle-adjust-detail"))
                        .trailing(ui::Trailing::Switch(adjust))
                        .on_press(move || adjust_apply(&flip)),
                    ui::ListRow::new(common::t("settings-cycle-open"))
                        .leading(ui::Leading::Icon(IconName::Calendar))
                        .trailing(ui::Trailing::Chevron)
                        .on_press(move || nav.write().push(Route::Cycle)),
                ],
            ));
        }
        children.push(note(common::t("settings-cycle-privacy")));
        children.push(
            ui::Button::destructive(common::t("settings-cycle-erase"))
                .size(ui::ButtonSize::Medium)
                .expanded()
                .icon(IconName::Trash)
                .on_press(move || confirm.set(true))
                .into_element(),
        );
        if confirm() {
            let erase = shell;
            children.push(
                ui::Dialog::new(
                    common::t("settings-cycle-erase-title"),
                    common::t("settings-cycle-erase-body"),
                    common::t("settings-cycle-erase"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Trash)
                .on_confirm(move || {
                    confirm.set(false);
                    match erase.core().wellbeing().delete_cycle_data() {
                        Ok(count) => {
                            erase.haptic(Haptic::Success);
                            common::toast(if count == 0 {
                                common::t("settings-cycle-erased-zero")
                            } else {
                                t!("settings-cycle-erased", count = i64::from(count))
                            });
                        }
                        Err(err) => report(&err),
                    }
                })
                .cancel(common::t("action-cancel"), move || confirm.set(false))
                .into_element(),
            );
        }
        framed(self.0, Section::Cycle, children)
    }
}

/// The cycle screen: where today falls, the next period's window and the
/// estimated fertile window (always as an estimate); off, what turns it
/// on.
#[derive(Clone, PartialEq)]
pub struct CycleScreen;

impl Component for CycleScreen {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let cycle = use_data(|core| core.wellbeing().cycle());
        let mut children = vec![nav_bar(common::t("settings-cycle")).into_element()];
        match &*cycle.read() {
            myos_app::Screen::Ready(view) => {
                let today = view.today;
                let mut card = ui::Card::new().width(Size::fill()).child(
                    ui::Text::new(common::t(today.state.message_id())).role(ui::TextRole::Title2),
                );
                if let Some(day) = today.cycle_day {
                    card = card.child(
                        ui::Text::new(t!("settings-cycle-day", day = i64::from(day)))
                            .role(ui::TextRole::Body)
                            .tone(ui::Tone::Muted),
                    );
                }
                children.push(card.into_element());
                match view.outlook {
                    Outlook::Forecast(forecast) => children.push(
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
                                ui::Text::new(if forecast.cycles == 0 {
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
                                })
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Muted),
                            )
                            .into_element(),
                    ),
                    Outlook::None(reason) => children.push(note(common::t(reason.message_id()))),
                }
                match view.fertile {
                    FertileOutlook::Estimate(window) => children.push(
                        ui::Card::new()
                            .outlined()
                            .width(Size::fill())
                            .child(
                                ui::Text::new(common::t(crate::messages::FERTILE_LABELS[0]))
                                    .role(ui::TextRole::Tag)
                                    .tone(ui::Tone::Muted),
                            )
                            .child(
                                ui::Text::new(crate::format::day_span(window.from, window.to))
                                    .role(ui::TextRole::BodyStrong),
                            )
                            .child(
                                ui::Text::new(common::t(window.explanation.message_id()))
                                    .role(ui::TextRole::Detail)
                                    .tone(ui::Tone::Muted),
                            )
                            .into_element(),
                    ),
                    FertileOutlook::Unavailable(reason) => {
                        children.push(note(common::t(reason.message_id())));
                    }
                }
            }
            myos_app::Screen::Empty(_) => children.push(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        ui::EmptyState::new(
                            common::t("settings-cycle-off-title"),
                            common::t("settings-cycle-off-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Calendar))
                        .action(
                            common::t("settings-cycle"),
                            Some(IconName::Settings),
                            move || nav.write().open_settings(Some(Section::Cycle)),
                        ),
                    )
                    .into_element(),
            ),
            myos_app::Screen::Failed(error) => children.push(common::failed(error, None)),
        }
        page(children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_read_as_half_sets() {
        let range = VolumeRange::from_milli(8_000, 12_500, 18_000).expect("ordered");
        assert!(range_text(range).contains('8'));
        assert_eq!(sets(12_500), crate::format::decimal(12.5));
        assert_eq!(
            author(
                RangeSource::Reference(myos_core::ranges::RangeModel::default()),
                &[]
            ),
            None
        );
    }
}
