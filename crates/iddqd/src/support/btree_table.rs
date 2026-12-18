//! A "table" of b-tree-based indexes.
//!
//! Similar to [`super::hash_table::MapHashTable`], b-tree based tables store
//! integers (that are indexes corresponding to items), but use an external
//! comparator, passed in as a closure on each search.
//!
//! # The no-duplicate invariant
//!
//! No two entries in a [`MapBTreeTable`] hold the same [`ItemIndex`].
//!
//! Unsafe code relies on this invariant without checking it at the point of
//! use.
//!
//! * `IdOrdMap`'s `IterMut` walks the tree and calls `ItemSlotsPtr::get_mut`
//!   once per entry. That call checks that the slot is in bounds and occupied,
//!   but it does not check that it has not seen the same index before. If the
//!   tree held an index twice, `IterMut` would hand out two `&mut T` to the
//!   same slot.
//!
//! * `IdOrdMap`'s `RangeMut` relies on the invariant in the same way. It walks
//!   the entries that `BTree::range` returns, and calls `ItemSlotsPtr::get_mut`
//!   once per entry.
//!
//! Only two operations can add or change an index in the tree, and each one
//! maintains the invariant:
//!
//! * [`MapBTreeTable::prepare_insert`] inserts an index that is vacant in the
//!   item set, so it cannot already be in the tree. Even if a user `Ord` lies,
//!   [`cmp_with_index`] never returns `Equal` for two different indexes, so
//!   `BTree::entry` cannot land on an existing entry.
//! * [`MapBTreeTable::remap_indexes`] rewrites every index through an
//!   injective map, and it checks every index before it writes any, so a
//!   panic cannot leave the tree half rewritten.
//!
//! The invariant also relies on the supporting fact that the tree only holds
//! indexes of occupied slots. `IdOrdMap` maintains that by:
//!
//! * Removing an entry from the tree before it frees the slot.
//! * Clearing the tree before it drops the items.
//!
//! A stale index would let a later insert reuse the slot and produce a
//! duplicate.

use super::{
    ItemIndex,
    alloc::Allocator,
    item_set::{IndexRemap, ItemSet, VacantIndex},
    map_hash::MapHash,
};
use crate::internal::{
    TableValidationError, ValidateCompact, table_validation_fail,
};
use alloc::vec::Vec;
use core::{cmp::Ordering, hash::Hash, iter::Copied, ops::Bound};
use equivalent::Comparable;
use iddqd_btree::{BTree, Entry, OccupiedEntry, VacantEntry};

/// A B-tree-based table with an external comparator.
#[derive(Clone, Debug, Default)]
pub(crate) struct MapBTreeTable {
    items: BTree<ItemIndex>,
    // We use foldhash directly here because we allow compiling with std but
    // without the default-hasher. std turns on foldhash but not the default
    // hasher.
    hash_state: foldhash::fast::FixedState,
}

impl MapBTreeTable {
    pub(crate) const fn new() -> Self {
        Self {
            items: BTree::new(),
            // FixedState::with_seed XORs the passed in seed with a fixed
            // high-entropy value.
            hash_state: foldhash::fast::FixedState::with_seed(0),
        }
    }

    #[doc(hidden)]
    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    #[doc(hidden)]
    pub(crate) fn validate<T, A: Allocator>(
        &self,
        items: &ItemSet<T, A>,
        compactness: ValidateCompact,
    ) -> Result<(), TableValidationError> {
        if self.len() != items.len() {
            table_validation_fail!(
                "expected length {}, was {}",
                items.len(),
                self.len(),
            );
        }

        // With the length check above, the duplicate check in either mode
        // below, and `ItemSet::validate` having run first, this means the table
        // and the occupied slots of the item set correspond exactly.
        let mut indexes: Vec<ItemIndex> = Vec::with_capacity(self.len());
        for &index in self.items.iter() {
            if items.get(index).is_none() {
                table_validation_fail!(
                    "index {} does not point to an occupied slot in the \
                     item set",
                    index,
                );
            }
            indexes.push(index);
        }
        // A sort and dedup is equivalent to a `BTreeSet`, but is much faster
        // under the Soteria model checker.
        indexes.sort_unstable();

        match compactness {
            ValidateCompact::Compact => {
                // All items between 0 (inclusive) and self.len() (exclusive)
                // are present, and there are no duplicates.
                for (i, index) in indexes.iter().enumerate() {
                    if index.as_u32() as usize != i {
                        table_validation_fail!(
                            "value at index {i} should be {i}, was {index}",
                        );
                    }
                }
            }
            ValidateCompact::NonCompact => {
                // There should be no duplicates.
                let total = indexes.len();
                indexes.dedup();
                if indexes.len() != total {
                    table_validation_fail!(
                        "expected {} values with no duplicates, but only found \
                         {} values (unique values: {:?})",
                        total,
                        indexes.len(),
                        indexes,
                    );
                }
            }
        }

        Ok(())
    }

