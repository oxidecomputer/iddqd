use super::{IdOrdItem, RefMut, tables::IdOrdMapTables};
use crate::support::{
    ItemIndex,
    alloc::Global,
    btree_table,
    item_set::{ConsumingItemSet, ItemSet, ItemSlotsPtr},
};
use core::iter::FusedIterator;

/// An iterator over the elements of an [`IdOrdMap`] by shared reference.
///
/// Created by [`IdOrdMap::iter`], and ordered by keys.
///
/// [`IdOrdMap`]: crate::IdOrdMap
/// [`IdOrdMap::iter`]: crate::IdOrdMap::iter
#[derive(Debug)]
pub struct Iter<'a, T: IdOrdItem> {
    items: &'a ItemSet<T, Global>,
    iter: btree_table::Iter<'a>,
}

impl<'a, T: IdOrdItem> Iter<'a, T> {
    pub(super) fn new(
        items: &'a ItemSet<T, Global>,
        tables: &'a IdOrdMapTables,
    ) -> Self {
        Self { items, iter: tables.key_to_item.iter() }
    }
}

// This isn't derived because that would require `T: Clone`.
impl<T: IdOrdItem> Clone for Iter<'_, T> {
    #[inline]
    fn clone(&self) -> Self {
        Self { items: self.items, iter: self.iter.clone() }
    }
}

impl<'a, T: IdOrdItem> Iterator for Iter<'a, T> {
    type Item = &'a T;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let index = self.iter.next()?;
        Some(&self.items[index])
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<T: IdOrdItem> ExactSizeIterator for Iter<'_, T> {
    #[inline]
    fn len(&self) -> usize {
        self.iter.len()
    }
}

// iddqd_btree::Iter is a FusedIterator, so Iter is as well.
impl<T: IdOrdItem> FusedIterator for Iter<'_, T> {}

/// An iterator over the elements of a [`IdOrdMap`] by mutable reference.
///
/// This iterator returns [`RefMut`] instances.
///
/// Created by [`IdOrdMap::iter_mut`], and ordered by keys.
///
/// [`IdOrdMap`]: crate::IdOrdMap
/// [`IdOrdMap::iter_mut`]: crate::IdOrdMap::iter_mut
#[derive(Debug)]
pub struct IterMut<'a, T: IdOrdItem> {
    items: ItemSlotsPtr<'a, T>,
    tables: &'a IdOrdMapTables,
    iter: btree_table::Iter<'a>,
}

impl<'a, T: IdOrdItem> IterMut<'a, T> {
    pub(super) fn new(
        items: &'a mut ItemSet<T, Global>,
        tables: &'a IdOrdMapTables,
    ) -> Self {
        Self {
            items: ItemSlotsPtr::new(items.slots_mut()),
            tables,
            iter: tables.key_to_item.iter(),
        }
    }
}

impl<'a, T: IdOrdItem> Iterator for IterMut<'a, T> {
    type Item = RefMut<'a, T>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let index = self.iter.next()?;

        // SAFETY: `ref_mut_at` requires that we pass each `index` at most once
        // for the lifetime of `self.items`. We do, because:
        //
        // * `self.iter` visits each entry of the B-tree once, and
        // * no two entries hold the same index (the no-duplicate invariant in
        //   the `btree_table` module docs).
        //
        // The user's `Ord` is not called at any point, since iteration is
        // structural.
        Some(unsafe { ref_mut_at(&mut self.items, self.tables, index) })
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<'a, T: IdOrdItem> ExactSizeIterator for IterMut<'a, T> {
    #[inline]
    fn len(&self) -> usize {
        self.iter.len()
    }
}

impl<'a, T: IdOrdItem> FusedIterator for IterMut<'a, T> {}

/// An iterator over a sub-range of items in an [`IdOrdMap`].
///
/// This `struct` is created by the [`range`] and [`range_by`] methods on
/// [`IdOrdMap`]. See their documentation for more.
///
/// [`range`]: crate::IdOrdMap::range
/// [`range_by`]: crate::IdOrdMap::range_by
/// [`IdOrdMap`]: crate::IdOrdMap
#[derive(Debug)]
pub struct Range<'a, T: IdOrdItem> {
    items: &'a ItemSet<T, Global>,
    iter: btree_table::Range<'a>,
}

impl<'a, T: IdOrdItem> Range<'a, T> {
    pub(super) fn new(
        items: &'a ItemSet<T, Global>,
        iter: btree_table::Range<'a>,
    ) -> Self {
        Self { items, iter }
    }
}

// This isn't derived because that would require `T: Clone`.
impl<T: IdOrdItem> Clone for Range<'_, T> {
    #[inline]
    fn clone(&self) -> Self {
        Self { items: self.items, iter: self.iter.clone() }
    }
}

impl<'a, T: IdOrdItem> Iterator for Range<'a, T> {
    type Item = &'a T;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let index = self.iter.next()?;
        Some(&self.items[index])
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<T: IdOrdItem> DoubleEndedIterator for Range<'_, T> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let index = self.iter.next_back()?;
        Some(&self.items[index])
    }
}

// `iddqd_btree::Range` is a `FusedIterator`, so `Range` is as well.
impl<T: IdOrdItem> FusedIterator for Range<'_, T> {}

