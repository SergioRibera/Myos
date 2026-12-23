//! Numbers, quantities and dates in the interface language and the user's
//! units (istmo-i18n CLDR data and regional settings).

use istmo_i18n::format::{DatePattern, DurationStyle, MonthWidth, WeekdayWidth};
use istmo_i18n::{Formatter, Fraction, I18n};
use jiff::civil::Date;
use myos_app::quantity::Units;
use myos_core::muscle::Muscle;
use myos_core::profile::MassUnit;
use myos_core::units::Mass;

/// The formatter of the interface language.
#[must_use]
pub fn formatter() -> Formatter {
    I18n::global().formatter()
}

/// The CLDR date of a civil date (`None` only for years CLDR cannot hold).
/// A civil day as the calendar picker takes it.
#[must_use]
pub fn cldr(date: Date) -> Option<istmo_i18n::Date> {
    let month = u8::try_from(date.month()).ok()?;
    let day = u8::try_from(date.day()).ok()?;
    istmo_i18n::Date::new(i32::from(date.year()), month, day).ok()
}

/// Set equivalents: whole numbers, one decimal when not whole (`2`, `1,5`).
#[must_use]
pub fn sets(value: f64) -> String {
    formatter().number(value, Fraction::up_to(1))
}

/// A signed difference of set equivalents (`+3`, `−6`), rounded.
#[must_use]
pub fn signed_sets(value: f64) -> String {
    let rounded = value.round();
    let magnitude = formatter().number(rounded.abs(), Fraction::NONE);
    if rounded > 0.0 {
        format!("+{magnitude}")
    } else if rounded < 0.0 {
        format!("\u{2212}{magnitude}")
    } else {
        magnitude
    }
}

/// A number with at most one decimal (`1,6`, `2`).
#[must_use]
pub fn decimal(value: f64) -> String {
    formatter().number(value, Fraction::up_to(1))
}

/// A positive number typed with the user's decimal separator (`80,5`,
/// `80.5`); `None` when empty, not a number, zero or negative.
#[must_use]
pub fn parse_positive(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    if text.is_empty() {
        return None;
    }
    text.parse()
        .ok()
        .filter(|value: &f64| value.is_finite() && *value > 0.0)
}

/// A whole number with the user's separators.
#[must_use]
pub fn integer(value: i64) -> String {
    formatter().integer(value)
}

/// A percentage of `ratio` (0.62 → `62 %` in Spanish, `62%` in English).
#[must_use]
pub fn percent(ratio: f64) -> String {
    formatter().percent(ratio, Fraction::NONE)
}

/// A load in the user's unit, number only (`24`, `22,5`).
#[must_use]
pub fn load_number(units: Units, mass: Mass) -> String {
    formatter().number(units.mass(mass).value, Fraction::up_to(1))
}

/// The label of the user's mass unit (`kg`, `lb`).
#[must_use]
pub fn mass_label(units: Units) -> String {
    let unit = match units.mass {
        MassUnit::Kilogram => istmo_i18n::format::MassUnit::Kilogram,
        MassUnit::Pound => istmo_i18n::format::MassUnit::Pound,
    };
    formatter().mass_label(unit)
}

/// A load with its unit (`24 kg`).
#[must_use]
pub fn load(units: Units, mass: Mass) -> String {
    format!("{} {}", load_number(units, mass), mass_label(units))
}

/// A mass of `kilograms` in the user's unit, with the unit, whole.
#[must_use]
pub fn tonnage(units: Units, kilograms: f64) -> String {
    let value = match units.mass {
        MassUnit::Kilogram => kilograms,
        MassUnit::Pound => kilograms / 0.453_592_37,
    };
    format!(
        "{} {}",
        formatter().number(value, Fraction::NONE),
        mass_label(units)
    )
}