    #[inline]
    pub(crate) fn first(&self) -> Option<ItemIndex> {
        self.items.first().copied()
    }

    #[inline]
    pub(crate) fn last(&self) -> Option<ItemIndex> {
        self.items.last().copied()
    }

    pub(crate) fn find_index<K, Q, F>(
        &self,
        key: &Q,
        lookup: F,
    ) -> Option<ItemIndex>
    where
        K: Ord,
        Q: ?Sized + Comparable<K>,
        F: Fn(ItemIndex) -> K,
    {
        // `BTree` wants to know how the stored element compares to the one being
        // looked for. `Comparable` only goes the other way (`key.compare(stored)`),
        // so reverse the result.
        self.items
            .find(|&stored| key.compare(&lookup(stored)).reverse())
            .copied()
    }

    /// Returns the indexes whose keys are between `start` and `end`, in key
    /// order.
    ///
    /// `start` and `end` have the same meaning as in [`RangeBounds`]. For
    /// example, `(Included(a), Excluded(b))` selects the keys `k` with
    /// `a <= k` and `k < b`.
    ///
    /// `lookup` and the user's `Ord` (through `Comparable`) are only called
    /// during this call. The returned iterator walks the tree without calling
    /// either of them.
    ///
    /// [`RangeBounds`]: core::ops::RangeBounds
    pub(crate) fn range<K, Q, F>(
        &self,
        start: Bound<&Q>,
        end: Bound<&Q>,
        lookup: F,
    ) -> Range<'_>
    where
        K: Ord,
        Q: ?Sized + Comparable<K>,
        F: Fn(ItemIndex) -> K,
    {
        // `BTree::range` expects the comparator to return `Less` for stored
        // elements below the range, `Greater` for those above it, and `Equal`
        // for those in it. Each comparison below is `q.compare(&key)`, which
        // compares the bound to the key. That's the reverse of what
        // `BTree::range` wants, so flip the direction. For example, a key is
        // below `Included(q)` when `q.compare(&key)` returns `Greater`.
        self.range_by(|stored| {
            let key = lookup(stored);
            let before_start = match start {
                Bound::Included(q) => match q.compare(&key) {
                    Ordering::Less | Ordering::Equal => false,
                    Ordering::Greater => true,
                },
                Bound::Excluded(q) => match q.compare(&key) {
                    Ordering::Less => false,
                    Ordering::Equal | Ordering::Greater => true,
                },
                Bound::Unbounded => false,
            };
            if before_start {
                return Ordering::Less;
            }
            let after_end = match end {
                Bound::Included(q) => match q.compare(&key) {
                    Ordering::Less => true,
                    Ordering::Equal | Ordering::Greater => false,
                },
                Bound::Excluded(q) => match q.compare(&key) {
                    Ordering::Less | Ordering::Equal => true,
                    Ordering::Greater => false,
                },
                Bound::Unbounded => false,
            };
            if after_end { Ordering::Greater } else { Ordering::Equal }
        })
    }

    /// Returns the indexes indicated by `cmp` to be in the range, in key order.
    ///
    /// `cmp` is only called during this call. The returned iterator walks the
    /// tree without calling it.
    pub(crate) fn range_by<F>(&self, mut cmp: F) -> Range<'_>
    where
        F: FnMut(ItemIndex) -> Ordering,
    {
        self.items.range(|&stored| cmp(stored)).copied()
    }

    pub(crate) fn prepare_insert<K, Q, F>(
        &mut self,
        index: VacantIndex<'_>,
        key: &Q,
        lookup: F,
    ) -> PreparedBTreeInsert<'_>
    where
        K: Ord,
        Q: ?Sized + Comparable<K>,
        F: Fn(ItemIndex) -> K,
    {
        let index = index.index();
        match self.items.entry(cmp_with_index(index, key, lookup)) {
            Entry::Occupied(_) => {
                panic!("internal map already contains index {index}")
            }
            Entry::Vacant(entry) => PreparedBTreeInsert { entry, index },
        }
    }

