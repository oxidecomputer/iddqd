use super::{IdOrdItem, RefMut, tables::IdOrdMapTables};
use crate::support::{
    ItemIndex,
    alloc::Global,
    btree_table,
    item_set::{ConsumingItemSet, ItemSet, ItemSlotsPtr},
};
use core::{fmt, iter::FusedIterator};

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
/// [`IdOrdMap`], and is returned by the [`ChunkBy`] and [`ChunkByKey`]
/// iterators. See their documentation for more.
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
        let &index = self.iter.next()?;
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
        let &index = self.iter.next_back()?;
        Some(&self.items[index])
    }
}

// `iddqd_btree::Range` is a `FusedIterator`, so `Range` is as well.
impl<T: IdOrdItem> FusedIterator for Range<'_, T> {}

/// An iterator over runs of consecutive items in an [`IdOrdMap`].
///
/// This iterator returns each run as a [`Range`].
///
/// This `struct` is created by the [`chunk_by`] method on [`IdOrdMap`]. For
/// more details, see its documentation.
///
/// [`IdOrdMap`]: crate::IdOrdMap
/// [`chunk_by`]: crate::IdOrdMap::chunk_by
pub struct ChunkBy<'a, T: IdOrdItem, F> {
    remaining: RemainingItems<'a, T>,
    pred: F,
}

impl<'a, T: IdOrdItem, F> ChunkBy<'a, T, F> {
    pub(super) fn new(
        items: &'a ItemSet<T, Global>,
        iter: btree_table::Range<'a>,
        pred: F,
    ) -> Self {
        Self { remaining: RemainingItems::new(items, iter), pred }
    }
}

// This isn't derived because that would require `T: Clone`.
impl<T: IdOrdItem, F: Clone> Clone for ChunkBy<'_, T, F> {
    fn clone(&self) -> Self {
        Self { remaining: self.remaining.clone(), pred: self.pred.clone() }
    }
}

impl<T: IdOrdItem + fmt::Debug, F> fmt::Debug for ChunkBy<'_, T, F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChunkBy")
            .field("remaining", &self.remaining.items)
            .finish_non_exhaustive()
    }
}

impl<'a, T: IdOrdItem, F> Iterator for ChunkBy<'a, T, F>
where
    F: FnMut(&T, &T) -> bool,
{
    type Item = Range<'a, T>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut prev = None;
        self.remaining.split_off_front_while(|item| {
            let in_chunk = match prev {
                Some(prev) => (self.pred)(prev, item),
                None => true,
            };
            prev = Some(item);
            in_chunk
        })
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.remaining.size_hint()
    }

    #[inline]
    fn last(mut self) -> Option<Self::Item> {
        self.next_back()
    }
}

impl<T: IdOrdItem, F> DoubleEndedIterator for ChunkBy<'_, T, F>
where
    F: FnMut(&T, &T) -> bool,
{
    fn next_back(&mut self) -> Option<Self::Item> {
        let mut following = None;
        self.remaining.split_off_back_while(|item| {
            let in_chunk = match following {
                Some(following) => (self.pred)(item, following),
                None => true,
            };
            following = Some(item);
            in_chunk
        })
    }
}

// Once there are no items left, `next` keeps returning `None`.
impl<T: IdOrdItem, F> FusedIterator for ChunkBy<'_, T, F> where
    F: FnMut(&T, &T) -> bool
{
}

/// An iterator over runs of consecutive items in an [`IdOrdMap`], along with
/// the key that each run shares.
///
/// This iterator returns each run as a `(K, Range)` pair.
///
/// This `struct` is created by the [`chunk_by_key`] method on [`IdOrdMap`]. For
/// more details, see its documentation.
///
/// [`IdOrdMap`]: crate::IdOrdMap
/// [`chunk_by_key`]: crate::IdOrdMap::chunk_by_key
pub struct ChunkByKey<'a, T: IdOrdItem, F> {
    remaining: RemainingItems<'a, T>,
    chunk_key: F,
}

impl<'a, T: IdOrdItem, F> ChunkByKey<'a, T, F> {
    pub(super) fn new(
        items: &'a ItemSet<T, Global>,
        iter: btree_table::Range<'a>,
        chunk_key: F,
    ) -> Self {
        Self { remaining: RemainingItems::new(items, iter), chunk_key }
    }
}

// This isn't derived because that would require `T: Clone`.
impl<T: IdOrdItem, F: Clone> Clone for ChunkByKey<'_, T, F> {
    fn clone(&self) -> Self {
        Self {
            remaining: self.remaining.clone(),
            chunk_key: self.chunk_key.clone(),
        }
    }
}

