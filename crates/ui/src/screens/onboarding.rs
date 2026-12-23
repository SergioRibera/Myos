//! Onboarding: O1 welcome, O2 goal, O3 what you train, O3b starting point,
//! O4 equipment, O5 body (optional), O6 connect (optional; each permission
//! explained before the system asks).

use std::cell::RefCell;
use std::rc::Rc;

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::settings::{OnboardingStep, StartingPoint};
use myos_app::{Action, Observable};
use myos_core::body::{BodyMeasurement, MeasurementKind, MeasurementMethod, MeasurementSource};
use myos_core::equipment::{Equipment, EquipmentItem, EquipmentProfile};
use myos_core::exercise::Modality;
use myos_core::profile::{Goal, GoalPeriod, Level, Profile, Sex, TrainingHabits};
use myos_core::units::Length;
use myos_uikit::{self as ui, IconName, TextRoleExt};

use super::common;
use super::suggestion::goal_name;
use crate::context::{Shell, use_data, use_observable, use_shell};
use crate::platform::Haptic;

/// The onboarding flow, starting at the first step not passed yet.
#[derive(Clone, PartialEq)]
pub struct Onboarding {
    first: OnboardingStep,
}

impl Onboarding {
    /// Onboarding from `first`.
    #[must_use]
    pub const fn new(first: OnboardingStep) -> Self {
        Self { first }
    }
}

/// Goals offered, with their icon and detail, in Penpot O2's order (Ganar
/// músculo, Perder grasa, Recomposición, Rendimiento, Salud general) with
/// strength and endurance next to their closest goal.
pub const GOALS: [(Goal, IconName, &str); 7] = [
    (
        Goal::Hypertrophy,
        IconName::Dumbbell,
        "goal-hypertrophy-detail",
    ),
    (Goal::Strength, IconName::Bolt, "goal-strength-detail"),
    (Goal::FatLoss, IconName::Flame, "goal-fat-loss-detail"),
    (
        Goal::Recomposition,
        IconName::Swap,
        "goal-recomposition-detail",
    ),
    (Goal::Endurance, IconName::Heart, "goal-endurance-detail"),
    (Goal::Performance, IconName::Run, "goal-performance-detail"),
    (Goal::Health, IconName::Profile, "goal-health-detail"),
];

/// Equipment choices of O4: each sets the pieces it stands for.
pub const EQUIPMENT: [(&str, &[Equipment]); 9] = [
    (
        "onboarding-equipment-gym",
        &[
            Equipment::Barbell,
            Equipment::Dumbbell,
            Equipment::Kettlebell,
            Equipment::Cable,
            Equipment::Machine,
            Equipment::Bands,
            Equipment::EzCurlBar,
            Equipment::PullUpBar,
            Equipment::Bench,
            Equipment::MedicineBall,
            Equipment::ExerciseBall,
        ],
    ),
    ("equipment-dumbbell", &[Equipment::Dumbbell]),
    (
        "onboarding-equipment-barbell",
        &[Equipment::Barbell, Equipment::EzCurlBar],
    ),
    ("equipment-pull-up-bar", &[Equipment::PullUpBar]),
    ("equipment-bands", &[Equipment::Bands]),
    ("equipment-kettlebell", &[Equipment::Kettlebell]),
    ("equipment-bench", &[Equipment::Bench]),
    (
        "onboarding-equipment-machines",
        &[Equipment::Machine, Equipment::Cable],
    ),
    ("equipment-pool", &[Equipment::Pool]),
];

/// The step after `step`.
fn next_of(step: OnboardingStep) -> Option<OnboardingStep> {
    let at = OnboardingStep::ALL.iter().position(|item| *item == step)?;
    OnboardingStep::ALL.get(at + 1).copied()
}

/// Mark `step` passed and move on.
fn pass(shell: &Shell, mut current: State<OnboardingStep>, step: OnboardingStep) {
    match shell.core().settings().pass_step(step) {
        Ok(_) => {
            if let Some(next) = next_of(step) {
                current.set(next);
            }
        }
        Err(err) => common::report(shell, "onboarding step not saved", &err),
    }
}

/// The frame of every step but the welcome: back, progress, skip, title,
/// content, and the bottom button.
/// The body map the welcome and DB8's brand panel show: a few muscles
/// lit at different levels.
fn sample_map() -> ui::MuscleMapState {
    ui::MuscleMapState::default()
        .with(ui::BodyRegion::Chest, ui::RegionState::Load(3))
        .with(ui::BodyRegion::FrontDeltoids, ui::RegionState::Load(2))
        .with(ui::BodyRegion::LateralDeltoids, ui::RegionState::Load(2))
        .with(ui::BodyRegion::Biceps, ui::RegionState::Load(2))
        .with(ui::BodyRegion::Abs, ui::RegionState::Load(1))
        .with(ui::BodyRegion::Quadriceps, ui::RegionState::Load(3))
        .with(ui::BodyRegion::Forearms, ui::RegionState::Load(1))
}

