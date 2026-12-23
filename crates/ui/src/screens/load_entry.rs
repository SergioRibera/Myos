//! What the weight of a set means for each kind of equipment, the bar and
//! plates calculator, and the effort question in plain words. Shared by the
//! live session and the calibration tests.

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::quantity::Units;
use myos_core::equipment::{Equipment, EquipmentSet};
use myos_core::exercise::Modality;
use myos_core::profile::{EffortScale, MassUnit};
use myos_core::units::Mass;
use myos_uikit::{self as ui, IconName};

use super::common;

/// How the weight of an exercise is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoadKind {
    /// A bar with plates on both sides: everything lifted, bar included.
    Bar,
    /// Dumbbells or kettlebells: what one of them weighs.
    Hand,
    /// A machine or a cable: what the stack or the plates say.
    Machine,
    /// The user's own body: only what is added to it.
    Body,
    /// Anything else: what is lifted.
    Other,
}

impl LoadKind {
    /// The kind of an exercise of `modality` done with `equipment`.
    #[must_use]
    pub fn of(modality: Modality, equipment: EquipmentSet) -> Self {
        let has = |piece| equipment.contains(piece);
        if modality == Modality::Calisthenics {
            Self::Body
        } else if has(Equipment::Barbell) || has(Equipment::EzCurlBar) {
            Self::Bar
        } else if has(Equipment::Dumbbell) || has(Equipment::Kettlebell) {
            Self::Hand
        } else if has(Equipment::Machine) || has(Equipment::Cable) {
            Self::Machine
        } else {
            Self::Other
        }
    }

    /// What the number stands for, in one sentence.
    #[must_use]
    pub fn hint(self) -> String {
        common::t(match self {
            Self::Bar => "load-hint-bar",
            Self::Hand => "load-hint-hand",
            Self::Machine => "load-hint-machine",
            Self::Body => "load-hint-body",
            Self::Other => "load-hint-other",
        })
    }

    /// A light load to try first when nothing is known about the user,
    /// kilograms [convention]: an empty bar, or about the lightest a gym
    /// has.
    #[must_use]
    pub const fn first_try_kg(self) -> f64 {
        match self {
            Self::Bar => 20.0,
            Self::Machine => 10.0,
            Self::Hand | Self::Other => 5.0,
            Self::Body => 0.0,
        }
    }
}

/// Bars offered, in the user's unit, the usual one first.
const fn bars(units: Units) -> [f64; 3] {
    match units.mass {
        MassUnit::Kilogram => [20.0, 15.0, 10.0],
        MassUnit::Pound => [45.0, 35.0, 25.0],
    }
}

/// Step of the plates on one side, in the user's unit.
const fn plate_step(units: Units) -> f64 {
    match units.mass {
        MassUnit::Kilogram => 1.25,
        MassUnit::Pound => 2.5,
    }
}

/// The plates on each side of a `bar` that make `total` (0 when the bar
/// alone weighs as much), in the user's unit.
fn per_side(total: f64, bar: f64) -> f64 {
    ((total - bar) / 2.0).max(0.0)
}

/// What the weight means and, for a bar, its calculator.
#[derive(Clone, PartialEq)]
pub struct LoadHelp {
    kind: LoadKind,
    units: Units,
    load: Option<Mass>,
    on_load: EventHandler<Mass>,
}

impl LoadHelp {
    /// Help for a weight counted as `kind`, now at `load`; the calculator
    /// hands its total to `on_load`.
    #[must_use]
    pub fn new(
        kind: LoadKind,
        units: Units,
        load: Option<Mass>,
        on_load: impl Into<EventHandler<Mass>>,
    ) -> Self {
        Self {
            kind,
            units,
            load,
            on_load: on_load.into(),
        }
    }
}

