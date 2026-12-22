//! Content that leaves the database whole.
//!
//! A routine or nutrition plan sent as a professional's delivery or received
//! through a share link. The bytes
//! are the stored version encoding, so a receiver decodes exactly what a
//! sender's version holds.

use myos_core::code::Code;
use myos_core::nutrition::PlanContent;
use myos_core::plan::{Multiplier, Phase, PhaseKind};
use myos_core::routine::RoutineContent;

use crate::Error;
use crate::content::{decode_plan, decode_routine, encode_plan, encode_routine};
use crate::convert::{day_from_number, day_number};
use crate::tlv::{Tlv, TlvError};

/// Largest periodization accepted.
const PHASES_LIMIT: usize = 64 * 1024;
/// Most phases in one periodization.
const MAX_PHASES: usize = 256;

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

/// Encode the phases of a proposed periodization for a delivery: member `n`
/// (from 1) holds phase `n` with start (1), end (2), kind code (3), volume
/// (4) and intensity (5) multipliers in basis points.
pub fn phases_to_bytes(phases: &[Phase]) -> Result<Vec<u8>, Error> {
    if phases.is_empty() || phases.len() > MAX_PHASES {
        return Err(Error::OutOfRange("phase count"));
    }
    let mut record = Tlv::default();
    for (index, phase) in phases.iter().enumerate() {
        let position = u16::try_from(index + 1).map_err(|_| Error::OutOfRange("phase count"))?;
        let mut member = Tlv::default();
        member
            .put_int(1, day_number(phase.starts_on)?)
            .put_int(2, day_number(phase.ends_on)?)
            .put_uint(3, u64::from(phase.kind.code()))
            .put_uint(4, u64::from(phase.volume.basis_points()))
            .put_uint(5, u64::from(phase.intensity.basis_points()));
        record.put_record(position, &member);
    }
    Ok(record.encode())
}

/// Decode the phases of a periodization delivery. Unknown kinds or fields
/// fail: a plan is taken whole or not at all.
pub fn phases_from_bytes(bytes: &[u8]) -> Result<Vec<Phase>, Error> {
    let record = Tlv::decode(bytes, PHASES_LIMIT)?;
    let mut phases = Vec::new();
    for (position, expected) in record.tags().zip(1_u16..) {
        if position != expected || phases.len() == MAX_PHASES {
            return Err(TlvError::Malformed { tag: position }.into());
        }
        let member = record
            .record(position, PHASES_LIMIT)?
            .ok_or(TlvError::Malformed { tag: position })?;
        if member.tags().any(|tag| !(1..=5).contains(&tag)) {
            return Err(TlvError::Malformed { tag: position }.into());
        }
        let int = |tag| member.int(tag)?.ok_or(TlvError::Malformed { tag });
        let small = |tag| -> Result<u16, Error> {
            let value = member.uint(tag)?.ok_or(TlvError::Malformed { tag })?;
            u16::try_from(value).map_err(|_| Error::OutOfRange("phase field"))
        };
        let multiplier = |tag| -> Result<Multiplier, Error> {
            Multiplier::from_basis_points(small(tag)?).ok_or(Error::OutOfRange("multiplier"))
        };
        let phase = Phase {
            starts_on: day_from_number(int(1)?)?,
            ends_on: day_from_number(int(2)?)?,
            kind: PhaseKind::from_code(small(3)?).ok_or(Error::OutOfRange("phase kind"))?,
            volume: multiplier(4)?,
            intensity: multiplier(5)?,
        };
        if phase.ends_on < phase.starts_on {
            return Err(Error::OutOfRange("phase end"));
        }
        phases.push(phase);
    }
    if phases.is_empty() {
        return Err(Error::OutOfRange("phase count"));
    }
    Ok(phases)
}