/// DB8's left panel: the logo, the body map, what Myos does and that it
/// works offline.
fn brand_panel() -> Element {
    let palette = ui::use_theme().palette;
    rect()
        .width(Size::percent(43.))
        .height(Size::fill())
        .background(palette.sidebar)
        .padding((56., 64.))
        .content(Content::flex())
        .spacing(ui::Space::XL)
        .child(ui::Logo::new(38.))
        .child(
            rect()
                .width(Size::fill())
                .height(Size::flex(1.))
                .center()
                .child(
                    ui::MuscleMap::new(ui::BodyView::Front)
                        .state(sample_map())
                        .width(Size::px(260.))
                        .height(Size::px(500.)),
                ),
        )
        .child(ui::Text::new(common::t("welcome-title")).role(ui::TextRole::Title1))
        .child(
            ui::Text::new(common::t("welcome-offline"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted),
        )
        .into_element()
}

/// DB8: the brand panel on the left, the step's column on the right.
fn desktop_frame(column: Element) -> Element {
    let palette = ui::use_theme().palette;
    rect()
        .expanded()
        .horizontal()
        .content(Content::flex())
        .background(palette.ground)
        .child(brand_panel())
        .child(
            rect().width(Size::flex(1.)).height(Size::fill()).child(
                ScrollView::new().child(
                    rect().width(Size::fill()).padding((64., 80.)).child(
                        rect()
                            .width(Size::fill())
                            .max_width(Size::px(560.))
                            .spacing(ui::Space::LG)
                            .child(column),
                    ),
                ),
            ),
        )
        .into_element()
}

fn frame(
    step: OnboardingStep,
    mut current: State<OnboardingStep>,
    title: String,
    subtitle: String,
    content: Vec<Element>,
    skip: Option<ui::Action>,
    footer: Element,
) -> Element {
    let index = OnboardingStep::ALL
        .iter()
        .position(|item| *item == step)
        .unwrap_or(1)
        .saturating_sub(1);
    let previous = step.previous();
    let class = ui::use_width_class();
    let gutter = class.gutter();
    let bar = rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::Center)
        .content(Content::flex())
        .spacing(ui::Space::MD)
        .child(
            ui::IconButton::new(IconName::Back, common::t("action-back"))
                .enabled(previous.is_some())
                .on_press(move || {
                    if let Some(previous) = previous {
                        current.set(previous);
                    }
                }),
        )
        .child(rect().width(Size::flex(1.)).child(ui::StepProgress::new(
            6,
            index,
            t!(
                "onboarding-step-of",
                current = (index + 1) as i64,
                total = 6
            ),
        )))
        .maybe_child(skip.map(|skip| {
            ui::Button::plain(common::t("action-skip"))
                .size(ui::ButtonSize::Small)
                .on_press(skip)
        }));
    if class == ui::WidthClass::Expanded {
        return desktop_frame(
            rect()
                .width(Size::fill())
                .spacing(ui::Space::LG)
                .child(bar)
                .child(
                    ui::Text::new(
                        t!(
                            "onboarding-step-of",
                            current = (index + 1) as i64,
                            total = 6
                        )
                        .to_uppercase(),
                    )
                    .role(ui::TextRole::Tag)
                    .tone(ui::Tone::Muted),
                )
                .child(ui::Text::new(title).role(ui::TextRole::Display))
                .child(
                    ui::Text::new(subtitle)
                        .role(ui::TextRole::Body)
                        .tone(ui::Tone::Muted),
                )
                .children(content)
                .child(
                    rect()
                        .width(Size::fill())
                        .padding((ui::Space::MD, 0., 0., 0.))
                        .spacing(ui::Space::MD)
                        .child(footer)
                        .child(
                            ui::Text::new(common::t("onboarding-keys-hint"))
                                .role(ui::TextRole::Caption)
                                .tone(ui::Tone::Muted)
                                .align(TextAlign::Center)
                                .width(Size::fill()),
                        ),
                )
                .into_element(),
        );
    }
    rect()
        .expanded()
        .background(ui::use_theme().palette.ground)
        .content(Content::flex())
        .child(
            ScrollView::new().height(Size::flex(1.)).child(
                ui::SafeArea::new(ui::Edges::TOP).child(
                    rect()
                        .width(Size::fill())
                        .max_width(Size::px(560.))
                        .padding((ui::Space::LG, gutter))
                        .spacing(ui::Space::LG)
                        .child(bar)
                        .child(ui::Text::new(title).role(ui::TextRole::Title1))
                        .child(
                            ui::Text::new(subtitle)
                                .role(ui::TextRole::Body)
                                .tone(ui::Tone::Muted),
                        )
                        .children(content),
                ),
            ),
        )
        .child(
            ui::SafeArea::new(ui::Edges::BOTTOM).child(
                rect()
                    .width(Size::fill())
                    .max_width(Size::px(560.))
                    .padding((ui::Space::MD, gutter, ui::Space::LG, gutter))
                    .child(footer),
            ),
        )
        .into_element()
}