    pub(crate) fn prepare_remove<K, F>(
        &mut self,
        index: ItemIndex,
        key: &K,
        lookup: F,
    ) -> PreparedBTreeRemove<'_>
    where
        F: Fn(ItemIndex) -> K,
        K: Ord,
    {
        match self.items.entry(cmp_with_index(index, key, lookup)) {
            Entry::Occupied(entry) => PreparedBTreeRemove {
                inner: PreparedBTreeRemoveInner::Occupied(entry),
            },
            Entry::Vacant(_) => {
                // The comparator-based search missed an entry that
                // `remove_by_index` has just confirmed lives in the item set.
                // The most likely cause is a hash-blind key mutation that
                // `RefMut` could not detect: the tree's structural order is
                // now wrong, so a binary search walks past the physical
                // entry.
                //
                // This is a signal to the caller to fall back to the linear
                // `remove_exact` fallback when it commits the change.
                PreparedBTreeRemove { inner: PreparedBTreeRemoveInner::Missing }
            }
        }
    }

    pub(crate) fn remove_exact(&mut self, index: ItemIndex) {
        // If an item key was changed without detection, the B-tree order can be
        // wrong. A comparator-based search may then miss the physical entry for
        // this index. Fall back to a linear exact-index cleanup before the
        // item slot can be reused.
        // (`BTree::retain` doesn't do any comparisons, so it finds the entry
        // even when the tree is out of order.)
        self.items.retain(|stored| *stored != index);
    }

    pub(crate) fn retain<F>(&mut self, mut f: F)
    where
        F: FnMut(ItemIndex) -> bool,
    {
        self.items.retain(|index| f(*index));
    }

    /// Rewrites every stored index in `tables` via `remap`.
    ///
    /// Called after [`ItemSet::compact`] compacts the backing items buffer.
    /// Each stored index needs to be rewritten to point at the item's new
    /// position.
    ///
    /// We do not rebuild the tree. [`IndexRemap`] preserves relative
    /// order, so the tree's iteration order — which is the user's
    /// `Ord` over items — matches before and after the rewrite. Only
    /// the stored index values change; node structure, pointers, and
    /// the user-visible total order are all preserved. The walk is
    /// O(N) with no comparator calls and no allocations.
    ///
    /// [`ItemSet::compact`]: super::item_set::ItemSet::compact
    pub(crate) fn remap_indexes<const N: usize>(
        tables: [&mut Self; N],
        remap: &IndexRemap,
    ) {
        // Walk the B-trees twice: once to check every index, then once to
        // rewrite them.
        //
        // Why? `remap.remap` panics if compaction vacated the index. That can't
        // happen while the B-trees are structurally sound and only hold valid
        // indexes. But suppose it did, and we checked and rewrote in a single
        // walk. What would happen then?
        //
        // * The walk would rewrite some indexes, then panic on the bad one.
        // * The tree would be left half-rewritten.
        // * An index that was rewritten could now equal one that wasn't, so
        //   the tree would hold the same index twice, breaking the
        //   no-duplicate-index invariant.
        //
        // With two walks, the first one panics before anything is rewritten,
        // and the trees are unchanged.
        //
        // With more than one tree, every tree must be checked before any are
        // rewritten. Otherwise, a panic while checking a later tree would leave
        // some trees rewritten and others not. (This is all defense in depth --
        // we generally assume the trees are structurally sound.)
        for table in &tables {
            for &index in table.items.iter() {
                remap.remap(index);
            }
        }
        // `remap` is injective on the indexes stored here (compaction assigns
        // each occupied slot a distinct new position), so distinct entries
        // stay distinct.
        for table in tables {
            for index in table.items.iter_mut() {
                *index = remap.remap(*index);
            }
        }
    }

    /// Clears the B-tree table, removing all items.
    #[inline]
    pub(crate) fn clear(&mut self) {
        self.items.clear();
    }

    pub(crate) fn iter(&self) -> Iter<'_> {
        self.items.iter().copied()
    }

    pub(crate) fn into_iter(self) -> IntoIter {
        self.items.into_iter()
    }

    pub(crate) fn state(&self) -> &foldhash::fast::FixedState {
        &self.hash_state
    }

    pub(crate) fn compute_hash<K: Hash>(&self, key: K) -> MapHash {
        MapHash::compute(&self.hash_state, key)
    }
}

pub(crate) type Iter<'a> = Copied<iddqd_btree::Iter<'a, ItemIndex>>;

pub(crate) type Range<'a> = Copied<iddqd_btree::Range<'a, ItemIndex>>;

pub(crate) type IntoIter = iddqd_btree::IntoIter<ItemIndex>;

pub(crate) struct PreparedBTreeInsert<'a> {
    entry: VacantEntry<'a, ItemIndex>,
    index: ItemIndex,
}

