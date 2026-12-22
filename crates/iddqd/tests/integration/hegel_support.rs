use hegel::{TestCase, generators as gs};
use iddqd::internal::ValidateCompact;
use iddqd_test_utils::{naive_map::NaiveMap, test_item::TestItem};
use std::{
    cmp::Ordering,
    collections::VecDeque,
    ops::{Bound, Deref, DerefMut, RangeBounds},
};

/// The maximum code point for key2 characters.
///
/// We set a fairly low value here to ensure that more collisions happen in the
/// key2 space.
const MAX_KEY2_CODEPOINT: u8 = 0x7f;

/// Returns a [`TestItem`] with random keys and values.
#[hegel::composite]
pub(crate) fn test_item(tc: &TestCase) -> TestItem {
    let key1 = draw_random_key1(tc);
    let key2 = draw_random_key2(tc);
    let key3 = draw_random_key3(tc);
    let value = tc.draw(gs::text());
    TestItem::new(key1, key2, key3, value)
}

/// Draws a batch of non-repeating [`TestItem`]s to fill the map.
pub(crate) fn draw_fill_batch(tc: &TestCase) -> Vec<TestItem> {
    // This is written in this style to try and minimize collisions with as few
    // random draws as possible.
    //
    // Generate a random base for the first key.
    let start = tc.draw(gs::integers::<u8>());
    // Generate a random count of items to fill the map. Bounding the count by
    // MAX_KEY2_CODEPOINT keeps key2 inside the 0..=MAX_KEY2_CODEPOINT codepoint
    // space that random key2 draws also use.
    let count_minus_one =
        tc.draw(gs::integers::<u8>().max_value(MAX_KEY2_CODEPOINT));
    (0..=count_minus_one)
        .map(|i| {
            // key1 stays collision-free because `wrapping_add` of the constant
            // `start` is injective over this i range (there are at most 128
            // values, while u8 can have 256 different values).
            let key1 = start.wrapping_add(i);
            //  Likewise, key2 is collision-free.
            let key2 = char::from(i);
            TestItem::new(key1, key2, format!("fill-{i}"), format!("fill-{i}"))
        })
        .collect()
}

/// Draws a batch of fully random [`TestItem`]s.
///
/// Unlike [`draw_fill_batch`], the keys are drawn at random rather than laid
/// out to avoid collisions. The key1 and key2 spaces are small, so a batch of
/// any appreciable size is likely to contain duplicate keys. This exercises
/// duplicate-key handling, such as serde's rejection of a sequence with
/// repeated keys.
#[cfg(feature = "serde")]
pub(crate) fn draw_random_batch(tc: &TestCase) -> Vec<TestItem> {
    tc.draw(gs::vecs(test_item()).max_size(32))
}

/// Returns a shuffled copy of the given slice.
pub(crate) fn draw_shuffle<T: Clone>(tc: &TestCase, items: &[T]) -> Vec<T> {
    let mut out = items.to_vec();
    if out.len() < 2 {
        return out;
    }
    // This is a simple Fisher-Yates shuffle (Durstenfeld variant, low to high).
    for i in 0..out.len() - 1 {
        let j = tc.draw(
            gs::integers::<usize>().min_value(i).max_value(out.len() - 1),
        );
        out.swap(i, j);
    }
    out
}

/// Draws a random key1 value.
///
/// This is likely to collide with existing key1 values in the map, since the u8
/// space is small.
pub(crate) fn draw_random_key1(tc: &TestCase) -> u8 {
    tc.draw(gs::integers::<u8>())
}

/// Draws a random key2 value.
///
/// This is likely to collide with existing key2 values in the map, since
/// `MAX_KEY2_CODEPOINT` is small.
pub(crate) fn draw_random_key2(tc: &TestCase) -> char {
    tc.draw(gs::characters().max_codepoint(u32::from(MAX_KEY2_CODEPOINT)))
}

/// Draws a random key3 string.
///
/// This is unlikely to match any of the existing key3 strings in the map.
pub(crate) fn draw_random_key3(tc: &TestCase) -> String {
    tc.draw(gs::text())
}

fn draw_lookup_key1_in(tc: &TestCase, items: &[TestItem]) -> u8 {
    if !items.is_empty() && tc.draw(gs::booleans()) {
        let idx = tc.draw(gs::integers::<usize>().max_value(items.len() - 1));
        items[idx].key1
    } else {
        draw_random_key1(tc)
    }
}

fn draw_lookup_key2_in(tc: &TestCase, items: &[TestItem]) -> char {
    if !items.is_empty() && tc.draw(gs::booleans()) {
        let idx = tc.draw(gs::integers::<usize>().max_value(items.len() - 1));
        items[idx].key2
    } else {
        draw_random_key2(tc)
    }
}

fn draw_lookup_key3_in(tc: &TestCase, items: &[TestItem]) -> String {
    if !items.is_empty() && tc.draw(gs::booleans()) {
        let idx = tc.draw(gs::integers::<usize>().max_value(items.len() - 1));
        items[idx].key3.clone()
    } else {
        draw_random_key3(tc)
    }
}