fn continue_button(on_press: impl FnMut() + 'static, enabled: bool) -> Element {
    step_button(common::t("action-continue"), on_press, enabled)
}

/// A step's main button. Enter presses it too while it is enabled and no
/// control reached with the keyboard holds the focus (DB8: "Enter para
/// continuar").
fn step_button(label: String, on_press: impl FnMut() + 'static, enabled: bool) -> Element {
    let on_press = Rc::new(RefCell::new(on_press));
    let on_enter = Rc::clone(&on_press);
    rect()
        .width(Size::fill())
        .on_global_key_down(move |event: Event<KeyboardEventData>| {
            if enabled
                && event.key == Key::Named(NamedKey::Enter)
                && ui::keys_free_for_screen()
                && let Ok(mut on_enter) = on_enter.try_borrow_mut()
            {
                on_enter();
            }
        })
        .child(
            ui::Button::primary(label)
                .size(ui::ButtonSize::Large)
                .expanded()
                .enabled(enabled)
                .on_press(move || {
                    if let Ok(mut on_press) = on_press.try_borrow_mut() {
                        on_press();
                    }
                }),
        )
        .into_element()
}

impl Component for Onboarding {
    fn render(&self) -> impl IntoElement {
        let first = self.first;
        let mut current = use_state(move || first);
        // The system back and Escape go to the previous step (the welcome
        // has none: the system's own back).
        crate::back::use_back(move || {
            let previous = current.peek().previous();
            previous.is_some_and(|previous| {
                current.set(previous);
                true
            })
        });
        // Signed in to an account onboarded before: once its goal has
        // synced down, the app opens instead of asking again.
        let shell = use_shell();
        let revision = crate::context::use_revision();
        use_side_effect(move || {
            let _seen = *revision.read();
            if let Err(err) = shell.core().settings().adopt_account_onboarding() {
                log::warn!("onboarding of the account not adopted: {err}");
            }
        });
        let step = current();
        match step {
            OnboardingStep::Welcome => Welcome(current).into_element(),
            OnboardingStep::Goal => GoalStep(current).into_element(),
            OnboardingStep::Training => TrainingStep(current).into_element(),
            OnboardingStep::StartingPoint => StartStep(current).into_element(),
            OnboardingStep::Equipment => EquipmentStep(current).into_element(),
            OnboardingStep::Body => BodyStep(current).into_element(),
            OnboardingStep::Connect => ConnectStep(current).into_element(),
        }
    }
}

/// O1.
#[derive(Clone, PartialEq)]
struct Welcome(State<OnboardingStep>);

impl Component for Welcome {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let current = self.0;
        let mut signing_in = use_state(|| false);
        let palette = ui::use_theme().palette;
        let map = sample_map();
        let class = ui::use_width_class();
        let gutter = class.gutter();
        let start = shell;
        if class == ui::WidthClass::Expanded {
            // DB8: the brand panel holds the logo and the map.
            let begin = start;
            return rect()
                .expanded()
                .child(desktop_frame(
                    rect()
                        .width(Size::fill())
                        .spacing(ui::Space::LG)
                        .child(
                            ui::Text::new(common::t("welcome-desk-title"))
                                .role(ui::TextRole::Display),
                        )
                        .child(
                            ui::Text::new(common::t("welcome-body"))
                                .role(ui::TextRole::Body)
                                .tone(ui::Tone::Muted),
                        )
                        .child(
                            ui::Button::primary(common::t("welcome-start"))
                                .size(ui::ButtonSize::Large)
                                .expanded()
                                .on_press(move || {
                                    pass(&begin, current, OnboardingStep::Welcome);
                                }),
                        )
                        .child(
                            ui::Button::plain(common::t("welcome-have-account"))
                                .on_press(move || signing_in.set(true)),
                        )
                        .child(
                            ui::Text::new(common::t("welcome-not-medical"))
                                .role(ui::TextRole::Caption)
                                .tone(ui::Tone::Subtle),
                        )
                        .into_element(),
                ))
                .maybe_child(signing_in().then(|| WelcomeSignIn(signing_in).into_element()))
                .into_element();
        }
        rect()
            .expanded()
            .background(palette.ground)
            .child(
                ScrollView::new().child(
                    ui::SafeArea::new(ui::Edges::ALL).child(
                        rect()
                            .width(Size::fill())
                            .max_width(Size::px(560.))
                            .padding((ui::Space::XL, gutter))
                            .spacing(ui::Space::LG)
                            .cross_align(Alignment::Center)
                            .child(ui::Logo::new(38.))
                            .child(
                                ui::MuscleMap::new(ui::BodyView::Front)
                                    .state(map)
                                    .width(Size::px(190.))
                                    .height(Size::px(364.)),
                            )
                            .child(
                                ui::Text::new(common::t("welcome-title"))
                                    .role(ui::TextRole::Display)
                                    .align(TextAlign::Center),
                            )
                            .child(
                                ui::Text::new(common::t("welcome-body"))
                                    .role(ui::TextRole::Body)
                                    .tone(ui::Tone::Muted)
                                    .align(TextAlign::Center),
                            )
                            .child(
                                ui::Button::primary(common::t("welcome-start"))
                                    .size(ui::ButtonSize::Large)
                                    .expanded()
                                    .on_press(move || {
                                        pass(&start, current, OnboardingStep::Welcome);
                                    }),
                            )
                            .child(
                                ui::Button::plain(common::t("welcome-have-account"))
                                    .on_press(move || signing_in.set(true)),
                            )
                            .child(
                                ui::Text::new(common::t("welcome-offline"))
                                    .role(ui::TextRole::Caption)
                                    .tone(ui::Tone::Subtle)
                                    .align(TextAlign::Center),
                            )
                            .child(
                                ui::Text::new(common::t("welcome-not-medical"))
                                    .role(ui::TextRole::Caption)
                                    .tone(ui::Tone::Subtle)
                                    .align(TextAlign::Center),
                            ),
                    ),
                ),
            )
            .maybe_child(signing_in().then(|| WelcomeSignIn(signing_in).into_element()))
            .into_element()
    }
}

