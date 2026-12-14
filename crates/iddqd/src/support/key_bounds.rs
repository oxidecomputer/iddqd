use core::ops::{
    Bound, Range, RangeBounds, RangeFrom, RangeFull, RangeInclusive, RangeTo,
    RangeToInclusive,
};

/// Used to convert a range into start and end bounds, consuming the range by
/// value.
///
/// [`IdOrdMap::range_mut`] uses this to accept range syntax while taking owned
/// keys. See [_Mutable lookups take owned keys_] for why owned keys are
/// necessary for mutable range queries.
///
/// This is a stand-in for the standard library's [`IntoBounds`], which is
/// unstable as of Rust 1.100 ([rust-lang/rust#136903]). This trait is sealed,
/// so it can't be implemented outside of this crate.
///
/// [`IdOrdMap::range_mut`]: crate::IdOrdMap::range_mut
/// [`IdOrdMap::get_mut`]: crate::IdOrdMap::get_mut
/// [_Mutable lookups take owned keys_]:
///     crate#mutable-lookups-take-owned-keys
/// [`IntoBounds`]: https://doc.rust-lang.org/std/ops/trait.IntoBounds.html
/// [rust-lang/rust#136903]: https://github.com/rust-lang/rust/issues/136903
pub trait IntoKeyBounds<K>: private::Sealed<K> {
    /// Convert this range into the start and end bounds. Returns `(start_bound,
    /// end_bound)`.
    fn into_key_bounds(self) -> (Bound<K>, Bound<K>);
}

impl<K> private::Sealed<K> for Range<K> {}

impl<K> IntoKeyBounds<K> for Range<K> {
    #[inline]
    fn into_key_bounds(self) -> (Bound<K>, Bound<K>) {
        (Bound::Included(self.start), Bound::Excluded(self.end))
    }
}

impl<K> private::Sealed<K> for RangeInclusive<K> {}

impl<K> IntoKeyBounds<K> for RangeInclusive<K> {
    #[inline]
    fn into_key_bounds(self) -> (Bound<K>, Bound<K>) {
        // This matches core's `IntoBounds` impl for `RangeInclusive`. Once the
        // range has been iterated to the end, that impl returns `Excluded(end)`
        // instead of `Included(end)`, so the range is empty. Core checks the
        // private `exhausted` field, which we can't read, but `end_bound`
        // returns `Excluded` in exactly that case.
        let end_is_excluded = match self.end_bound() {
            Bound::Included(_) => false,
            Bound::Excluded(_) => true,
            Bound::Unbounded => {
                unreachable!("RangeInclusive always has a bounded end")
            }
        };
        let (start, end) = self.into_inner();
        let end = if end_is_excluded {
            Bound::Excluded(end)
        } else {
            Bound::Included(end)
        };
        (Bound::Included(start), end)
    }
}

impl<K> private::Sealed<K> for RangeFrom<K> {}

impl<K> IntoKeyBounds<K> for RangeFrom<K> {
    #[inline]
    fn into_key_bounds(self) -> (Bound<K>, Bound<K>) {
        (Bound::Included(self.start), Bound::Unbounded)
    }
}

impl<K> private::Sealed<K> for RangeTo<K> {}

impl<K> IntoKeyBounds<K> for RangeTo<K> {
    #[inline]
    fn into_key_bounds(self) -> (Bound<K>, Bound<K>) {
        (Bound::Unbounded, Bound::Excluded(self.end))
    }
}

impl<K> private::Sealed<K> for RangeToInclusive<K> {}

impl<K> IntoKeyBounds<K> for RangeToInclusive<K> {
    #[inline]
    fn into_key_bounds(self) -> (Bound<K>, Bound<K>) {
        (Bound::Unbounded, Bound::Included(self.end))
    }
}

impl<K> private::Sealed<K> for RangeFull {}

impl<K> IntoKeyBounds<K> for RangeFull {
    #[inline]
    fn into_key_bounds(self) -> (Bound<K>, Bound<K>) {
        (Bound::Unbounded, Bound::Unbounded)
    }
}

impl<K> private::Sealed<K> for (Bound<K>, Bound<K>) {}

impl<K> IntoKeyBounds<K> for (Bound<K>, Bound<K>) {
    #[inline]
    fn into_key_bounds(self) -> (Bound<K>, Bound<K>) {
        self
    }
}

mod private {
    pub trait Sealed<K> {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn into_key_bounds_matches_range_bounds() {
        fn check<R>(range: R)
        where
            R: RangeBounds<u32> + IntoKeyBounds<u32>,
        {
            let expected =
                (range.start_bound().cloned(), range.end_bound().cloned());
            assert_eq!(range.into_key_bounds(), expected);
        }

        check(1..3);
        check(1..=3);
        check(1..);
        check(..3);
        check(..=3);
        check(..);
        check((Bound::Excluded(1), Bound::Included(3)));

        let mut exhausted = 1..=1;
        assert_eq!(exhausted.next(), Some(1));
        assert_eq!(exhausted.next(), None);
        check(exhausted);
    }
}