pub(crate) fn draw_lookup_key1(tc: &TestCase, naive: &NaiveMap) -> u8 {
    draw_lookup_key1_in(tc, naive.items())
}

pub(crate) fn draw_lookup_key2(tc: &TestCase, naive: &NaiveMap) -> char {
    draw_lookup_key2_in(tc, naive.items())
}

pub(crate) fn draw_lookup_key3(tc: &TestCase, naive: &NaiveMap) -> String {
    draw_lookup_key3_in(tc, naive.items())
}

pub(crate) fn draw_lookup_keys12(
    tc: &TestCase,
    naive: &NaiveMap,
) -> (u8, char) {
    (
        draw_lookup_key1_in(tc, naive.items()),
        draw_lookup_key2_in(tc, naive.items()),
    )
}

pub(crate) fn draw_lookup_keys123(
    tc: &TestCase,
    naive: &NaiveMap,
) -> (u8, char, String) {
    (
        draw_lookup_key1_in(tc, naive.items()),
        draw_lookup_key2_in(tc, naive.items()),
        draw_lookup_key3_in(tc, naive.items()),
    )
}

pub(crate) const MAX_PANIC_KEY: u32 = 63;

/// The largest countdown to arm an operation with.
///
/// The longest observed per-op user-call count is just over 500 (bulk ops like
/// `retain`/`extend` on a filled map), so this leaves some headroom above that.
pub(crate) const MAX_ARMED: u32 = 639;

/// Which end of a double-ended iterator to take the next item from.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Direction {
    Front,
    Back,
}

impl Direction {
    pub(crate) const ALL: [Self; 2] = [Self::Front, Self::Back];
}

/// Draws a non-empty pattern of directions for [`drain_in_directions`].
pub(crate) fn draw_directions(tc: &TestCase) -> Vec<Direction> {
    tc.draw(gs::vecs(gs::sampled_from(&Direction::ALL)).min_size(1).max_size(8))
}

/// Drains `iter`, taking items from the ends that `directions` gives, and
/// returns each item along with the end it came from.
///
/// `directions` is repeated until `iter` is exhausted, so a short pattern mixes
/// forward, backward and interleaved walks. Once `iter` is exhausted, this
/// checks that it stays exhausted from both ends.
///
/// # Panics
///
/// Panics if `directions` is empty.
pub(crate) fn drain_in_directions<I: DoubleEndedIterator>(
    mut iter: I,
    directions: &[Direction],
) -> Vec<(Direction, I::Item)> {
    assert!(!directions.is_empty(), "directions should be non-empty");
    let mut yielded = Vec::new();
    for &direction in directions.iter().cycle() {
        let next = match direction {
            Direction::Front => iter.next(),
            Direction::Back => iter.next_back(),
        };
        match next {
            Some(item) => yielded.push((direction, item)),
            None => break,
        }
    }
    assert!(iter.next().is_none(), "iterator is fused (next)");
    assert!(iter.next_back().is_none(), "iterator is fused (next_back)");
    yielded
}

/// Code to draw a range.
///
/// Used to test range queries on ordered maps.
#[derive(Debug)]
pub(crate) enum DrawnRange<K> {
    Range(K, K),
    RangeInclusive(K, K),
    RangeFrom(K),
    RangeTo(K),
    RangeToInclusive(K),
    RangeFull,
    Bounds(Bound<K>, Bound<K>),
}

impl<K: Copy + Ord> DrawnRange<K> {
    pub(crate) fn draw<F>(tc: &TestCase, mut draw_key: F) -> Self
    where
        F: FnMut(&TestCase) -> K,
    {
        let shape = tc.draw(gs::sampled_from(&RangeShape::ALL));
        let start = draw_key(tc);
        // Reusing the start key half the time makes empty ranges like `3..3`
        // common. Drawing the two keys independently makes backwards ranges
        // common too.
        let end = if tc.draw(gs::booleans()) { start } else { draw_key(tc) };
        match shape {
            RangeShape::Range => Self::Range(start, end),
            RangeShape::RangeInclusive => Self::RangeInclusive(start, end),
            RangeShape::RangeFrom => Self::RangeFrom(start),
            RangeShape::RangeTo => Self::RangeTo(end),
            RangeShape::RangeToInclusive => Self::RangeToInclusive(end),
            RangeShape::RangeFull => Self::RangeFull,
            RangeShape::Bounds => {
                let kinds = [
                    Bound::Included(()),
                    Bound::Excluded(()),
                    Bound::Unbounded,
                ];
                let start_kind: Bound<()> = tc.draw(gs::sampled_from(&kinds));
                let end_kind: Bound<()> = tc.draw(gs::sampled_from(&kinds));
                Self::Bounds(start_kind.map(|()| start), end_kind.map(|()| end))
            }
        }
    }

