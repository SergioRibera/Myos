//! `myos-core` — the Myos domain model and muscle-impact engine.
//!
//! Pure Rust, no I/O: storage, sync and UI build on top of these types.
//!
//! - [`muscle`]: the muscle taxonomy shared with the anatomical map.
//! - [`exercise`]: exercises and how they involve each muscle.
//! - [`movement`]: movement patterns of exercises.
//! - [`equipment`]: equipment exercises need and users have.
//! - [`cardio`]: cardio activities and the factors of their estimated load.
//! - [`session`]: sets and sessions with the raw values the user logged.
//! - [`profile`]: profile, goals and preferences.
//! - [`body`]: body measurements.
//! - [`diet`]: meals, foods and nutrients.
//! - [`nutrition`]: nutrition plans and daily adherence.
//! - [`routine`]: routine templates and their versions.
//! - [`plan`]: phases, events, calibration and suggestions.
//! - [`calibration`]: working-load tests at a declared effort.
//! - [`wellbeing`]: daily check-in and training availability.
//! - [`cycle`]: menstrual cycle tracking and the next-period forecast.
//! - [`records`]: personal records over the logged sets (versioned).
//! - [`projection`]: body-weight trend and projection.
//! - [`reminder`]: local reminders and notification preferences.
//! - [`import`]: workout history from CSV exports and wearable activities.
//! - [`alerts`]: alerts on a client's card for professionals.
//! - [`code`]: stable storage codes for the enums above.
//! - [`csv`]: formula-safe CSV cells for exported files.
//! - [`load`]: weighted load (versioned), the per-set metric behind the map.
//! - [`strength`]: estimated one-rep max.
//! - [`volume`]: per-muscle, per-side totals over a period.
//! - [`guidance`]: energy and protein guidance per goal (versioned).
//! - [`ranges`]: weekly reference volume ranges per muscle (versioned).
//! - [`analysis`]: weekly findings (deficits, excess, imbalances, hints).
//! - [`suggest`]: exercises for a deficit or an imbalance.
//! - [`starter`]: a starter routine from goal, level, days and equipment
//!   (versioned).

pub mod alerts;
pub mod analysis;
pub mod body;
pub mod calibration;
pub mod cardio;
pub mod code;
pub mod csv;
pub mod cycle;
pub mod day_load;
pub mod diet;
pub mod equipment;
pub mod exercise;
pub mod guidance;
pub mod id;
pub mod import;
pub mod load;
pub mod movement;
pub mod muscle;
pub mod nutrition;
pub mod plan;
pub mod profile;
pub mod projection;
pub mod ranges;
pub mod records;
pub mod reminder;
pub mod routine;
pub mod session;
pub mod starter;
pub mod strength;
pub mod suggest;
pub mod units;
pub mod volume;
pub mod wellbeing;