/// The sign-in sheet over the welcome screen.
#[derive(Clone, PartialEq)]
struct WelcomeSignIn(State<bool>);

impl Component for WelcomeSignIn {
    fn render(&self) -> impl IntoElement {
        let mut open = self.0;
        // The sign-in sheet closes through the navigation; here it closes
        // the welcome's own flag.
        let nav = crate::context::use_nav();
        use_hook(move || {
            let mut nav = nav;
            nav.write().open(crate::nav::Sheet::SignIn);
        });
        use_side_effect(move || {
            if nav.read().sheet().is_none() {
                open.set(false);
            }
        });
        super::sign_in::SignIn.into_element()
    }
}

/// O2.
#[derive(Clone, PartialEq)]
struct GoalStep(State<OnboardingStep>);

impl Component for GoalStep {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let current = self.0;
        let saved = use_data(|core| core.settings().view().data().and_then(|view| view.goal));
        let mut chosen = use_state(move || saved().map(|goal| goal.goal));
        let mut options: Vec<Element> = GOALS
            .iter()
            .map(|(goal, icon, detail)| {
                let goal = *goal;
                ui::SelectOption::new(*icon, goal_name(goal))
                    .description(common::t(detail))
                    .selected(chosen() == Some(goal))
                    .on_press(move || chosen.set(Some(goal)))
                    .into_element()
            })
            .collect();
        if let Some(goal) = chosen()
            && let Some(text) = super::suggestion::goal_guidance(goal)
        {
            options.push(ui::Banner::new(ui::Signal::Neutral, IconName::Info, text).into_element());
        }
        let save = shell;
        frame(
            OnboardingStep::Goal,
            current,
            common::t("onboarding-goal-title"),
            common::t("onboarding-goal-subtitle"),
            options,
            None,
            continue_button(
                move || {
                    let Some(goal) = chosen() else { return };
                    let level = saved().map_or(Level::Beginner, |period| period.level);
                    let period = GoalPeriod {
                        from: crate::context::today(),
                        goal,
                        level,
                    };
                    match save.core().settings().set_goal(period) {
                        Ok(()) => pass(&save, current, OnboardingStep::Goal),
                        Err(err) => common::report(&save, "goal not saved", &err),
                    }
                },
                chosen().is_some(),
            ),
        )
    }
}

/// O3.
#[derive(Clone, PartialEq)]
struct TrainingStep(State<OnboardingStep>);

const MODALITIES: [(Modality, IconName); 4] = [
    (Modality::Strength, IconName::Dumbbell),
    (Modality::Cardio, IconName::Run),
    (Modality::Calisthenics, IconName::Calibration),
    (Modality::Swimming, IconName::Swim),
];

/// Width of a kind tile that is not its name: 14 px inset, 40 px icon,
/// 10 px gap, the name, 2 px to the 22 px check, 12 px inset (Penpot
/// `tipo / Fuerza`: the name runs from 64 px up to the check at 137 px).
const TILE_CHROME: f32 = 14. + 40. + 10. + 2. + 22. + 12.;