/// A body mass of `kilograms` in the user's unit, with the unit, to one
/// decimal (`82,4 kg`, `181.7 lb`).
#[must_use]
pub fn tonnage_precise(units: Units, kilograms: f64) -> String {
    let value = match units.mass {
        MassUnit::Kilogram => kilograms,
        MassUnit::Pound => kilograms / 0.453_592_37,
    };
    format!(
        "{} {}",
        formatter().number(value, Fraction::up_to(1)),
        mass_label(units)
    )
}

/// `martes 18 nov` style overline of a day.
#[must_use]
pub fn day_overline(day: Date) -> String {
    cldr(day).map_or_else(String::new, |date| {
        formatter().date_pattern(date, DatePattern::WeekdayMonthDay)
    })
}

/// A day relative to today (`Today`, `Yesterday`, `Dec 22`).
#[must_use]
pub fn relative_day(day: Date, today: Date) -> String {
    match (cldr(day), cldr(today)) {
        (Some(day), Some(today)) => formatter().relative_date(day, today),
        _ => String::new(),
    }
}

/// [`relative_day`] starting with a capital, for a row's title
/// (`Yesterday`, `Ayer`).
#[must_use]
pub fn relative_day_title(day: Date, today: Date) -> String {
    let text = relative_day(day, today);
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A span of days (`11 – 17 nov`).
#[must_use]
pub fn day_span(first: Date, last: Date) -> String {
    let format = |day: Date| {
        cldr(day).map_or_else(String::new, |date| {
            formatter().date_pattern(date, DatePattern::MonthDay)
        })
    };
    format!("{} \u{2013} {}", format(first), format(last))
}

/// A day the calendar picker returned, as a civil day.
#[must_use]
pub fn civil(date: istmo_i18n::Date) -> Option<Date> {
    jiff::civil::Date::new(
        i16::try_from(date.year()).ok()?,
        i8::try_from(date.month()).ok()?,
        i8::try_from(date.day()).ok()?,
    )
    .ok()
}

/// A day without the weekday (`20 ene`).
#[must_use]
pub fn day_month(day: Date) -> String {
    cldr(day).map_or_else(String::new, |date| {
        formatter().date_pattern(date, DatePattern::MonthDay)
    })
}

/// A day with its weekday, for forms (`Martes 20 de enero`).
#[must_use]
pub fn day_long(day: Date) -> String {
    let weekday = match day.weekday() {
        jiff::civil::Weekday::Monday => istmo_i18n::Weekday::Monday,
        jiff::civil::Weekday::Tuesday => istmo_i18n::Weekday::Tuesday,
        jiff::civil::Weekday::Wednesday => istmo_i18n::Weekday::Wednesday,
        jiff::civil::Weekday::Thursday => istmo_i18n::Weekday::Thursday,
        jiff::civil::Weekday::Friday => istmo_i18n::Weekday::Friday,
        jiff::civil::Weekday::Saturday => istmo_i18n::Weekday::Saturday,
        jiff::civil::Weekday::Sunday => istmo_i18n::Weekday::Sunday,
    };
    let date = cldr(day).map_or_else(String::new, |date| {
        formatter().date_pattern(date, DatePattern::MonthDayLong)
    });
    let text = istmo_i18n::t!(
        "date-long",
        weekday = formatter()
            .weekday_name(weekday, WeekdayWidth::Wide)
            .to_owned(),
        day = date
    );
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The abbreviated name of a day's weekday (`lun`).
#[must_use]
pub fn weekday_short(day: Date) -> String {
    short_weekday(day.weekday())
}

/// Abbreviated name of `weekday` ("lun", "Mon").
#[must_use]
pub fn short_weekday(weekday: jiff::civil::Weekday) -> String {
    let weekday = match weekday {
        jiff::civil::Weekday::Monday => istmo_i18n::Weekday::Monday,
        jiff::civil::Weekday::Tuesday => istmo_i18n::Weekday::Tuesday,
        jiff::civil::Weekday::Wednesday => istmo_i18n::Weekday::Wednesday,
        jiff::civil::Weekday::Thursday => istmo_i18n::Weekday::Thursday,
        jiff::civil::Weekday::Friday => istmo_i18n::Weekday::Friday,
        jiff::civil::Weekday::Saturday => istmo_i18n::Weekday::Saturday,
        jiff::civil::Weekday::Sunday => istmo_i18n::Weekday::Sunday,
    };
    formatter()
        .weekday_name(weekday, WeekdayWidth::Abbreviated)
        .to_owned()
}

pub(crate) const fn cldr_weekday(weekday: jiff::civil::Weekday) -> istmo_i18n::Weekday {
    match weekday {
        jiff::civil::Weekday::Monday => istmo_i18n::Weekday::Monday,
        jiff::civil::Weekday::Tuesday => istmo_i18n::Weekday::Tuesday,
        jiff::civil::Weekday::Wednesday => istmo_i18n::Weekday::Wednesday,
        jiff::civil::Weekday::Thursday => istmo_i18n::Weekday::Thursday,
        jiff::civil::Weekday::Friday => istmo_i18n::Weekday::Friday,
        jiff::civil::Weekday::Saturday => istmo_i18n::Weekday::Saturday,
        jiff::civil::Weekday::Sunday => istmo_i18n::Weekday::Sunday,
    }
}

/// The narrow name of a weekday of the week strip (`L`, `M`).
#[must_use]
pub fn weekday_initial(day: Date) -> String {
    weekday_initial_of(day.weekday())
}

/// The narrow name of `weekday` (`L`, `M`).
#[must_use]
pub fn weekday_initial_of(weekday: jiff::civil::Weekday) -> String {
    formatter()
        .weekday_name(cldr_weekday(weekday), WeekdayWidth::Narrow)
        .to_owned()
}

/// The full name of `weekday` (`martes`, `Tuesday`).
#[must_use]
pub fn weekday_long(weekday: jiff::civil::Weekday) -> String {
    formatter()
        .weekday_name(cldr_weekday(weekday), WeekdayWidth::Wide)
        .to_owned()
}

/// The abbreviated name of a month (`nov`).
#[must_use]
pub fn month_short(day: Date) -> String {
    u8::try_from(day.month())
        .ok()
        .and_then(|month| formatter().month_name(month, MonthWidth::Abbreviated))
        .unwrap_or_default()
        .to_owned()
}

/// A clock of `seconds` (`1:24`).
#[must_use]
pub fn clock(seconds: u64) -> String {
    formatter().duration(
        std::time::Duration::from_secs(seconds),
        DurationStyle::Clock,
    )
}

/// A rest target: whole minutes from two minutes up (`2 min`), seconds
/// below or between (`90 s`).
#[must_use]
pub fn rest(rest: std::time::Duration) -> String {
    let seconds = rest.as_secs();
    if seconds >= 120 && seconds.is_multiple_of(60) {
        istmo_i18n::t!("routine-rest-min", minutes = (seconds / 60) as i64)
    } else {
        istmo_i18n::t!("routine-rest-sec", seconds = seconds as i64)
    }
}

/// A duration in minutes or hours (`48 min`, `1 h y 5 min`).
#[must_use]
pub fn duration(seconds: u64) -> String {
    let rounded = seconds.div_ceil(60) * 60;
    formatter().duration(
        std::time::Duration::from_secs(rounded),
        DurationStyle::Short,
    )
}

/// The message id of a muscle's name.
#[must_use]
pub const fn muscle_id(muscle: Muscle) -> &'static str {
    match muscle {
        Muscle::Neck => "muscle-neck",
        Muscle::Trapezius => "muscle-trapezius",
        Muscle::FrontDeltoids => "muscle-front-deltoids",
        Muscle::RearDeltoids => "muscle-rear-deltoids",
        Muscle::LateralDeltoids => "muscle-lateral-deltoids",
        Muscle::Chest => "muscle-chest",
        Muscle::Biceps => "muscle-biceps",
        Muscle::Triceps => "muscle-triceps",
        Muscle::Forearms => "muscle-forearms",
        Muscle::Abs => "muscle-abs",
        Muscle::Obliques => "muscle-obliques",
        Muscle::UpperBack => "muscle-upper-back",
        Muscle::LowerBack => "muscle-lower-back",
        Muscle::Glutes => "muscle-glutes",
        Muscle::Abductors => "muscle-abductors",
        Muscle::Adductors => "muscle-adductors",
        Muscle::Quadriceps => "muscle-quadriceps",
        Muscle::Hamstrings => "muscle-hamstrings",
        Muscle::Calves => "muscle-calves",
        Muscle::Soleus => "muscle-soleus",
    }
}

/// A muscle's name in the interface language.
#[must_use]
pub fn muscle(muscle: Muscle) -> String {
    crate::CATALOG.text(muscle_id(muscle))
}

/// How a session felt ("Duro").
#[must_use]
pub fn feeling(feeling: myos_core::session::Feeling) -> String {
    use myos_core::session::Feeling as F;
    crate::CATALOG.text(match feeling {
        F::Light => "feeling-light",
        F::Good => "feeling-good",
        F::Hard => "feeling-hard",
        F::AtLimit => "feeling-at-limit",
    })
}

/// The name of a piece of equipment.
#[must_use]
pub fn equipment(equipment: myos_core::equipment::Equipment) -> String {
    use myos_core::equipment::Equipment as E;
    crate::CATALOG.text(match equipment {
        E::Barbell => "equipment-barbell",
        E::Dumbbell => "equipment-dumbbell",
        E::Kettlebell => "equipment-kettlebell",
        E::Cable => "equipment-cable",
        E::Machine => "equipment-machine",
        E::Bands => "equipment-bands",
        E::MedicineBall => "equipment-medicine-ball",
        E::ExerciseBall => "equipment-exercise-ball",
        E::EzCurlBar => "equipment-ez-bar",
        E::FoamRoller => "equipment-foam-roller",
        E::PullUpBar => "equipment-pull-up-bar",
        E::Bench => "equipment-bench",
        E::Pool => "equipment-pool",
        E::Other => "equipment-other",
    })
}

/// What an exercise needs: its equipment, or "no equipment".
#[must_use]
pub fn equipment_set(set: myos_core::equipment::EquipmentSet) -> String {
    if set.is_empty() {
        return crate::CATALOG.text("equipment-none");
    }
    set.iter().map(equipment).collect::<Vec<_>>().join(", ")
}

/// The name of a training level.
#[must_use]
pub fn level(level: myos_core::profile::Level) -> String {
    use myos_core::profile::Level as L;
    crate::CATALOG.text(match level {
        L::Beginner => "level-beginner",
        L::Intermediate => "level-intermediate",
        L::Advanced => "level-advanced",
    })
}

/// The name of a kind of training.
#[must_use]
pub fn modality(modality: myos_core::exercise::Modality) -> String {
    use myos_core::exercise::Modality as M;
    crate::CATALOG.text(match modality {
        M::Strength => "kind-strength",
        M::Calisthenics => "kind-calisthenics",
        M::Cardio => "kind-cardio",
        M::Swimming => "kind-swim",
    })
}

/// Food energy given in kilocalories, number only, in the user's unit
/// (`1.490`).
#[must_use]
pub fn energy_number(units: Units, kcal: u32) -> String {
    formatter().number(units.energy(f64::from(kcal)).value.round(), Fraction::NONE)
}

/// The label of the user's energy unit (`kcal`, `kJ`).
#[must_use]
pub fn energy_label(units: Units) -> String {
    let unit = match units.energy {
        myos_core::profile::EnergyUnit::Kilocalorie => istmo_i18n::format::EnergyUnit::Kilocalorie,
        myos_core::profile::EnergyUnit::Kilojoule => istmo_i18n::format::EnergyUnit::Kilojoule,
    };
    formatter().energy_label(unit)
}

/// Food energy with its unit (`520 kcal`).
#[must_use]
pub fn energy(units: Units, kcal: u32) -> String {
    format!("{} {}", energy_number(units, kcal), energy_label(units))
}

/// Grams of a nutrient or a food, whole (`112 g`).
#[must_use]
pub fn grams(grams: u32) -> String {
    istmo_i18n::t!("unit-grams", grams = integer(i64::from(grams)))
}

/// A time of day of `minute` minutes after midnight in the user's clock
/// style (`17:00`, `5:00 p. m.`).
#[must_use]
pub fn time_of_day(minute: u16) -> String {
    let hour = u8::try_from(minute / 60 % 24).unwrap_or(0);
    let minute = u8::try_from(minute % 60).unwrap_or(0);
    istmo_i18n::Time::new(hour, minute, 0)
        .map_or_else(|_| String::new(), |time| formatter().time(time))
}

/// The label of the user's body length unit (`cm`, `in`).
#[must_use]
pub fn length_label(units: Units) -> String {
    let unit = match units.length_unit() {
        myos_app::quantity::LengthUnit::Centimeter => istmo_i18n::format::LengthUnit::Centimeter,
        myos_app::quantity::LengthUnit::Inch => istmo_i18n::format::LengthUnit::Inch,
    };
    formatter().length_label(unit)
}

/// A body length stored in millimeters, number only, in the user's unit
/// (`82`, `82,5`).
#[must_use]
pub fn length_number(units: Units, millimeters: i64) -> String {
    formatter().number(units.body_length(millimeters).value, Fraction::up_to(1))
}

/// A file size with the reader's decimal separator (SI units, the same
/// in every language): `840 kB`, `3,4 MB`.
#[must_use]
pub fn file_size(bytes: u64) -> String {
    #[expect(clippy::cast_precision_loss, reason = "a file size, one decimal shown")]
    let bytes = bytes as f64;
    if bytes < 1_000_000. {
        format!("{} kB", decimal((bytes / 1_000.).max(1.).round()))
    } else {
        format!("{} MB", decimal((bytes / 100_000.).round() / 10.))
    }
}

/// The seven weekdays from `start` on, the order the user's week runs.
#[must_use]
pub fn week_days(start: jiff::civil::Weekday) -> [jiff::civil::Weekday; 7] {
    let mut day = start;
    std::array::from_fn(|_| {
        let current = day;
        day = day.next();
        current
    })
}

/// The day the user's weeks start on, for the kit's calendars (read in
/// the calling component).
#[must_use]
pub fn calendar_first_day() -> istmo_i18n::Weekday {
    cldr_weekday(
        crate::context::use_shell()
            .core()
            .week_start()
            .unwrap_or(jiff::civil::Weekday::Monday),
    )
}

/// The seven weekdays in the order the user's week runs (read in the
/// calling component).
#[must_use]
pub fn user_week_days() -> [jiff::civil::Weekday; 7] {
    week_days(
        crate::context::use_shell()
            .core()
            .week_start()
            .unwrap_or(jiff::civil::Weekday::Monday),
    )
}

/// `text` with its first letter in upper case (a weekday opening a line:
/// `lunes` → `Lunes`).
#[must_use]
pub fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The first day of the week of the region's formats (CLDR, or the
/// system's own setting).
#[must_use]
pub fn region_week_start() -> jiff::civil::Weekday {
    let day = formatter().first_day_of_week();
    jiff::civil::Weekday::from_monday_one_offset(i8::try_from(day.iso()).unwrap_or(1))
        .unwrap_or(jiff::civil::Weekday::Monday)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_masses_follow_the_users_unit() {
        let pounds = Units {
            mass: MassUnit::Pound,
            ..Units::default()
        };
        assert!(tonnage_precise(Units::default(), 82.4).ends_with("kg"));
        let lb = tonnage_precise(pounds, 82.4);
        assert!(lb.starts_with("181") && lb.ends_with("lb"), "{lb}");
    }
}