impl Component for LoadHelp {
    fn render(&self) -> impl IntoElement {
        let units = self.units;
        let mut open = use_state(|| false);
        let mut chosen = use_state(|| 0_usize);
        let hint = ui::Text::new(self.kind.hint())
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted);
        let column = rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .child(hint);
        if self.kind != LoadKind::Bar {
            return column;
        }
        let toggle = ui::Button::ghost(common::t(if open() {
            "load-plates-close"
        } else {
            "load-plates-open"
        }))
        .size(ui::ButtonSize::Medium)
        .icon(IconName::Dumbbell)
        .on_press(move || open.toggle());
        if !open() {
            return column.child(toggle);
        }
        let options = bars(units);
        let bar = options.get(chosen()).copied().unwrap_or(options[0]);
        let total = self.load.map_or(0.0, |load| units.mass(load).value);
        let side = per_side(total, bar);
        let step = plate_step(units);
        let unit = crate::format::mass_label(units);
        let number =
            |value: f64| crate::format::formatter().number(value, istmo_i18n::Fraction::up_to(2));
        let apply = {
            let on_load = self.on_load.clone();
            move |bar: f64, side: f64| {
                if let Some(mass) = units.parse_mass(2.0_f64.mul_add(side, bar)) {
                    on_load.call(mass);
                }
            }
        };
        let (pick, less, more) = (apply.clone(), apply.clone(), apply);
        column
            .child(toggle)
            .child(ui::Text::new(common::t("load-plates-bar")).role(ui::TextRole::BodyStrong))
            .child(
                ui::SegmentedControl::new(
                    options
                        .iter()
                        .map(|bar| format!("{} {unit}", number(*bar)).into())
                        .collect(),
                    chosen(),
                )
                .on_select(move |index: usize| {
                    if let Some(next) = options.get(index) {
                        chosen.set(index);
                        pick(*next, side);
                    }
                }),
            )
            .child(ui::Text::new(common::t("load-plates-side")).role(ui::TextRole::BodyStrong))
            .child(
                ui::Stepper::new(format!("{} {unit}", number(side)))
                    .at_min(side <= 0.0)
                    .on_decrement(move || less(bar, (side - step).max(0.0)))
                    .on_increment(move || more(bar, side + step))
                    .width(Size::fill()),
            )
            .child(
                ui::Text::new(t!(
                    "load-plates-total",
                    bar = number(bar),
                    side = number(side),
                    total = format!("{} {unit}", number(2.0_f64.mul_add(side, bar)))
                ))
                .role(ui::TextRole::BodyStrong)
                .tone(ui::Tone::Accent),
            )
    }
}

/// Fields side by side, or one under the other with large text, where their
/// buttons would run into the numbers.
#[must_use]
pub fn fields(items: Vec<Element>) -> Element {
    let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
    rect()
        .width(Size::fill())
        .spacing(ui::Space::LG)
        .maybe(!stack, |row| row.horizontal().content(Content::flex()))
        .children(items.into_iter().map(|item| {
            rect()
                .width(if stack { Size::fill() } else { Size::flex(1.) })
                .child(item)
                .into_element()
        }))
        .into_element()
}

/// The question behind the effort numbers of `scale`.
#[must_use]
pub fn effort_question(scale: EffortScale) -> String {
    common::t(match scale {
        EffortScale::Rir => "effort-question",
        EffortScale::Rpe => "effort-question-rpe",
    })
}

/// What the chosen option says, or how to answer when none is chosen.
#[must_use]
pub fn effort_meaning(scale: EffortScale, chosen: Option<usize>) -> String {
    let left = chosen.map(|index| match scale {
        EffortScale::Rir => index,
        EffortScale::Rpe => 4_usize.saturating_sub(index),
    });
    match left {
        None => common::t("effort-how"),
        Some(0) => common::t("effort-none-left"),
        Some(left @ 1..=3) => t!(
            "effort-some-left",
            count = i64::try_from(left).unwrap_or(i64::MAX)
        ),
        Some(_) => common::t("effort-many-left"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_equipment_says_how_the_weight_is_counted() {
        let of = |pieces: &[Equipment]| {
            LoadKind::of(Modality::Strength, pieces.iter().copied().collect())
        };
        assert_eq!(of(&[Equipment::Barbell, Equipment::Bench]), LoadKind::Bar);
        assert_eq!(of(&[Equipment::Dumbbell, Equipment::Bench]), LoadKind::Hand);
        assert_eq!(of(&[Equipment::Cable]), LoadKind::Machine);
        assert_eq!(of(&[Equipment::Bands]), LoadKind::Other);
        assert_eq!(
            LoadKind::of(Modality::Calisthenics, EquipmentSet::EMPTY),
            LoadKind::Body
        );
    }

    #[test]
    fn ten_on_each_side_of_a_twenty_bar_is_forty() {
        assert!((per_side(40.0, 20.0) - 10.0).abs() < f64::EPSILON);
        assert!(per_side(15.0, 20.0).abs() < f64::EPSILON);
    }
}