const LEVELS: [(Level, &str); 3] = [
    (Level::Beginner, "level-beginner-detail"),
    (Level::Intermediate, "level-intermediate-detail"),
    (Level::Advanced, "level-advanced-detail"),
];

impl Component for TrainingStep {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let current = self.0;
        let stored = use_data(|core| core.settings().habits().unwrap_or_default());
        let saved = use_data(|core| core.settings().view().data().and_then(|view| view.goal));
        let mut habits = use_state(move || *stored.read());
        let mut level = use_state(move || saved().map(|goal| goal.level));
        let mut grid_width = use_state(|| None::<f32>);
        let mut widest_name = use_state(|| None::<f32>);
        let palette = ui::use_theme().palette;
        let now = *habits.read();
        let tiles: Vec<Element> = MODALITIES
            .iter()
            .map(|(modality, icon)| {
                let modality = *modality;
                let on = now.modalities.contains(modality);
                // Penpot `tipo / Fuerza`: 171 x 82, icon tile, name and
                // the check on one row; taller only with larger text.
                let check = if on {
                    rect()
                        .width(Size::px(22.))
                        .height(Size::px(22.))
                        .center()
                        .corner_radius(11.)
                        .background(palette.ink)
                        .child(
                            ui::Icon::new(IconName::Check)
                                .size(14.)
                                .weight(2.4)
                                .color(palette.ground),
                        )
                } else {
                    rect()
                        .width(Size::px(22.))
                        .height(Size::px(22.))
                        .corner_radius(11.)
                        .border(
                            Border::new()
                                .fill(palette.ink_subtle)
                                .width(1.5)
                                .alignment(BorderAlignment::Inner),
                        )
                };
                rect()
                    .width(Size::flex(1.))
                    .padding((21., 12., 21., 14.))
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .corner_radius(20.)
                    .background(if on {
                        palette.surface_raised
                    } else {
                        palette.surface
                    })
                    .border(
                        Border::new()
                            .fill(if on { palette.ink } else { palette.line })
                            .width(if on { 1.5 } else { 1. })
                            .alignment(BorderAlignment::Inner),
                    )
                    .a11y_role(AccessibilityRole::CheckBox)
                    .a11y_focusable(true)
                    .a11y_builder(move |node| node.set_toggled(on.into()))
                    .on_press(move |_| {
                        let mut habits = habits.write();
                        let mut set = myos_core::code::CodeSet::default();
                        for kind in habits.modalities.iter() {
                            if kind != modality {
                                set.insert(kind);
                            }
                        }
                        if !on {
                            set.insert(modality);
                        }
                        habits.modalities = set;
                    })
                    .child(
                        rect()
                            .width(Size::px(40.))
                            .height(Size::px(40.))
                            .margin((0., 10., 0., 0.))
                            .center()
                            .corner_radius(14.)
                            .background(palette.ground)
                            .child(ui::Icon::new(*icon).size(22.).color(if on {
                                palette.accent
                            } else {
                                palette.ink_muted
                            })),
                    )
                    .child(
                        label()
                            .width(Size::flex(1.))
                            .text(crate::format::modality(modality))
                            .text_role(ui::TextRole::BodyStrong)
                            .font_weight(800)
                            .color(palette.ink),
                    )
                    .child(rect().margin((0., 0., 0., 2.)).child(check))
                    .into_element()
            })
            .collect();
        // Two tiles a row while the longest name fits beside its icon and
        // check (measured: the grid's width and the names at their natural
        // width); one a row otherwise, so no name breaks inside a word.
        let per_row = match (*grid_width.read(), *widest_name.read()) {
            (Some(width), Some(name)) if name > (width - ui::Space::SM) / 2. - TILE_CHROME => 1,
            _ => 2,
        };
        let probe = rect()
            .position(Position::new_absolute())
            .opacity(0.)
            .on_sized(move |e: Event<SizedEventData>| {
                widest_name.set_if_modified(Some(e.area.width()));
            })
            .children(MODALITIES.iter().map(|(modality, _)| {
                label()
                    .text(crate::format::modality(*modality))
                    .text_role(ui::TextRole::BodyStrong)
                    .font_weight(800)
                    .max_lines(1)
                    .into_element()
            }));
        let grid = rect()
            .width(Size::fill())
            .spacing(10.)
            .on_sized(move |e: Event<SizedEventData>| {
                grid_width.set_if_modified(Some(e.area.width()));
            })
            .children(tiles.chunks(per_row).map(|line| {
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::SM)
                    .children(line.to_vec())
                    .into_element()
            }))
            .child(probe);
        let mut rows = vec![grid.into_element()];
        rows.push(ui::SectionHeader::new(common::t("onboarding-days")).into_element());
        rows.push(
            ui::NumberPicker::new(
                TrainingHabits::DAYS.map(u32::from),
                Some(u32::from(now.days_per_week)),
                common::t("onboarding-days"),
            )
            .on_select(move |days: u32| {
                habits.write().days_per_week = u8::try_from(days).unwrap_or(3);
            })
            .into_element(),
        );
        rows.push(ui::SectionHeader::new(common::t("onboarding-level")).into_element());
        for (option, detail) in LEVELS {
            rows.push(
                ui::SelectOption::new(IconName::Progress, crate::format::level(option))
                    .description(common::t(detail))
                    .selected(level() == Some(option))
                    .on_press(move || level.set(Some(option)))
                    .into_element(),
            );
        }
        let save = shell;
        frame(
            OnboardingStep::Training,
            current,
            common::t("onboarding-training-title"),
            common::t("onboarding-training-subtitle"),
            rows,
            None,
            continue_button(
                move || {
                    let Some(level) = level() else { return };
                    let settings = save.core().settings();
                    let goal = settings.view().data().and_then(|view| view.goal);
                    let period = GoalPeriod {
                        from: crate::context::today(),
                        goal: goal.map_or(Goal::Health, |goal| goal.goal),
                        level,
                    };
                    let result = settings
                        .set_habits(*habits.read())
                        .and_then(|()| settings.set_goal(period));
                    match result {
                        Ok(()) => pass(&save, current, OnboardingStep::Training),
                        Err(err) => common::report(&save, "training habits not saved", &err),
                    }
                },
                level().is_some() && !now.modalities.is_empty(),
            ),
        )
    }
}

