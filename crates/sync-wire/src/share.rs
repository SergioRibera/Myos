//! Routine share links as the server sees them.
//!
//! The fields of the synced `routine_share`, `routine` and `routine_version` payloads it reads, and
//! the routine content operations it needs (strip loads, count for a
//! preview). Layouts are the store's (`content.rs`, `spec.rs`), pinned by
//! its tests.

use crate::tlv::{Tlv, TlvError};

/// Largest routine content record.
pub const CONTENT_LIMIT: usize = 256 * 1024;

/// Entity codes involved in a share.
pub mod entity {
    /// `routine`.
    pub const ROUTINE: u16 = 14;
    /// `routine_version`.
    pub const ROUTINE_VERSION: u16 = 15;
    /// `routine_share`.
    pub const ROUTINE_SHARE: u16 = 32;
}

/// Payload tags of `routine_share`.
pub mod share_tag {
    /// Routine id (16 bytes).
    pub const ROUTINE: u16 = 10;
    /// [`super::ShareMode`] code.
    pub const MODE: u16 = 11;
    /// Whether loads travel (0 / 1).
    pub const INCLUDE_LOADS: u16 = 12;
    /// SHA-256 of the token (32 bytes).
    pub const TOKEN_HASH: u16 = 13;
    /// Unix ms the link stops working, if set.
    pub const EXPIRES_AT: u16 = 15;
    /// Unix ms it was revoked, if it was.
    pub const REVOKED_AT: u16 = 16;
}

/// Payload tags of `routine`.
pub mod routine_tag {
    /// Display name.
    pub const NAME: u16 = 11;
    /// Current version id (16 bytes).
    pub const CURRENT_VERSION: u16 = 12;
}

/// Payload tags of `routine_version`.
pub mod version_tag {
    /// Routine content (TLV, store layout).
    pub const CONTENT: u16 = 13;
}

/// What the receiver of a share gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShareMode {
    /// A copy: later changes are not offered.
    Copy,
    /// Later versions are offered to the receiver.
    Follow,
}

impl ShareMode {
    /// Stable code (`myos_core::routine::ShareMode`).
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::Copy => 1,
            Self::Follow => 2,
        }
    }

    /// Mode of `code`.
    #[must_use]
    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            1 => Some(Self::Copy),
            2 => Some(Self::Follow),
            _ => None,
        }
    }
}

/// Item tags of routine content that carry loads.
const ITEM_LOAD: u16 = 9;
const ITEM_STEP: u16 = 11;

/// Elements of a list record (tag `n` = element `n`).
fn elements(record: &Tlv, tag: u16) -> Result<Vec<Tlv>, TlvError> {
    let Some(list) = record.record(tag, CONTENT_LIMIT)? else {
        return Ok(Vec::new());
    };
    list.tags()
        .map(|position| {
            list.record(position, CONTENT_LIMIT)?
                .ok_or(TlvError::Malformed { tag: position })
        })
        .collect()
}

fn put_elements(record: &mut Tlv, tag: u16, items: &[Tlv]) -> Result<(), TlvError> {
    let mut list = Tlv::default();
    for (index, item) in items.iter().enumerate() {
        let position = u16::try_from(index + 1).map_err(|_| TlvError::TooLarge)?;
        list.put_record(position, item);
    }
    record.put_record(tag, &list);
    Ok(())
}

/// Routine content without loads or load steps: what a share that does not
/// include loads hands out. Content that does not parse is refused.
pub fn strip_loads(content: &[u8]) -> Result<Vec<u8>, TlvError> {
    let mut root = Tlv::decode(content, CONTENT_LIMIT)?;
    let mut days = elements(&root, 1)?;
    for day in &mut days {
        let mut blocks = elements(day, 2)?;
        for block in &mut blocks {
            let mut items = elements(block, 3)?;
            for item in &mut items {
                item.remove(ITEM_LOAD).remove(ITEM_STEP);
            }
            put_elements(block, 3, &items)?;
        }
        put_elements(day, 2, &blocks)?;
    }
    put_elements(&mut root, 1, &days)?;
    Ok(root.encode())
}

/// Size of a routine, for a preview that shows no content.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContentSize {
    /// Training days.
    pub days: u32,
    /// Exercises over every day.
    pub exercises: u32,
}

/// Count the days and exercises of routine content.
pub fn content_size(content: &[u8]) -> Result<ContentSize, TlvError> {
    let root = Tlv::decode(content, CONTENT_LIMIT)?;
    let days = elements(&root, 1)?;
    let mut exercises = 0_usize;
    for day in &days {
        for block in elements(day, 2)? {
            exercises += elements(&block, 3)?.len();
        }
    }
    Ok(ContentSize {
        days: u32::try_from(days.len()).map_err(|_| TlvError::TooLarge)?,
        exercises: u32::try_from(exercises).map_err(|_| TlvError::TooLarge)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content() -> Vec<u8> {
        let mut item = Tlv::default();
        item.put_uint(2, 5)
            .put_uint(3, 4)
            .put_uint(9, 60_000)
            .put_uint(11, 2500);
        let mut block = Tlv::default();
        block.put_uint(1, 1);
        put_elements(&mut block, 3, &[item.clone(), item]).expect("invariant: small list");
        let mut day = Tlv::default();
        day.put_text(1, "Push");
        put_elements(&mut day, 2, &[block]).expect("invariant: small list");
        let mut root = Tlv::default();
        put_elements(&mut root, 1, &[day]).expect("invariant: small list");
        root.encode()
    }

    #[test]
    fn strips_loads_and_steps_only() {
        let stripped =
            Tlv::decode(&strip_loads(&content()).expect("parses"), CONTENT_LIMIT).expect("parses");
        let day = &elements(&stripped, 1).expect("days")[0];
        assert_eq!(day.text(1).expect("text"), Some("Push"));
        let block = &elements(day, 2).expect("blocks")[0];
        for item in elements(block, 3).expect("items") {
            assert!(!item.contains(9) && !item.contains(11));
            assert_eq!(item.uint(3).expect("uint"), Some(4));
        }
    }

    #[test]
    fn counts_days_and_exercises() {
        assert_eq!(
            content_size(&content()).expect("parses"),
            ContentSize {
                days: 1,
                exercises: 2
            }
        );
        assert!(strip_loads(&[0xff, 0xff]).is_err());
    }
}
