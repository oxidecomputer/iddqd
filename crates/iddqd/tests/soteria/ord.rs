//! Key types for adversarial `Ord` implementations.
//!
//! Used by ordered-map proofs.

use core::{
    cmp::Ordering,
    hash::{Hash, Hasher},
};

/// A key whose `Ord` is arbitrarily adversarial (lawless): every comparison
/// returns a fresh nondeterministic `Ordering`, so the order is non-reflexive,
/// non-transitive, and inconsistent from one call to the next.
///
/// This is the symbolic stand-in for arbitrarily buggy user `Ord` code, and the
/// `Ord` analog of [`LawlessHasher`](crate::hasher::LawlessHasher). `Hash`
/// stays lawful: the change-detection hash the map caches is not part of what
/// we're proving here (we already have tests for that).
#[derive(Clone, Copy, Debug)]
pub(crate) struct LawlessKey(pub(crate) u8);

impl PartialEq for LawlessKey {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for LawlessKey {}

impl PartialOrd for LawlessKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for LawlessKey {
    fn cmp(&self, _other: &Self) -> Ordering {
        // A fresh symbolic ordering per call. This is maximally adversarial.
        let n: u8 = soteria::nondet_bytes();
        soteria::assume(n < 3);
        match n {
            0 => Ordering::Less,
            1 => Ordering::Equal,
            _ => Ordering::Greater,
        }
    }
}

impl Hash for LawlessKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}