/// O3b.
#[derive(Clone, PartialEq)]
struct StartStep(State<OnboardingStep>);

const STARTS: [(StartingPoint, IconName, &str, &str); 4] = [
    (
        StartingPoint::Continuous,
        IconName::Dumbbell,
        "start-continuous",
        "start-continuous-detail",
    ),
    (
        StartingPoint::Returning,
        IconName::Timer,
        "start-returning",
        "start-returning-detail",
    ),
    (
        StartingPoint::Beginner,
        IconName::Profile,
        "start-beginner",
        "start-beginner-detail",
    ),
    (
        StartingPoint::Injury,
        IconName::Alert,
        "start-injury",
        "start-injury-detail",
    ),
];

impl Component for StartStep {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let current = self.0;
        let stored = use_data(|core| core.settings().starting_point().ok().flatten());
        let mut chosen = use_state(move || *stored.read());
        let mut content: Vec<Element> = STARTS
            .iter()
            .map(|(point, icon, title, detail)| {
                let point = *point;
                ui::SelectOption::new(*icon, common::t(title))
                    .description(common::t(detail))
                    .selected(chosen() == Some(point))
                    .on_press(move || chosen.set(Some(point)))
                    .into_element()
            })
            .collect();
        if chosen().is_some_and(StartingPoint::calibrates) {
            let palette = ui::use_theme().palette;
            content.push(
                rect()
                    .width(Size::fill())
                    .padding(ui::Space::LG)
                    .corner_radius(20.)
                    .border(Border::new().fill(palette.deficit).width(1.5))
                    .spacing(ui::Space::SM)
                    .child(
                        ui::Text::new(common::t("start-calibration-title").to_uppercase())
                            .role(ui::TextRole::Tag)
                            .tone(ui::Tone::Deficit),
                    )
                    .child(
                        ui::Text::new(if chosen() == Some(StartingPoint::Injury) {
                            common::t("start-calibration-injury")
                        } else {
                            common::t("start-calibration-body")
                        })
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                    )
                    .into_element(),
            );
        }
        let save = shell;
        frame(
            OnboardingStep::StartingPoint,
            current,
            common::t("onboarding-start-title"),
            common::t("onboarding-start-subtitle"),
            content,
            None,
            continue_button(
                move || {
                    let Some(point) = chosen() else { return };
                    match save.core().settings().set_starting_point(point) {
                        Ok(()) => pass(&save, current, OnboardingStep::StartingPoint),
                        Err(err) => common::report(&save, "starting point not saved", &err),
                    }
                },
                chosen().is_some(),
            ),
        )
    }
}

/// O4.
#[derive(Clone, PartialEq)]
struct EquipmentStep(State<OnboardingStep>);

