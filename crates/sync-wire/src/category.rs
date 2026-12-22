//! Data categories: which consent, export and deletion group each synced
//! entity belongs to. Devices and the server read the same table.
//!
//! A professional is granted categories one by one; cycle data is never part
//! of a grant for "everything" and has two access levels. Account settings
//! are never shared.

/// A group of synced data, granted, exported and deleted on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// Sessions, sets, exercises, routines, plan, calibration, suggestions.
    Training,
    /// Profile (birth year, sex, height, heart rates, body type),
    /// measurements and body goals.
    Body,
    /// Meals, foods, recipes and nutrition plans.
    Diet,
    /// Daily check-in.
    Wellbeing,
    /// Menstrual cycle tracking.
    Cycle,
    /// App preferences: never shared with a professional.
    Settings,
    /// A professional's own work about clients (notes): never shared.
    Practice,
}

impl Category {
    /// Every category, in code order.
    pub const ALL: [Self; 7] = [
        Self::Training,
        Self::Body,
        Self::Diet,
        Self::Wellbeing,
        Self::Cycle,
        Self::Settings,
        Self::Practice,
    ];

    /// Stable code (consent rows, exports).
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Training => 1,
            Self::Body => 2,
            Self::Diet => 3,
            Self::Wellbeing => 4,
            Self::Cycle => 5,
            Self::Settings => 6,
            Self::Practice => 7,
        }
    }

    /// Category of `code`.
    #[must_use]
    pub const fn from_code(code: u16) -> Option<Self> {
        Some(match code {
            1 => Self::Training,
            2 => Self::Body,
            3 => Self::Diet,
            4 => Self::Wellbeing,
            5 => Self::Cycle,
            6 => Self::Settings,
            7 => Self::Practice,
            _ => return None,
        })
    }

    /// Whether a professional may be granted it at all.
    #[must_use]
    pub const fn shareable(self) -> bool {
        !matches!(self, Self::Settings | Self::Practice)
    }

    /// Whether a "share everything" grant includes it (cycle is always asked
    /// on its own).
    #[must_use]
    pub const fn in_full_grant(self) -> bool {
        !matches!(self, Self::Cycle | Self::Settings | Self::Practice)
    }
}

/// Access level of a cycle grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CycleAccess {
    /// Only the status of the day (state and training capacity).
    Limited,
    /// Every cycle table.
    Full,
}

impl CycleAccess {
    /// Stable code.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Limited => 1,
            Self::Full => 2,
        }
    }

    /// Level of `code`.
    #[must_use]
    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            1 => Some(Self::Limited),
            2 => Some(Self::Full),
            _ => None,
        }
    }
}

/// Entity code of the cycle status table, the only one a limited cycle
/// grant reads.
pub const CYCLE_STATUS_ENTITY: u16 = 30;

/// Category of every entity code (`myos_store::Entity`), append-only.
pub const ENTITY_CATEGORIES: &[(u16, Category)] = &[
    (1, Category::Training),   // workout_session
    (2, Category::Training),   // set_entry
    (3, Category::Body),       // profile
    (4, Category::Training),   // profile_goal
    (5, Category::Settings),   // preferences
    (6, Category::Training),   // custom_exercise
    (7, Category::Training),   // import_batch
    (8, Category::Training),   // external_activity
    (9, Category::Body),       // body_measurement
    (10, Category::Diet),      // custom_food
    (11, Category::Diet),      // recipe
    (12, Category::Diet),      // meal
    (13, Category::Diet),      // meal_item
    (14, Category::Training),  // routine
    (15, Category::Training),  // routine_version
    (16, Category::Diet),      // nutrition_plan
    (17, Category::Diet),      // nutrition_plan_version
    (18, Category::Training),  // plan_phase
    (19, Category::Training),  // plan_event
    (20, Category::Training),  // calibration_result
    (21, Category::Training),  // volume_range_override
    (22, Category::Training),  // suggestion
    (23, Category::Training),  // suggestion_response
    (24, Category::Training),  // equipment_profile
    (25, Category::Wellbeing), // daily_checkin
    (26, Category::Cycle),     // cycle_settings
    (27, Category::Cycle),     // cycle_context
    (28, Category::Cycle),     // cycle_period
    (29, Category::Cycle),     // cycle_day
    (30, Category::Cycle),     // cycle_status
    (31, Category::Body),      // body_goal
    (32, Category::Training),  // routine_share
    (33, Category::Training),  // week_range
    (34, Category::Practice),  // client_note
];

/// Category of entity `code`; `None` for codes this build does not know
/// (never shared).
#[must_use]
pub fn of_entity(code: u16) -> Option<Category> {
    ENTITY_CATEGORIES
        .iter()
        .find(|(entity, _)| *entity == code)
        .map(|&(_, category)| category)
}

/// Whether a professional granted `category` (with `cycle` access for
/// cycle grants) may read entity `code`.
#[must_use]
pub fn readable(code: u16, category: Category, cycle: Option<CycleAccess>) -> bool {
    if !category.shareable() || of_entity(code) != Some(category) {
        return false;
    }
    match category {
        Category::Cycle => match cycle {
            Some(CycleAccess::Full) => true,
            Some(CycleAccess::Limited) => code == CYCLE_STATUS_ENTITY,
            None => false,
        },
        Category::Training
        | Category::Body
        | Category::Diet
        | Category::Wellbeing
        | Category::Settings
        | Category::Practice => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_entities_are_unique() {
        for category in Category::ALL {
            assert_eq!(Category::from_code(category.code()), Some(category));
        }
        assert_eq!(Category::from_code(0), None);
        let mut seen = std::collections::BTreeSet::new();
        for (entity, _) in ENTITY_CATEGORIES {
            assert!(seen.insert(*entity), "{entity} listed twice");
        }
    }

    #[test]
    fn cycle_access_levels() {
        assert!(readable(30, Category::Cycle, Some(CycleAccess::Limited)));
        assert!(!readable(29, Category::Cycle, Some(CycleAccess::Limited)));
        assert!(readable(29, Category::Cycle, Some(CycleAccess::Full)));
        assert!(!readable(29, Category::Cycle, None));
        assert!(!readable(25, Category::Cycle, Some(CycleAccess::Full)));
        assert!(!readable(5, Category::Settings, None));
        assert!(readable(25, Category::Wellbeing, None));
        assert!(!Category::Cycle.in_full_grant());
        assert!(Category::Wellbeing.in_full_grant());
    }
}