/// A mutable iterator over a sub-range of items in an [`IdOrdMap`].
///
/// This iterator returns [`RefMut`] instances.
///
/// This `struct` is created by the [`range_mut`] and [`range_by_mut`] methods
/// on [`IdOrdMap`]. See their documentation for more.
///
/// [`IdOrdMap`]: crate::IdOrdMap
/// [`range_mut`]: crate::IdOrdMap::range_mut
/// [`range_by_mut`]: crate::IdOrdMap::range_by_mut
#[derive(Debug)]
pub struct RangeMut<'a, T: IdOrdItem> {
    items: ItemSlotsPtr<'a, T>,
    tables: &'a IdOrdMapTables,
    iter: btree_table::Range<'a>,
}

impl<'a, T: IdOrdItem> RangeMut<'a, T> {
    // Taking an already-built `btree_table::Range`, rather than the bounds,
    // means `BTree::range` (and every call to the user's `Ord` or the
    // `range_by_mut` closure) is over before `items` is borrowed mutably and
    // before any `RefMut` exists.
    pub(super) fn new(
        items: &'a mut ItemSet<T, Global>,
        tables: &'a IdOrdMapTables,
        iter: btree_table::Range<'a>,
    ) -> Self {
        Self { items: ItemSlotsPtr::new(items.slots_mut()), tables, iter }
    }
}

impl<'a, T: IdOrdItem> Iterator for RangeMut<'a, T> {
    type Item = RefMut<'a, T>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let index = self.iter.next()?;

        // SAFETY: `ref_mut_at` requires that we pass each `index` at most once
        // for the lifetime of `self.items`. We do, because:
        //
        // * `self.iter` returns each entry of the B-tree at most once, from
        //   either end. (`BTree::range` documents this, whatever its
        //   comparator returns.)
        // * no two entries hold the same index (the no-duplicate invariant in
        //   the `btree_table` module docs).
        //
        // The user's `Ord` or comparator closure is not called at any point,
        // since iteration is structural.
        Some(unsafe { ref_mut_at(&mut self.items, self.tables, index) })
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<'a, T: IdOrdItem> DoubleEndedIterator for RangeMut<'a, T> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let index = self.iter.next_back()?;

        // SAFETY: See the safety comment on `next`.
        Some(unsafe { ref_mut_at(&mut self.items, self.tables, index) })
    }
}

// `iddqd_btree::Range` is a `FusedIterator`, so `RangeMut` is as well.
impl<'a, T: IdOrdItem> FusedIterator for RangeMut<'a, T> {}

/// Returns a `RefMut` to the item at `index`.
///
/// This calls the user's `key()` and `Hash` on the returned item, to record
/// its key's hash. Nothing else refers to that item yet.
///
/// # Panics
///
/// Panics, like [`ItemSlotsPtr::get_mut`], if `index` is out of bounds or its
/// slot is vacant.
///
/// # Safety
///
/// Across the lifetime `'a` of the `ItemSlotsPtr<'a, T>` that `items` points
/// to, the caller must pass each `index` at most once. That's what keeps the
/// returned `RefMut`s from aliasing each other.
#[inline]
unsafe fn ref_mut_at<'a, T: IdOrdItem>(
    items: &mut ItemSlotsPtr<'a, T>,
    tables: &'a IdOrdMapTables,
    index: ItemIndex,
) -> RefMut<'a, T> {
    // SAFETY: The caller is required to pass in each index at most once for the
    // lifetime of `items`. This is exactly what `get_mut` requires.
    let item: &'a mut T = unsafe { items.get_mut(index) };
    let hash = tables.make_hash(item);
    RefMut::new(hash, item)
}

/// An iterator over the elements of a [`IdOrdMap`] by ownership.
///
/// Created by [`IdOrdMap::into_iter`], and ordered by keys.
///
/// [`IdOrdMap`]: crate::IdOrdMap
/// [`IdOrdMap::into_iter`]: crate::IdOrdMap::into_iter
#[derive(Debug)]
pub struct IntoIter<T: IdOrdItem> {
    items: ConsumingItemSet<T, Global>,
    iter: btree_table::IntoIter,
}

impl<T: IdOrdItem> IntoIter<T> {
    pub(super) fn new(
        items: ItemSet<T, Global>,
        tables: IdOrdMapTables,
    ) -> Self {
        Self {
            items: items.into_consuming(),
            iter: tables.key_to_item.into_iter(),
        }
    }
}

impl<T: IdOrdItem> Iterator for IntoIter<T> {
    type Item = T;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let index = self.iter.next()?;
        // We own `self.items` and the B-tree's indexes are never revisited, so
        // we can take directly from the consuming view.
        let next = self
            .items
            .take(index)
            .unwrap_or_else(|| panic!("index {index} not found in items"));
        Some(next)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<T: IdOrdItem> ExactSizeIterator for IntoIter<T> {
    #[inline]
    fn len(&self) -> usize {
        self.iter.len()
    }
}

// iddqd_btree::IntoIter is a FusedIterator, so IntoIter is as well.
impl<T: IdOrdItem> FusedIterator for IntoIter<T> {}