impl Component for EquipmentStep {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let current = self.0;
        let stored = use_data(|core| {
            core.settings()
                .view()
                .data()
                .and_then(|view| view.equipment.first().cloned())
        });
        let mut pieces = use_state(move || {
            stored
                .read()
                .as_ref()
                .map(|(_, profile)| profile.available())
                .unwrap_or_default()
        });
        let mut none = use_state(|| false);
        let have = *pieces.read();
        let mut chips: Vec<Element> = EQUIPMENT
            .iter()
            .map(|(label, items)| {
                let items: Vec<Equipment> = items.to_vec();
                let on = items.iter().all(|item| have.contains(*item));
                ui::Chip::new(common::t(label))
                    .kind(if on {
                        ui::ChipKind::Selected
                    } else {
                        ui::ChipKind::Neutral
                    })
                    .icon(if on { IconName::Check } else { IconName::Plus })
                    .on_press(move || {
                        none.set(false);
                        let mut set = *pieces.read();
                        if on {
                            set = set.iter().filter(|item| !items.contains(item)).collect();
                        } else {
                            for item in &items {
                                set.insert(*item);
                            }
                        }
                        pieces.set(set);
                    })
                    .into_element()
            })
            .collect();
        chips.push(
            ui::Chip::new(common::t("equipment-none"))
                .kind(if none() {
                    ui::ChipKind::Selected
                } else {
                    ui::ChipKind::Neutral
                })
                .on_press(move || {
                    none.toggle();
                    pieces.set(myos_core::equipment::EquipmentSet::default());
                })
                .into_element(),
        );
        // One group that wraps: as many chips per line as the column fits.
        let mut rows = vec![
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::SM))
                .spacing(ui::Space::SM)
                .children(chips)
                .into_element(),
        ];
        rows.push(
            ui::Banner::new(
                ui::Signal::Neutral,
                IconName::Info,
                common::t("onboarding-equipment-note"),
            )
            .into_element(),
        );
        let save = shell;
        let existing = stored.read().as_ref().map(|(id, _)| *id);
        frame(
            OnboardingStep::Equipment,
            current,
            common::t("onboarding-equipment-title"),
            common::t("onboarding-equipment-subtitle"),
            rows,
            None,
            continue_button(
                move || {
                    let profile = EquipmentProfile {
                        name: common::t("onboarding-equipment-profile"),
                        is_default: true,
                        items: pieces
                            .read()
                            .iter()
                            .map(|equipment| EquipmentItem {
                                equipment,
                                max_load: None,
                            })
                            .collect(),
                    };
                    let settings = save.core().settings();
                    let result = match existing {
                        Some(id) => settings.update_equipment(id, &profile),
                        None => settings.add_equipment(&profile).map(|_| ()),
                    };
                    match result {
                        Ok(()) => pass(&save, current, OnboardingStep::Equipment),
                        Err(err) => common::report(&save, "equipment not saved", &err),
                    }
                },
                none() || !have.is_empty(),
            ),
        )
    }
}

/// O5.
#[derive(Clone, PartialEq)]
struct BodyStep(State<OnboardingStep>);