impl PreparedBTreeInsert<'_> {
    pub(crate) fn insert(self) {
        self.entry.insert(self.index);
    }
}

pub(crate) struct PreparedBTreeRemove<'a> {
    inner: PreparedBTreeRemoveInner<'a>,
}

enum PreparedBTreeRemoveInner<'a> {
    Occupied(OccupiedEntry<'a, ItemIndex>),
    Missing,
}

impl PreparedBTreeRemove<'_> {
    pub(crate) fn remove(self) -> bool {
        match self.inner {
            PreparedBTreeRemoveInner::Occupied(entry) => {
                entry.remove();
                true
            }
            PreparedBTreeRemoveInner::Missing => false,
        }
    }
}

/// Returns a closure for `BTree::entry` that compares a stored index with the
/// item at `index`, whose key is `key`.
///
/// This is used to insert or remove that exact index.
fn cmp_with_index<'a, K, Q, F>(
    index: ItemIndex,
    key: &'a Q,
    lookup: F,
) -> impl FnMut(&ItemIndex) -> Ordering + 'a
where
    Q: ?Sized + Comparable<K>,
    F: 'a + Fn(ItemIndex) -> K,
    K: Ord,
{
    move |&stored| {
        if stored == index {
            // Two entries with the same index are equal, whatever the user's
            // `Ord` says. Together with the tiebreaker below, this means the
            // comparator returns `Equal` only for the same index, which is
            // what `prepare_insert` and `prepare_remove` need to keep the
            // no-duplicate invariant in the module docs.
            return Ordering::Equal;
        }
        // The tiebreaker (then_with) preserves bijection when the user `Ord`
        // returns `Equal` for distinct keys: if the comparison returns equal,
        // then the indexes are the same. Without this, `BTree::entry` could
        // land on the wrong physical index during `prepare_remove`.
        //
        // in `find_index`, the comparison is reversed, because `BTree` closures
        // return how the stored element compares to the one being looked for.
        key.compare(&lookup(stored)).reverse().then_with(|| stored.cmp(&index))
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::support::{alloc::Global, item_set::ItemSet};
    use core::cell::Cell;

    thread_local! {
        /// When set, `PanickingKey::cmp` panics on invocation. Scoped by
        /// individual tests.
        static PANIC_TRIGGER: Cell<bool> = const { Cell::new(false) };

        /// When set, `LyingKey::cmp` returns this ordering rather than
        /// comparing honestly. Scoped by individual tests.
        static LIE_ORD: Cell<Option<Ordering>> = const { Cell::new(None) };
    }

    /// A key type whose `Ord` impl can be made to panic on demand.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct PanickingKey(u32);

    impl PartialOrd for PanickingKey {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for PanickingKey {
        fn cmp(&self, other: &Self) -> Ordering {
            if PANIC_TRIGGER.with(|c| c.get()) {
                panic!("simulated Ord panic");
            }
            self.0.cmp(&other.0)
        }
    }

    /// A key type whose `Ord` impl can be told to return a fixed ordering on
    /// every call, to simulate adversarial user comparators.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct LyingKey(u32);

    impl PartialOrd for LyingKey {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for LyingKey {
        fn cmp(&self, other: &Self) -> Ordering {
            LIE_ORD.with(Cell::get).unwrap_or_else(|| self.0.cmp(&other.0))
        }
    }

    /// `remap_indexes` must not invoke the user-supplied `Ord` impl. We arm
    /// `PANIC_TRIGGER` for the duration of the call and verify the rebuild
    /// succeeds — any stray user-Ord invocation would panic the test.
    #[test]
    fn remap_indexes_does_not_call_user_ord() {
        // Setup uses the user `Ord`, so the trigger is off.
        let mut set: ItemSet<PanickingKey, Global> = ItemSet::new();
        let mut table = MapBTreeTable::new();
        for i in 0..5u32 {
            let grow_handle = set.assert_can_grow();
            let key = PanickingKey(i * 10);
            let prepared =
                table.prepare_insert(grow_handle.next_index(), &key, |ix| {
                    grow_handle[ix].clone()
                });
            grow_handle.insert(key);
            prepared.insert();
        }

        // Build an IndexRemap with holes. This yields holes = [1, 3].
        for ix in [1u32, 3] {
            let ix = ItemIndex::new(ix);
            table.remove_exact(ix);
            set.remove(ix);
        }
        let remap = set.compact();
        set.shrink_capacity_to_fit();
        assert!(!remap.is_identity(), "remap should carry two holes");
        assert_eq!(table.len(), 3);
        assert_eq!(
            table
                .items
                .iter()
                .map(|i| i.as_u32())
                .collect::<alloc::vec::Vec<_>>(),
            [0u32, 2, 4],
        );

        // Arm the trigger: any call into `PanickingKey::cmp` during the
        // rebuild below will panic this test.
        PANIC_TRIGGER.with(|c| c.set(true));
        MapBTreeTable::remap_indexes([&mut table], &remap);
        PANIC_TRIGGER.with(|c| c.set(false));

        // Remap 0 -> 0, 2 -> 1, 4 -> 2, and key order is preserved, so the
        // final contents must be [0, 1, 2].
        assert_eq!(
            table
                .items
                .iter()
                .map(|i| i.as_u32())
                .collect::<alloc::vec::Vec<_>>(),
            [0u32, 1, 2],
        );
    }

    /// If `remap_indexes` encounters an index that compaction vacated, it must
    /// panic before rewriting anything.
    #[test]
    fn remap_indexes_panics_before_rewriting_on_vacated_index() {
        let mut set: ItemSet<u32, Global> = ItemSet::new();
        let mut table = MapBTreeTable::new();
        let lookup = |ix: ItemIndex| -> u32 { ix.as_u32() };
        for i in 0..5u32 {
            let grow_handle = set.assert_can_grow();
            let prepared =
                table.prepare_insert(grow_handle.next_index(), &i, lookup);
            grow_handle.insert(i);
            prepared.insert();
        }
        table.remove_exact(ItemIndex::new(1));
        table.remove_exact(ItemIndex::new(3));

        // 0 -> 0, 2 -> 1, and 4 is (wrongly) marked vacated.
        let remap = IndexRemap::Permuted(alloc::vec![
            ItemIndex::new(0),
            ItemIndex::SENTINEL,
            ItemIndex::new(1),
            ItemIndex::SENTINEL,
            ItemIndex::SENTINEL,
        ]);

        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                MapBTreeTable::remap_indexes([&mut table], &remap)
            }));
        assert!(result.is_err(), "remap of a vacated index should panic");

        assert_eq!(
            table
                .items
                .iter()
                .map(|i| i.as_u32())
                .collect::<alloc::vec::Vec<_>>(),
            [0u32, 2, 4],
            "tree must be unchanged after the panic",
        );
    }

    /// Under a pathological user comparator that returns `Equal` for distinct
    /// keys, `prepare_insert` at a fresh index must not declare a spurious
    /// `Occupied` match.
    ///
    /// * Without the index tiebreaker in `cmp_with_index`, `BTree::entry`
    ///   would land on the first stored index it visited and `prepare_insert`
    ///   would panic with "internal map already contains index".
    /// * With the tiebreaker, every comparison effectively becomes
    ///   `stored.cmp(&fresh_index)`, which is always non-equal for a fresh
    ///   index, so the descent reaches Vacant and the insert proceeds.
    ///
    /// This is a unit test rather than an integration test in pathological.rs
    /// because the path is somewhat hard to reach via the public API.
    /// `insert_unique` runs `find_index` first, which would return
    /// `Err(DuplicateItem)` before `prepare_insert` is ever called. We could in
    /// principle set things up to start lying after `find_index` but before
    /// `prepare_insert` (or extend our PBTs to generate random sequences of
    /// lying implementations), but this is more convenient.
    #[test]
    fn prepare_insert_under_lying_equal_does_not_spuriously_panic() {
        let mut set: ItemSet<LyingKey, Global> = ItemSet::new();
        let mut table = MapBTreeTable::new();
        let lookup = |ix: ItemIndex| -> LyingKey { LyingKey(ix.as_u32() * 10) };

        // Populate four entries under honest ordering. Four is enough that
        // the B-tree's root holds more than one element, so the descent below
        // actually invokes the comparator.
        for i in 0..4u32 {
            let grow_handle = set.assert_can_grow();
            let key = LyingKey(i * 10);
            let prepared =
                table.prepare_insert(grow_handle.next_index(), &key, lookup);
            grow_handle.insert(key);
            prepared.insert();
        }
        assert_eq!(table.len(), 4);

        // Arm the lie and prepare an insert at a fresh index. Under the
        // un-tiebroken comparator this panics inside `prepare_insert`.
        LIE_ORD.with(|c| c.set(Some(Ordering::Equal)));
        let grow_handle = set.assert_can_grow();
        let fresh_key = LyingKey(999);
        let prepared =
            table.prepare_insert(grow_handle.next_index(), &fresh_key, lookup);
        LIE_ORD.with(|c| c.set(None));

        grow_handle.insert(fresh_key);
        prepared.insert();
        assert_eq!(table.len(), 5);
    }
}
