//! Stable storage codes for domain enums.
//!
//! Codes are what databases and sync payloads store. They are append-only and
//! never reused; 0 is reserved for "unspecified" and never maps to a variant.
//! A code this build does not know decodes to `None`, and the storage layer
//! keeps the raw value so it survives a round trip.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

/// An enum with a stable storage code per variant.
pub trait Code: Sized + Copy {
    /// Storage code of the variant.
    fn code(self) -> u16;

    /// Variant for `code`, if this build knows it.
    fn from_code(code: u16) -> Option<Self>;
}

/// Implements [`Code`] from a `Variant = code` table. `code` is an exhaustive
/// match (a new variant without a code does not compile) and a duplicated code
/// is an unreachable pattern in `from_code`.
#[macro_export]
macro_rules! codes {
    ($ty:ty { $($variant:ident = $code:literal),+ $(,)? }) => {
        impl $crate::code::Code for $ty {
            fn code(self) -> u16 {
                match self {
                    $(Self::$variant => $code,)+
                }
            }

            fn from_code(code: u16) -> Option<Self> {
                match code {
                    $($code => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

/// A set of variants of a [`Code`] enum, stored as a bit mask: bit `n − 1`
/// is the variant with code `n` (codes 1 ..= 64).
///
/// Bits of codes this build does not know are kept, so reading and writing
/// a mask from a newer build loses nothing; iteration only yields known
/// variants.
pub struct CodeSet<T> {
    bits: u64,
    marker: PhantomData<fn() -> T>,
}

impl<T: Code> CodeSet<T> {
    /// No variant.
    pub const EMPTY: Self = Self {
        bits: 0,
        marker: PhantomData,
    };

    /// From a stored mask.
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        Self {
            bits,
            marker: PhantomData,
        }
    }

    /// The mask, for storage.
    #[must_use]
    pub const fn bits(self) -> u64 {
        self.bits
    }

    /// Bit of `value`; `None` for codes outside 1 ..= 64.
    fn bit(value: T) -> Option<u64> {
        let code = value.code();
        (1..=64).contains(&code).then(|| 1_u64 << (code - 1))
    }

    /// Whether `value` is in the set.
    #[must_use]
    pub fn contains(self, value: T) -> bool {
        Self::bit(value).is_some_and(|bit| self.bits & bit != 0)
    }

    /// Add `value`. Variants with codes above 64 cannot be stored and are
    /// ignored (none exists; the code tables pin them).
    pub fn insert(&mut self, value: T) {
        if let Some(bit) = Self::bit(value) {
            self.bits |= bit;
        }
    }

    /// The set with `value` added.
    #[must_use]
    pub fn with(mut self, value: T) -> Self {
        self.insert(value);
        self
    }

    /// Take `value` out (unknown bits stay).
    pub fn remove(&mut self, value: T) {
        if let Some(bit) = Self::bit(value) {
            self.bits &= !bit;
        }
    }

    /// The set without `value`.
    #[must_use]
    pub fn without(mut self, value: T) -> Self {
        self.remove(value);
        self
    }

    /// Whether nothing is in the set (unknown bits included).
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.bits == 0
    }

    /// Whether every member of `self`, unknown bits included, is in `other`.
    #[must_use]
    pub const fn is_subset(self, other: Self) -> bool {
        self.bits & !other.bits == 0
    }

    /// Whether the sets share a member.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.bits & other.bits != 0
    }

    /// Known members, in code order.
    pub fn iter(self) -> impl Iterator<Item = T> {
        (1..=64_u16)
            .filter(move |code| self.bits & (1_u64 << (code - 1)) != 0)
            .filter_map(T::from_code)
    }
}

impl<T: Code> FromIterator<T> for CodeSet<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut set = Self::EMPTY;
        for value in iter {
            set.insert(value);
        }
        set
    }
}

// Manual impls: derives would require the same traits of `T`.
impl<T> Clone for CodeSet<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for CodeSet<T> {}

impl<T> Default for CodeSet<T> {
    fn default() -> Self {
        Self {
            bits: 0,
            marker: PhantomData,
        }
    }
}

impl<T> PartialEq for CodeSet<T> {
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits
    }
}

impl<T> Eq for CodeSet<T> {}

impl<T> Hash for CodeSet<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bits.hash(state);
    }
}

impl<T: Code + fmt::Debug> fmt::Debug for CodeSet<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}