impl Component for BodyStep {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let current = self.0;
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let weight = use_state(String::new);
        let height = use_state(String::new);
        let year = use_state(String::new);
        let mut sex = use_state(|| None::<Sex>);
        let mut error = use_state(|| None::<String>);
        let units = units();
        let mass_label = crate::format::mass_label(units);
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
        let content = vec![
            ui::TextField::new(weight)
                .label(t!("onboarding-body-weight", unit = mass_label))
                .placeholder(common::t("onboarding-body-weight-hint"))
                .into_element(),
            ui::TextField::new(height)
                .label(common::t("onboarding-body-height"))
                .placeholder(common::t("onboarding-body-height-hint"))
                .into_element(),
            ui::TextField::new(year)
                .label(common::t("onboarding-body-year"))
                .placeholder(common::t("onboarding-body-year-hint"))
                .error(error.read().clone())
                .into_element(),
            ui::SectionHeader::new(common::t("onboarding-body-sex")).into_element(),
            ui::SegmentedControl::new(sexes, sex_index)
                .on_select(move |index: usize| {
                    sex.set(match index {
                        0 => Some(Sex::Female),
                        1 => Some(Sex::Male),
                        _ => Some(Sex::Other),
                    });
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
        let skip_shell = shell.clone();
        let save = shell;
        frame(
            OnboardingStep::Body,
            current,
            common::t("onboarding-body-title"),
            common::t("onboarding-body-subtitle"),
            content,
            Some(ui::Action::new(move || {
                pass(&skip_shell, current, OnboardingStep::Body);
            })),
            continue_button(
                move || {
                    let birth_year = year.read().trim().parse::<i16>().ok();
                    let profile = Profile {
                        birth_year,
                        sex: sex(),
                        height: crate::format::parse_positive(&height.read()).map(|cm| {
                            Length::from_millimeters((cm * 10.0).round().clamp(0.0, 3_000.0) as u32)
                        }),
                        max_heart_rate: None,
                        resting_heart_rate: None,
                        somatotype: None,
                    };
                    let settings = save.core().settings();
                    if let Err(err) = settings.set_profile(&profile) {
                        log::info!("profile refused: {err}");
                        error.set(Some(common::t("onboarding-body-year-error")));
                        save.haptic(Haptic::Warning);
                        return;
                    }
                    if let Some(mass) = crate::format::parse_positive(&weight.read())
                        .and_then(|value| units.parse_mass(value))
                    {
                        let measurement = BodyMeasurement {
                            kind: MeasurementKind::Weight,
                            side: None,
                            method: MeasurementMethod::Unspecified,
                            value: i64::from(mass.grams()),
                            measured_at: save.core().now(),
                            day: save.core().today(),
                            source: MeasurementSource::Manual,
                            note: None,
                        };
                        if let Err(err) = save.core().body().record(&measurement) {
                            common::report(&save, "weight not saved", &err);
                            return;
                        }
                    }
                    pass(&save, current, OnboardingStep::Body);
                },
                true,
            ),
        )
    }
}

/// O6.
#[derive(Clone, PartialEq)]
struct ConnectStep(State<OnboardingStep>);

impl Component for ConnectStep {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let strava_offered = super::strava::use_strava_offered();
        let current = self.0;
        let health = use_data(|core| core.health().availability());
        let reminders = use_data(|core| core.reminders().view().data().map(|view| view.permission));
        let (health_action, health_state) = use_observable(|| Observable::new(Action::Idle));
        let (notify_action, notify_state) = use_observable(|| Observable::new(Action::Idle));
        let mut content = Vec::new();
        let available = matches!(health(), myos_app::health::HealthAvailability::Available);
        let health_button = {
            let core = shell.core().clone();
            let action = health_action;
            match &*health_state.read() {
                Action::Done => ui::Button::secondary(common::t("connect-done"))
                    .size(ui::ButtonSize::Medium)
                    .icon(IconName::Check)
                    .enabled(false),
                state => ui::Button::secondary(common::t("connect-allow"))
                    .size(ui::ButtonSize::Medium)
                    .loading(matches!(state, Action::Running))
                    .enabled(available)
                    .on_press(move || {
                        core.perform(&action, |app| {
                            app.health().request_access()?;
                            app.health().import().map(|_| ())
                        });
                    }),
            }
        };
        content.push(
            ui::ListRow::new(common::t("connect-health"))
                .subtitle(if available {
                    common::t("connect-health-detail")
                } else {
                    common::t(crate::messages::MessageId::message_id(&health()))
                })
                .leading(ui::Leading::Tile(IconName::Heart, ui::Signal::Neutral))
                .trailing(ui::Trailing::Element(health_button.into_element()))
                .into_element(),
        );
        if strava_offered {
            content
                .push(super::strava::StravaCard(super::strava::Place::Onboarding).into_element());
        }
        let notify_button = {
            let core = shell.core().clone();
            let action = notify_action;
            let granted = matches!(
                reminders(),
                Some(myos_app::platform::NotificationPermission::Granted)
            );
            if granted || matches!(&*notify_state.read(), Action::Done) {
                ui::Button::secondary(common::t("connect-done"))
                    .size(ui::ButtonSize::Medium)
                    .icon(IconName::Check)
                    .enabled(false)
            } else {
                ui::Button::secondary(common::t("connect-allow"))
                    .size(ui::ButtonSize::Medium)
                    .loading(matches!(&*notify_state.read(), Action::Running))
                    .on_press(move || {
                        core.perform(&action, |app| {
                            app.reminders().request_permission().map(|_| ())
                        });
                    })
            }
        };
        content.push(
            ui::ListRow::new(common::t("connect-notifications"))
                .subtitle(common::t("connect-notifications-detail"))
                .leading(ui::Leading::Tile(IconName::Bell, ui::Signal::Neutral))
                .trailing(ui::Trailing::Element(notify_button.into_element()))
                .into_element(),
        );
        for state in [&*health_state.read(), &*notify_state.read()] {
            if let Action::Failed(error) = state {
                content.push(
                    ui::Banner::new(
                        ui::Signal::Excess,
                        IconName::Alert,
                        crate::messages::error_text(error),
                    )
                    .into_element(),
                );
            }
        }
        // What health data is asked for: only where something can ask.
        if available || strava_offered {
            content.push(
                ui::Text::new(common::t("connect-privacy"))
                    .role(ui::TextRole::Caption)
                    .tone(ui::Tone::Subtle)
                    .into_element(),
            );
        }
        let skip_shell = shell.clone();
        let done = shell;
        frame(
            OnboardingStep::Connect,
            current,
            common::t("onboarding-connect-title"),
            common::t("onboarding-connect-subtitle"),
            content,
            Some(ui::Action::new(move || {
                pass(&skip_shell, current, OnboardingStep::Connect);
            })),
            step_button(
                common::t("onboarding-see-map"),
                move || {
                    pass(&done, current, OnboardingStep::Connect);
                    done.haptic(Haptic::Success);
                },
                true,
            ),
        )
    }
}