impl<T: IdOrdItem + fmt::Debug, F> fmt::Debug for ChunkByKey<'_, T, F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChunkByKey")
            .field("remaining", &self.remaining.items)
            .finish_non_exhaustive()
    }
}

impl<'a, T: IdOrdItem, K, F> Iterator for ChunkByKey<'a, T, F>
where
    K: PartialEq,
    F: FnMut(&'a T) -> K,
{
    type Item = (K, Range<'a, T>);

    fn next(&mut self) -> Option<Self::Item> {
        let mut key = None;
        let chunk = self.remaining.split_off_front_while(|item| {
            let item_key = (self.chunk_key)(item);
            match &key {
                Some(key) => *key == item_key,
                None => {
                    key = Some(item_key);
                    true
                }
            }
        })?;
        Some((key.expect("a chunk has at least one item"), chunk))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.remaining.size_hint()
    }

    #[inline]
    fn last(mut self) -> Option<Self::Item> {
        self.next_back()
    }
}

impl<'a, T: IdOrdItem, K, F> DoubleEndedIterator for ChunkByKey<'a, T, F>
where
    K: PartialEq,
    F: FnMut(&'a T) -> K,
{
    fn next_back(&mut self) -> Option<Self::Item> {
        let mut key = None;
        let chunk = self.remaining.split_off_back_while(|item| {
            let item_key = (self.chunk_key)(item);
            match &key {
                Some(key) => *key == item_key,
                None => {
                    key = Some(item_key);
                    true
                }
            }
        })?;
        Some((key.expect("a chunk has at least one item"), chunk))
    }
}

// Once there are no items left, `next` keeps returning `None`.
impl<'a, T: IdOrdItem, K, F> FusedIterator for ChunkByKey<'a, T, F>
where
    K: PartialEq,
    F: FnMut(&'a T) -> K,
{
}

/// The items that haven't been returned as part of a chunk yet.
struct RemainingItems<'a, T: IdOrdItem> {
    items: Range<'a, T>,
    // `Range` doesn't track its length so we track it here.
    len: usize,
}

impl<'a, T: IdOrdItem> RemainingItems<'a, T> {
    fn new(
        items: &'a ItemSet<T, Global>,
        iter: btree_table::Range<'a>,
    ) -> Self {
        Self { items: Range::new(items, iter), len: items.len() }
    }

    /// Removes a chunk from the front, or returns `None` if there are no items
    /// left.
    ///
    /// `in_chunk` must return true for the first item it's called with, since a
    /// chunk is never empty.
    fn split_off_front_while<F>(
        &mut self,
        mut in_chunk: F,
    ) -> Option<Range<'a, T>>
    where
        F: FnMut(&'a T) -> bool,
    {
        if self.len == 0 {
            return None;
        }

        let items = self.items.items;
        let mut chunk_len = 0;
        let iter = self.items.iter.split_off_front_while(|&index| {
            let in_chunk = in_chunk(&items[index]);
            chunk_len += usize::from(in_chunk);
            in_chunk
        });
        debug_assert!(chunk_len > 0, "a chunk has at least one item");
        self.len -= chunk_len;
        Some(Range::new(items, iter))
    }

    /// Like [`Self::split_off_front_while`], but removes a chunk from the back.
    fn split_off_back_while<F>(
        &mut self,
        mut in_chunk: F,
    ) -> Option<Range<'a, T>>
    where
        F: FnMut(&'a T) -> bool,
    {
        if self.len == 0 {
            return None;
        }

        let items = self.items.items;
        let mut chunk_len = 0;
        let iter = self.items.iter.split_off_back_while(|&index| {
            let in_chunk = in_chunk(&items[index]);
            chunk_len += usize::from(in_chunk);
            in_chunk
        });
        debug_assert!(chunk_len > 0, "a chunk has at least one item");
        self.len -= chunk_len;
        Some(Range::new(items, iter))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        // Here:
        //
        // Minimum: If there are any items left, they could all be in one chunk.
        //
        // Maximum: Each chunk has at least one item.
        (self.len.min(1), Some(self.len))
    }
}

// This isn't derived because that would require `T: Clone`.
impl<T: IdOrdItem> Clone for RemainingItems<'_, T> {
    fn clone(&self) -> Self {
        Self { items: self.items.clone(), len: self.len }
    }
}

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
        let &index = self.iter.next()?;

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
        let &index = self.iter.next_back()?;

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
