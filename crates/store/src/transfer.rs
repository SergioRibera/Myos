//! Content that leaves the database whole.
//!
//! A routine or nutrition plan sent as a professional's delivery or received
//! through a share link. The bytes
//! are the stored version encoding, so a receiver decodes exactly what a
//! sender's version holds.

use myos_core::nutrition::PlanContent;
use myos_core::routine::RoutineContent;

use crate::Error;
use crate::content::{decode_plan, decode_routine, encode_plan, encode_routine};

/// Encode routine content for a delivery or a share.
pub fn routine_to_bytes(content: &RoutineContent) -> Result<Vec<u8>, Error> {
    encode_routine(content)
}

/// Decode routine content of a delivery or a redeemed share. Unknown codes
/// fail: a routine is taken whole or not at all.
pub fn routine_from_bytes(bytes: &[u8]) -> Result<RoutineContent, Error> {
    Ok(decode_routine(bytes)?)
}

/// Encode nutrition plan content for a delivery.
pub fn plan_to_bytes(content: &PlanContent) -> Result<Vec<u8>, Error> {
    encode_plan(content)
}

/// Decode nutrition plan content of a delivery.
pub fn plan_from_bytes(bytes: &[u8]) -> Result<PlanContent, Error> {
    Ok(decode_plan(bytes)?)
}