    pub(crate) fn bounds(&self) -> (Bound<K>, Bound<K>) {
        match *self {
            Self::Range(start, end) => {
                (Bound::Included(start), Bound::Excluded(end))
            }
            Self::RangeInclusive(start, end) => {
                (Bound::Included(start), Bound::Included(end))
            }
            Self::RangeFrom(start) => {
                (Bound::Included(start), Bound::Unbounded)
            }
            Self::RangeTo(end) => (Bound::Unbounded, Bound::Excluded(end)),
            Self::RangeToInclusive(end) => {
                (Bound::Unbounded, Bound::Included(end))
            }
            Self::RangeFull => (Bound::Unbounded, Bound::Unbounded),
            Self::Bounds(start, end) => (start, end),
        }
    }

    pub(crate) fn naive_items<'a, F>(
        &self,
        naive: &'a NaiveMap,
        key_of: F,
    ) -> VecDeque<&'a TestItem>
    where
        F: Fn(&TestItem) -> K,
    {
        let bounds = self.bounds();
        let mut items: Vec<_> = naive
            .iter()
            .filter(|item| bounds.contains(&key_of(item)))
            .collect();
        items.sort_by_key(|item| key_of(item));
        items.into()
    }

    pub(crate) fn compare_key_by<F>(&self, key_cmp_bound: F) -> Ordering
    where
        F: Fn(&K) -> Ordering,
    {
        let (start, end) = self.bounds();
        let before_start = match start {
            Bound::Included(start) => match key_cmp_bound(&start) {
                Ordering::Less => true,
                Ordering::Equal | Ordering::Greater => false,
            },
            Bound::Excluded(start) => match key_cmp_bound(&start) {
                Ordering::Less | Ordering::Equal => true,
                Ordering::Greater => false,
            },
            Bound::Unbounded => false,
        };
        if before_start {
            return Ordering::Less;
        }
        let after_end = match end {
            Bound::Included(end) => match key_cmp_bound(&end) {
                Ordering::Less | Ordering::Equal => false,
                Ordering::Greater => true,
            },
            Bound::Excluded(end) => match key_cmp_bound(&end) {
                Ordering::Less => false,
                Ordering::Equal | Ordering::Greater => true,
            },
            Bound::Unbounded => false,
        };
        if after_end { Ordering::Greater } else { Ordering::Equal }
    }
}

#[derive(Clone, Copy, Debug)]
enum RangeShape {
    Range,
    RangeInclusive,
    RangeFrom,
    RangeTo,
    RangeToInclusive,
    RangeFull,
    Bounds,
}

impl RangeShape {
    const ALL: [Self; 7] = [
        Self::Range,
        Self::RangeInclusive,
        Self::RangeFrom,
        Self::RangeTo,
        Self::RangeToInclusive,
        Self::RangeFull,
        Self::Bounds,
    ];
}

pub(crate) fn walk_range<I>(
    iter: I,
    directions: &[Direction],
    mut expected: VecDeque<&TestItem>,
) -> Vec<I::Item>
where
    I: DoubleEndedIterator,
    I::Item: Deref<Target = TestItem>,
{
    let yielded = drain_in_directions(iter, directions);
    let mut items = Vec::with_capacity(yielded.len());
    for (direction, actual) in yielded {
        let expected_item = match direction {
            Direction::Front => expected.pop_front(),
            Direction::Back => expected.pop_back(),
        };
        let Some(expected_item) = expected_item else {
            panic!("range yielded {:?}, expected end", *actual);
        };
        assert_eq!(&*actual, expected_item);
        items.push(actual);
    }
    assert!(expected.is_empty(), "range ended early, expected {expected:?}");
    items
}

pub(crate) fn write_through_yielded<R>(yielded: Vec<R>, naive: &mut NaiveMap)
where
    R: DerefMut<Target = TestItem>,
{
    // These writes check that changes made through `range_mut` and
    // `range_by_mut` reach the map. Appending to the value always changes it.
    for mut item in yielded {
        item.value.push('+');
        naive
            .get1_mut(item.key1)
            .expect("an item yielded by a mutable range is in the naive map")
            .value
            .push('+');
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompactnessChange {
    /// The operation makes the map non-compact.
    NoLongerCompact,
    /// The operation makes the map compact.
    BecomesCompact,
    /// The operation doesn't change compactness.
    NoChange,
}

impl CompactnessChange {
    /// Returns an instance of `Self` corresponding to the number of elements
    /// displaced during an overwrite.
    ///
    /// If 0 or 1 items are displaced, the compactness of the map doesn't
    /// change. If 2 or more items are displaced, there's a new hole in the item
    /// set.
    pub(crate) fn for_overwrite(displaced: usize) -> Self {
        if displaced < 2 { Self::NoChange } else { Self::NoLongerCompact }
    }

    /// Applies this compactness change to the given compactness state.
    pub(crate) fn apply(self, compactness: ValidateCompact) -> ValidateCompact {
        match self {
            CompactnessChange::NoLongerCompact => ValidateCompact::NonCompact,
            CompactnessChange::BecomesCompact => ValidateCompact::Compact,
            CompactnessChange::NoChange => compactness,
        }
    }
}
