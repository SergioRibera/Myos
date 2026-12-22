//! Which payload field dates a synced row, and which field points at the row
//! it belongs to.
//!
//! The server reads them from the opaque payloads to hide
//! rows dated before a consent's `data_from` and to follow a share to its
//! routine; the store pins both tables against its payload spec.

use uuid::Uuid;

use crate::tlv::Tlv;

/// `(entity, tag)`: the payload tag holding the row's local day (days
/// since 1970-01-01, signed varint), append-only.
pub const ENTITY_DAY_TAGS: &[(u16, u16)] = &[
    (1, 12),  // workout_session.day
    (2, 11),  // set_entry.day
    (4, 10),  // profile_goal.from_day
    (9, 11),  // body_measurement.day
    (12, 11), // meal.day
    (18, 10), // plan_phase.starts_on
    (19, 10), // plan_event.on_day
    (20, 12), // calibration_result.day
    (22, 19), // suggestion.week_day
    (25, 10), // daily_checkin.day
    (27, 10), // cycle_context.from_day
    (28, 10), // cycle_period.start_day
    (29, 10), // cycle_day.day
    (30, 10), // cycle_status.day
    (31, 10), // body_goal.from_day
    (33, 10), // week_range.week_day
];

/// `(entity, tag, parent entity)`: the payload tag holding the id of the
/// row this one belongs to, append-only.
pub const ENTITY_PARENTS: &[(u16, u16, u16)] = &[
    (8, 12, 1),   // external_activity.session_id
    (13, 10, 12), // meal_item.meal_id
    (15, 10, 14), // routine_version.routine_id
    (17, 10, 16), // nutrition_plan_version.plan_id
    (23, 10, 22), // suggestion_response.suggestion_id
    (32, 10, 14), // routine_share.routine_id
];

/// Payload tag of the day of `entity`, if it has one.
#[must_use]
pub fn day_tag(entity: u16) -> Option<u16> {
    ENTITY_DAY_TAGS
        .iter()
        .find(|(code, _)| *code == entity)
        .map(|&(_, tag)| tag)
}

/// `(tag, parent entity)` of `entity`, if it belongs to another row.
#[must_use]
pub fn parent(entity: u16) -> Option<(u16, u16)> {
    ENTITY_PARENTS
        .iter()
        .find(|(code, _, _)| *code == entity)
        .map(|&(_, tag, parent)| (tag, parent))
}

/// Whether rows of `entity` happen on a day: dated themselves, or members
/// of a dated row. Undated rows (profile, routines, foods) describe the
/// present and have no day to compare.
#[must_use]
pub fn is_dated(entity: u16) -> bool {
    day_tag(entity).is_some() || parent(entity).is_some_and(|(_, parent)| is_dated(parent))
}

/// Local day of a row of `entity`, when its payload carries one in range.
#[must_use]
pub fn row_day(entity: u16, payload: &Tlv) -> Option<i32> {
    let day = payload.int(day_tag(entity)?).ok()??;
    i32::try_from(day).ok()
}

/// Id of the row a row of `entity` belongs to, when its payload names one.
#[must_use]
pub fn row_parent(entity: u16, payload: &Tlv) -> Option<Uuid> {
    let (tag, _) = parent(entity)?;
    Uuid::from_slice(payload.bytes(tag)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::of_entity;

    #[test]
    fn every_listed_entity_is_known_and_listed_once() {
        let mut seen = std::collections::BTreeSet::new();
        for &(entity, _) in ENTITY_DAY_TAGS {
            assert!(of_entity(entity).is_some(), "{entity}");
            assert!(seen.insert(entity), "{entity} listed twice");
        }
        for &(entity, _, parent) in ENTITY_PARENTS {
            assert!(of_entity(entity).is_some() && of_entity(parent).is_some());
            assert!(seen.insert(entity), "{entity} dated twice");
        }
    }

    #[test]
    fn members_of_dated_rows_are_dated() {
        assert!(is_dated(1));
        assert!(is_dated(13), "meal items follow their meal");
        assert!(!is_dated(15), "routine versions follow an undated routine");
        assert!(!is_dated(3));
    }

    #[test]
    fn reads_day_and_parent() {
        let parent_id = Uuid::from_u128(7);
        let mut item = Tlv::default();
        item.put_bytes(10, parent_id.as_bytes());
        assert_eq!(row_parent(13, &item), Some(parent_id));
        let mut meal = Tlv::default();
        meal.put_int(11, 20_500);
        assert_eq!(row_day(12, &meal), Some(20_500));
        assert_eq!(row_day(13, &meal), None);
        assert_eq!(row_day(12, &Tlv::default()), None);
    }
}
