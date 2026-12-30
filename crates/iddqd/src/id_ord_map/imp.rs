use super::{
    ChunkBy, ChunkByKey, CmpKey, Entry, IdOrdItem, IntoIter, Iter, IterMut,
    OccupiedEntry, Range, RangeMut, RefMut, VacantEntry,
    tables::IdOrdMapTables,
};
use crate::{
    IntoKeyBounds,
    errors::DuplicateItem,
    internal::{ValidateChaos, ValidateCompact, ValidationError},
    support::{
        ItemIndex,
        alloc::{Global, global_alloc},
        btree_table::MapBTreeTable,
        item_set::ItemSet,
    },
};
use core::{cmp::Ordering, fmt, ops::RangeBounds};
use equivalent::{Comparable, Equivalent};

/// An ordered map where the keys are part of the values, based on a B-Tree.
///
/// The storage mechanism is a list of items with an embedded free chain, with
/// indexes to occupied slots stored in a B-Tree map.
///
/// # Examples
///
/// ```
/// # #[cfg(feature = "default-hasher")] {
/// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
///
/// // Define a struct with a key.
/// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
/// struct MyItem {
///     id: String,
///     value: u32,
/// }
///
/// // Implement IdOrdItem for the struct.
/// impl IdOrdItem for MyItem {
///     // Keys can borrow from the item.
///     type Key<'a> = &'a str;
///
///     fn key(&self) -> Self::Key<'_> {
///         &self.id
///     }
///
///     id_upcast!();
/// }
///
/// // Create an IdOrdMap and insert items.
/// let mut map = IdOrdMap::new();
/// map.insert_unique(MyItem { id: "foo".to_string(), value: 42 }).unwrap();
/// map.insert_unique(MyItem { id: "bar".to_string(), value: 20 }).unwrap();
///
/// // Look up items by their keys.
/// assert_eq!(map.get("foo").unwrap().value, 42);
/// assert_eq!(map.get("bar").unwrap().value, 20);
/// assert!(map.get("baz").is_none());
/// # }
/// ```
#[derive(Clone)]
pub struct IdOrdMap<T> {
    // We don't expose an allocator type parameter because iddqd-btree's `BTree`
    // (currently) only supports the global allocator. (We will fix this once we
    // bump the MSRV to Rust 1.100 and include support for custom allocators.)
    pub(super) items: ItemSet<T, Global>,
    // Invariant: the values (ItemIndex) in these tables are valid indexes into
    // `items`, and are a 1:1 mapping.
    pub(super) tables: IdOrdMapTables,
}

impl<T: IdOrdItem> Default for IdOrdMap<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: IdOrdItem> IdOrdMap<T> {
    /// Creates a new, empty `IdOrdMap`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let map: IdOrdMap<Item> = IdOrdMap::new();
    /// assert!(map.is_empty());
    /// assert_eq!(map.len(), 0);
    /// ```
    #[inline]
    pub const fn new() -> Self {
        Self { items: ItemSet::new(), tables: IdOrdMapTables::new() }
    }

    /// Creates a new `IdOrdMap` with the given capacity.
    ///
    /// The capacity will be used to initialize the underlying item set.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let map: IdOrdMap<Item> = IdOrdMap::with_capacity(10);
    /// assert!(map.capacity() >= 10);
    /// assert!(map.is_empty());
    /// ```
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            items: ItemSet::with_capacity_in(capacity, global_alloc()),
            tables: IdOrdMapTables::new(),
        }
    }

    /// Returns the currently allocated capacity of the map.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let map: IdOrdMap<Item> = IdOrdMap::with_capacity(10);
    /// assert!(map.capacity() >= 10);
    /// ```
    pub fn capacity(&self) -> usize {
        // There's no self.tables.capacity.
        self.items.capacity()
    }

    /// Constructs a new `IdOrdMap` from an iterator of values, rejecting
    /// duplicates.
    ///
    /// To overwrite duplicates instead, use [`IdOrdMap::from_iter`].
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let items = vec![
    ///     Item { id: "foo".to_string(), value: 42 },
    ///     Item { id: "bar".to_string(), value: 99 },
    /// ];
    ///
    /// // Successful creation with unique keys
    /// let map = IdOrdMap::from_iter_unique(items).unwrap();
    /// assert_eq!(map.len(), 2);
    /// assert_eq!(map.get("foo").unwrap().value, 42);
    ///
    /// // Error with duplicate keys
    /// let duplicate_items = vec![
    ///     Item { id: "foo".to_string(), value: 42 },
    ///     Item { id: "foo".to_string(), value: 99 },
    /// ];
    /// assert!(IdOrdMap::from_iter_unique(duplicate_items).is_err());
    /// ```
    pub fn from_iter_unique<I: IntoIterator<Item = T>>(
        iter: I,
    ) -> Result<Self, DuplicateItem<T>> {
        let iter = iter.into_iter();
        let mut map = IdOrdMap::with_capacity(iter.size_hint().0);
        for value in iter {
            // It would be nice to use insert_unique here, but that would return
            // a `DuplicateItem<T, &T>`, which can only be converted into an
            // owned value if T: Clone. Looking up the index and removing the
            // duplicate by index means we can return a `DuplicateItem<T>`
            // without requiring T to be Clone. (We don't go through the Entry
            // API, because `entry` hashes the key for its vacant case, which
            // would call the user's `Hash` for no reason.)
            match map.find_index_by_key(value.key()) {
                Some(index) => {
                    let duplicate = map
                        .remove_by_index(index)
                        .expect("index is known to be valid");
                    return Err(DuplicateItem::__internal_new(
                        value,
                        vec![duplicate],
                    ));
                }
                None => {
                    map.insert_known_unique_impl(value);
                }
            }
        }

        Ok(map)
    }

    /// Returns true if the map is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// assert!(map.is_empty());
    ///
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    /// assert!(!map.is_empty());
    /// ```
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns the number of items in the map.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// assert_eq!(map.len(), 0);
    ///
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bar".to_string(), value: 99 }).unwrap();
    /// assert_eq!(map.len(), 2);
    /// ```
    #[inline]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Clears the map, removing all items.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bar".to_string(), value: 99 }).unwrap();
    /// assert_eq!(map.len(), 2);
    ///
    /// map.clear();
    /// assert!(map.is_empty());
    /// assert_eq!(map.len(), 0);
    /// ```
    pub fn clear(&mut self) {
        // Clear the internal index before dropping items. This way, if a user
        // `Drop` panics during `self.items.clear()`, `key_to_item` cannot retain
        // indexes pointing to removed item slots.
        self.tables.key_to_item.clear();
        self.items.clear();
    }

    /// Reserves capacity for at least `additional` more elements to be inserted
    /// in the `IdOrdMap`. The collection may reserve more space to
    /// speculatively avoid frequent reallocations. After calling `reserve`,
    /// capacity will be greater than or equal to `self.len() + additional`.
    /// Does nothing if capacity is already sufficient.
    ///
    /// Note: This only reserves capacity in the item storage. The internal
    /// `BTreeMap` used for key-to-item mapping does not support capacity
    /// reservation.
    ///
    /// # Panics
    ///
    /// Panics if the new capacity overflows [`isize::MAX`] bytes, and
    /// [`abort`]s the program in case of an allocation error.
    ///
    /// [`isize::MAX`]: https://doc.rust-lang.org/std/primitive.isize.html
    /// [`abort`]: https://doc.rust-lang.org/alloc/alloc/fn.handle_alloc_error.html
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///     id_upcast!();
    /// }
    ///
    /// let mut map: IdOrdMap<Item> = IdOrdMap::new();
    /// map.reserve(100);
    /// assert!(map.capacity() >= 100);
    /// ```
    pub fn reserve(&mut self, additional: usize) {
        self.items.reserve(additional);
    }

    /// Tries to reserve capacity for at least `additional` more elements to be
    /// inserted in the `IdOrdMap`. The collection may reserve more space to
    /// speculatively avoid frequent reallocations. After calling `try_reserve`,
    /// capacity will be greater than or equal to `self.len() + additional` if
    /// it returns `Ok(())`. Does nothing if capacity is already sufficient.
    ///
    /// Note: This only reserves capacity in the item storage. The internal
    /// `BTreeMap` used for key-to-item mapping does not support capacity
    /// reservation, so later insertions may still allocate B-tree nodes.
    ///
    /// # Errors
    ///
    /// If the capacity overflows, or the allocator reports a failure, then an
    /// error is returned.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///     id_upcast!();
    /// }
    ///
    /// let mut map: IdOrdMap<Item> = IdOrdMap::new();
    /// map.try_reserve(100).expect("allocation should succeed");
    /// assert!(map.capacity() >= 100);
    /// ```
    pub fn try_reserve(
        &mut self,
        additional: usize,
    ) -> Result<(), crate::errors::TryReserveError> {
        self.items.try_reserve(additional)
    }

    /// Shrinks the capacity of the map as much as possible. It will drop
    /// down as much as possible while maintaining the internal rules
    /// and possibly leaving some space in accordance with the resize policy.
    ///
    /// Note: This only shrinks the item storage capacity. The internal
    /// `BTreeMap` used for key-to-item mapping does not support capacity
    /// control.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///     id_upcast!();
    /// }
    ///
    /// let mut map: IdOrdMap<Item> = IdOrdMap::with_capacity(100);
    /// map.insert_unique(Item { id: "foo".to_string(), value: 1 }).unwrap();
    /// map.insert_unique(Item { id: "bar".to_string(), value: 2 }).unwrap();
    /// assert!(map.capacity() >= 100);
    /// map.shrink_to_fit();
    /// assert!(map.capacity() >= 2);
    /// ```
    pub fn shrink_to_fit(&mut self) {
        // Sequence this carefully.
        //
        // * First, compact the item set. This does not allocate through A
        //   (it allocates a small remap buffer through the global allocator),
        //   and returns a remapper.
        // * Then, remap the table using the remapper.
        // * Finally, shrink the capacity of the items. (BTreeMap has no
        //   capacity to shrink.)
        //
        // An allocator panic during the capacity shrink leaves the table
        // and items already in sync, because remap has already been
        // committed.
        let remap = self.items.compact();
        if !remap.is_identity() {
            MapBTreeTable::remap_indexes(
                [&mut self.tables.key_to_item],
                &remap,
            );
        }
        self.items.shrink_capacity_to_fit();
    }

    /// Shrinks the capacity of the map with a lower limit. It will drop
    /// down no lower than the supplied limit while maintaining the internal
    /// rules and possibly leaving some space in accordance with the resize
    /// policy.
    ///
    /// If the current capacity is less than the lower limit, this is a no-op.
    ///
    /// Note: This only shrinks the item storage capacity. The internal
    /// `BTreeMap` used for key-to-item mapping does not support capacity
    /// control.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///     id_upcast!();
    /// }
    ///
    /// let mut map: IdOrdMap<Item> = IdOrdMap::with_capacity(100);
    /// map.insert_unique(Item { id: "foo".to_string(), value: 1 }).unwrap();
    /// map.insert_unique(Item { id: "bar".to_string(), value: 2 }).unwrap();
    /// assert!(map.capacity() >= 100);
    /// map.shrink_to(10);
    /// assert!(map.capacity() >= 10);
    /// map.shrink_to(0);
    /// assert!(map.capacity() >= 2);
    /// ```
    pub fn shrink_to(&mut self, min_capacity: usize) {
        // See `shrink_to_fit` for the rationale behind the sequence.
        let remap = self.items.compact();
        if !remap.is_identity() {
            MapBTreeTable::remap_indexes(
                [&mut self.tables.key_to_item],
                &remap,
            );
        }
        self.items.shrink_capacity_to(min_capacity);
    }

    /// Iterates over the items in the map.
    ///
    /// Similar to [`BTreeMap`], the iteration is ordered by [`T::Key`].
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "charlie".to_string(), value: 30 }).unwrap();
    /// map.insert_unique(Item { id: "alice".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bob".to_string(), value: 99 }).unwrap();
    ///
    /// // Iteration is ordered by key
    /// let mut iter = map.iter();
    /// let item = iter.next().unwrap();
    /// assert_eq!(item.id, "alice");
    /// let item = iter.next().unwrap();
    /// assert_eq!(item.id, "bob");
    /// let item = iter.next().unwrap();
    /// assert_eq!(item.id, "charlie");
    /// assert!(iter.next().is_none());
    /// ```
    ///
    /// [`BTreeMap`]: std::collections::BTreeMap
    /// [`T::Key`]: crate::IdOrdItem::Key
    #[inline]
    pub fn iter(&self) -> Iter<'_, T> {
        Iter::new(&self.items, &self.tables)
    }

    /// Iterates over the items in the map, allowing for mutation.
    ///
    /// Similar to [`BTreeMap`], the iteration is ordered by [`T::Key`].
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bar".to_string(), value: 99 }).unwrap();
    ///
    /// // Modify values through the mutable iterator
    /// for mut item in map.iter_mut() {
    ///     item.value *= 2;
    /// }
    ///
    /// assert_eq!(map.get("foo").unwrap().value, 84);
    /// assert_eq!(map.get("bar").unwrap().value, 198);
    /// ```
    ///
    /// [`BTreeMap`]: std::collections::BTreeMap
    /// [`T::Key`]: crate::IdOrdItem::Key
    #[inline]
    pub fn iter_mut(&mut self) -> IterMut<'_, T> {
        IterMut::new(&mut self.items, &self.tables)
    }

    /// Constructs a double-ended iterator over a sub-range of items in the map.
    /// The simplest way is to use the range syntax `min..max`, thus
    /// `range(min..max)` will yield items from min (inclusive) to max
    /// (exclusive). The range may also be entered as `(Bound<Q>, Bound<Q>)`, so
    /// for example `range((Excluded(4), Included(10)))` will yield a
    /// left-exclusive, right-inclusive range from 4 to 10.
    ///
    /// Similar to [`BTreeMap`], the iteration is ordered by [`T::Key`].
    ///
    /// Unlike [`BTreeMap::range`], this does not panic if range `start > end`,
    /// or if range `start == end` and both bounds are `Excluded`. The iterator
    /// is empty instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    /// use std::ops::Bound::Included;
    ///
    /// #[derive(Debug)]
    /// struct Item {
    ///     id: u32,
    ///     value: &'static str,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = u32;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: 3, value: "a" }).unwrap();
    /// map.insert_unique(Item { id: 5, value: "b" }).unwrap();
    /// map.insert_unique(Item { id: 8, value: "c" }).unwrap();
    /// for item in map.range((Included(4), Included(8))) {
    ///     println!("{}: {}", item.id, item.value);
    /// }
    /// assert_eq!(Some(5), map.range(4..).next().map(|item| item.id));
    /// ```
    ///
    /// [`BTreeMap`]: std::collections::BTreeMap
    /// [`BTreeMap::range`]: std::collections::BTreeMap::range
    /// [`T::Key`]: crate::IdOrdItem::Key
    pub fn range<'a, Q, R>(&'a self, range: R) -> Range<'a, T>
    where
        Q: ?Sized + Comparable<T::Key<'a>>,
        R: RangeBounds<Q>,
    {
        let iter = self.tables.key_to_item.range(
            range.start_bound(),
            range.end_bound(),
            |index| self.items[index].key(),
        );
        Range::new(&self.items, iter)
    }

    /// Constructs a mutable double-ended iterator over a sub-range of items in
    /// the map. The simplest way is to use the range syntax `min..max`, thus
    /// `range_mut(min..max)` will yield items from min (inclusive) to max
    /// (exclusive). The range may also be entered as `(Bound<T::Key>,
    /// Bound<T::Key>)`, so for example `range_mut((Excluded(4), Included(10)))`
    /// will yield a left-exclusive, right-inclusive range from 4 to 10.
    ///
    /// Similar to [`BTreeMap`], the iteration is ordered by [`T::Key`].
    ///
    /// Unlike [`range`](Self::range), the bounds are owned keys, as with
    /// [`get_mut`](Self::get_mut). See [_Mutable lookups take owned keys_] for
    /// why.
    ///
    /// Unlike [`BTreeMap::range_mut`], this does not panic if range
    /// `start > end`, or if range `start == end` and both bounds are
    /// `Excluded`. The iterator is empty instead.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug)]
    /// struct Account {
    ///     name: &'static str,
    ///     balance: i32,
    /// }
    ///
    /// impl IdOrdItem for Account {
    ///     type Key<'a> = &'static str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         self.name
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// for name in ["Alice", "Bob", "Carol", "Cheryl"] {
    ///     map.insert_unique(Account { name, balance: 0 }).unwrap();
    /// }
    /// for mut account in map.range_mut("B".."Cheryl") {
    ///     account.balance += 100;
    /// }
    /// for account in &map {
    ///     println!("{} => {}", account.name, account.balance);
    /// }
    /// ```
    ///
    /// [`BTreeMap`]: std::collections::BTreeMap
    /// [`BTreeMap::range_mut`]: std::collections::BTreeMap::range_mut
    /// [`T::Key`]: crate::IdOrdItem::Key
    /// [_Mutable lookups take owned keys_]:
    ///     crate#mutable-lookups-take-owned-keys
    pub fn range_mut<'k, R>(&mut self, range: R) -> RangeMut<'_, T>
    where
        T: 'k,
        R: IntoKeyBounds<T::Key<'k>>,
    {
        let (start, end) = range.into_key_bounds();
        // The shortened bounds borrow `self.items`, so this block ensures that
        // they're dropped before `RangeMut::new` borrows it mutably.
        let iter = {
            // The bounds are compared with item keys using the key type's `Ord`
            // impl. Shortening their lifetime with `upcast_key` stops that impl
            // from storing an item's key inside a bound and keeping it after
            // the lookup. See "Mutable lookups take owned keys" in the crate
            // docs.
            let start = start.map(T::upcast_key);
            let end = end.map(T::upcast_key);
            self.tables.key_to_item.range(
                start.as_ref(),
                end.as_ref(),
                |index| self.items[index].key(),
            )
        };
        RangeMut::new(&mut self.items, iter)
    }

    /// Constructs a double-ended iterator over a sub-range of items in the map,
    /// where the range is chosen by a comparator closure.
    ///
    /// The closure is called with an item's key, wrapped in a [`CmpKey`], and
    /// is expected to indicate the position of the key relative to the desired
    /// range. It returns:
    ///
    /// * `Less` for keys below the range.
    /// * `Equal` for keys in the range.
    /// * `Greater` for keys above the range.
    ///
    /// This is useful when a range is easier to describe with a test on the key
    /// than with a pair of bounds, and is especially valuable for iterating
    /// over prefixes of a compound key. For example, if the key is a `(rack,
    /// serial)` pair of strings, then `map.range_by(|key| key.0.cmp("r3"))`
    /// yields every item in rack `r3`.
    ///
    /// [`CmpKey`] dereferences to [`T::Key`], so the key's fields (e.g.,
    /// `key.0`) and methods (e.g., `key.cmp(..)`) are reachable through it.
    /// Comparison operators and `match` need explicit dereferencing with
    /// `*key`. See [`CmpKey`] for examples.
    ///
    /// Similar to [`range`](Self::range), the iteration is ordered by
    /// [`T::Key`].
    ///
    /// # Consistency with the key order
    ///
    /// The closure must be consistent with the order of [`T::Key`]. Going
    /// through the keys in order, it must return `Less` for zero or more keys,
    /// then `Equal` for zero or more keys, then `Greater` for the rest. If it
    /// doesn't, the items yielded are unspecified. This won't result in
    /// undefined behavior, and no item is yielded more than once.
    ///
    /// As noted above, for compound keys compared in lexicographic order, this
    /// requirement is satisfied by prefix queries.
    ///
    /// This is similar to the rule for a composite index in a database: with an
    /// index on `(rack, serial)`, one can select by `rack`, or by `rack` and a
    /// range of `serial`, but not by `serial` alone. For lexicographic keys, a
    /// closure that compares only `key.1` is not consistent with the key order.
    ///
    /// The closure is only called before `range_by` returns. The returned
    /// iterator doesn't call it.
    ///
    /// # Examples
    ///
    /// Select the items whose keys start with a prefix:
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug)]
    /// struct Sled {
    ///     rack: String,
    ///     serial: String,
    /// }
    ///
    /// impl IdOrdItem for Sled {
    ///     type Key<'a> = (&'a str, &'a str);
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         (&self.rack, &self.serial)
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// for (rack, serial) in
    ///     [("r2", "g"), ("r3", "a"), ("r3", "m"), ("r3", "z"), ("r4", "b")]
    /// {
    ///     let sled = Sled { rack: rack.to_owned(), serial: serial.to_owned() };
    ///     map.insert_unique(sled).unwrap();
    /// }
    ///
    /// // Field access works through `CmpKey`, so `key.0` is the rack.
    /// let rack_3: Vec<_> = map
    ///     .range_by(|key| key.0.cmp("r3"))
    ///     .map(|sled| sled.serial.as_str())
    ///     .collect();
    /// assert_eq!(rack_3, ["a", "m", "z"]);
    /// ```
    ///
    /// `range_by` is a versatile building block for many kinds of database-like
    /// queries. For more, see the [`compound-key-queries.rs`] example.
    ///
    /// [`compound-key-queries.rs`]: https://github.com/oxidecomputer/iddqd/blob/main/crates/iddqd/examples/compound-key-queries.rs
    /// [`T::Key`]: crate::IdOrdItem::Key
    pub fn range_by<'a, F>(&'a self, mut cmp: F) -> Range<'a, T>
    where
        F: FnMut(CmpKey<'a, T>) -> Ordering,
    {
        let iter = self
            .tables
            .key_to_item
            .range_by(|index| cmp(CmpKey::new(self.items[index].key())));
        Range::new(&self.items, iter)
    }

    /// Constructs a mutable double-ended iterator over a sub-range of items in
    /// the map, where the range is chosen by a comparator closure.
    ///
    /// This is the mutable version of [`range_by`](Self::range_by). The
    /// closure is called with an item's key, wrapped in a [`CmpKey`], and is
    /// expected to indicate the position of the key relative to the desired
    /// range. It returns:
    ///
    /// * `Less` for keys below the range.
    /// * `Equal` for keys in the range.
    /// * `Greater` for keys above the range.
    ///
    /// This is useful when a range is easier to describe with a test on the key
    /// than with a pair of bounds, and is especially valuable for iterating
    /// over prefixes of a compound key. For example, if the key is a `(rack,
    /// serial)` pair of strings, then
    /// `map.range_by_mut(|key| key.0.cmp("r3"))` yields every item in rack
    /// `r3`.
    ///
    /// [`CmpKey`] dereferences to [`T::Key`], so the key's fields (e.g.,
    /// `key.0`) and methods (e.g., `key.cmp(..)`) are reachable through it.
    /// Comparison operators and `match` need explicit dereferencing with
    /// `*key`. See [`CmpKey`] for examples.
    ///
    /// Similar to [`range_mut`](Self::range_mut), the iteration is ordered by
    /// [`T::Key`].
    ///
    /// # Consistency with the key order
    ///
    /// The closure must be consistent with the order of [`T::Key`]. Going
    /// through the keys in order, it must return `Less` for zero or more keys,
    /// then `Equal` for zero or more keys, then `Greater` for the rest. If it
    /// doesn't, the items yielded are unspecified. This won't result in
    /// undefined behavior, and no item is yielded more than once.
    ///
    /// As noted above, for compound keys compared in lexicographic order, this
    /// requirement is satisfied by prefix queries.
    ///
    /// This is similar to the rule for a composite index in a database: with an
    /// index on `(rack, serial)`, one can select by `rack`, or by `rack` and a
    /// range of `serial`, but not by `serial` alone. For lexicographic keys, a
    /// closure that compares only `key.1` is not consistent with the key order.
    ///
    /// The closure is only called before `range_by_mut` returns. The returned
    /// iterator doesn't call it.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug)]
    /// struct Sled {
    ///     rack: String,
    ///     serial: String,
    ///     powered_on: bool,
    /// }
    ///
    /// impl IdOrdItem for Sled {
    ///     type Key<'a> = (&'a str, &'a str);
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         (&self.rack, &self.serial)
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// for (rack, serial) in
    ///     [("r2", "g"), ("r3", "a"), ("r3", "m"), ("r3", "z"), ("r4", "b")]
    /// {
    ///     let sled = Sled {
    ///         rack: rack.to_owned(),
    ///         serial: serial.to_owned(),
    ///         powered_on: false,
    ///     };
    ///     map.insert_unique(sled).unwrap();
    /// }
    ///
    /// // Power on every sled in rack `r3`.
    /// for mut sled in map.range_by_mut(|key| key.0.cmp("r3")) {
    ///     sled.powered_on = true;
    /// }
    ///
    /// let powered_on: Vec<_> = map
    ///     .iter()
    ///     .filter(|sled| sled.powered_on)
    ///     .map(|sled| sled.key())
    ///     .collect();
    /// assert_eq!(powered_on, [("r3", "a"), ("r3", "m"), ("r3", "z")]);
    /// ```
    ///
    /// `range_by_mut` is a versatile building block for many kinds of
    /// database-like queries. For more, see the [`compound-key-queries.rs`]
    /// example.
    ///
    /// [`compound-key-queries.rs`]: https://github.com/oxidecomputer/iddqd/blob/main/crates/iddqd/examples/compound-key-queries.rs
    /// [`T::Key`]: crate::IdOrdItem::Key
    pub fn range_by_mut<F>(&mut self, mut cmp: F) -> RangeMut<'_, T>
    where
        F: for<'k> FnMut(CmpKey<'k, T>) -> Ordering,
    {
        // The `for<'k>` bound on `F` stops `cmp` from holding on to a key that
        // borrows an item, which `RangeMut` later hands out mutably. (This is
        // enforced by the borrow checker -- do not attempt to bypass it!)
        let iter = self
            .tables
            .key_to_item
            .range_by(|index| cmp(CmpKey::new(self.items[index].key())));
        RangeMut::new(&mut self.items, iter)
    }

    /// Splits the map into runs of consecutive items, and returns an iterator
    /// over the runs.
    ///
    /// `pred` is called for every pair of consecutive items. If it returns true,
    /// the two items are in the same chunk. Otherwise, a new chunk starts at the
    /// second item. Each chunk is a [`Range`] with at least one item.
    ///
    /// This is similar to [`slice::chunk_by`]. It is particularly useful for
    /// compound keys, to visit all the items that share a prefix of the key
    /// together. To only visit the items for one prefix, use
    /// [`range_by`](Self::range_by).
    ///
    /// The iterator is lazy: `pred` is called as each chunk is requested.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug)]
    /// struct Sled {
    ///     rack: String,
    ///     serial: String,
    /// }
    ///
    /// impl IdOrdItem for Sled {
    ///     type Key<'a> = (&'a str, &'a str);
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         (&self.rack, &self.serial)
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// for (rack, serial) in
    ///     [("r2", "g"), ("r3", "a"), ("r3", "m"), ("r3", "z"), ("r4", "b")]
    /// {
    ///     let sled = Sled { rack: rack.to_owned(), serial: serial.to_owned() };
    ///     map.insert_unique(sled).unwrap();
    /// }
    ///
    /// // Chunk by rack.
    /// let racks: Vec<Vec<_>> = map
    ///     .chunk_by(|a, b| a.rack == b.rack)
    ///     .map(|sleds| sleds.map(|sled| sled.serial.as_str()).collect())
    ///     .collect();
    /// assert_eq!(racks, [vec!["g"], vec!["a", "m", "z"], vec!["b"]]);
    /// ```
    ///
    /// `chunk_by` is a versatile building block for many kinds of database-like
    /// queries. For more, see the [`compound-key-queries.rs`] example.
    ///
    /// [`compound-key-queries.rs`]: https://github.com/oxidecomputer/iddqd/blob/main/crates/iddqd/examples/compound-key-queries.rs
    /// [`slice::chunk_by`]: https://doc.rust-lang.org/std/primitive.slice.html#method.chunk_by
    pub fn chunk_by<F>(&self, pred: F) -> ChunkBy<'_, T, F>
    where
        F: FnMut(&T, &T) -> bool,
    {
        let iter = self.tables.key_to_item.range_by(|_| Ordering::Equal);
        ChunkBy::new(&self.items, iter, pred)
    }

    /// Splits the map into runs of consecutive items for which `chunk_key`
    /// returns the same value, and returns an iterator over the runs.
    ///
    /// Each element is the value that `chunk_key` returned, along with a
    /// [`Range`] with at least one item.
    ///
    /// This is like [`chunk_by`](Self::chunk_by), but it also returns the value
    /// that the items in each chunk have in common.
    ///
    /// Only items that are next to each other are grouped together, so it is
    /// possible for the same value to be returned more than once. For example,
    /// if the map is ordered by `(rack, serial)`:
    ///
    /// * Splitting by `rack` returns each rack once, since all the items for a rack
    ///   are next to each other.
    /// * Splitting by `serial` can return the same serial several times, once for
    ///   each rack that has the same serial.
    ///
    /// If used with a prefix of the `IdOrdMap`'s key, this is akin to a SQL
    /// `GROUP BY`, except that it returns each group's items rather than an
    /// aggregate.
    ///
    /// The iterator is lazy: `chunk_key` is called as each chunk is requested.
    /// It can be called more than once for an item.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug)]
    /// struct Sled {
    ///     rack: String,
    ///     serial: String,
    /// }
    ///
    /// impl IdOrdItem for Sled {
    ///     type Key<'a> = (&'a str, &'a str);
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         (&self.rack, &self.serial)
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// for (rack, serial) in
    ///     [("r2", "g"), ("r3", "a"), ("r3", "m"), ("r3", "z"), ("r4", "b")]
    /// {
    ///     let sled = Sled { rack: rack.to_owned(), serial: serial.to_owned() };
    ///     map.insert_unique(sled).unwrap();
    /// }
    ///
    /// // Chunk by rack.
    /// let sled_counts: Vec<_> = map
    ///     .chunk_by_key(|sled| sled.rack.as_str())
    ///     .map(|(rack, sleds)| (rack, sleds.count()))
    ///     .collect();
    /// assert_eq!(sled_counts, [("r2", 1), ("r3", 3), ("r4", 1)]);
    /// ```
    pub fn chunk_by_key<'a, K, F>(
        &'a self,
        chunk_key: F,
    ) -> ChunkByKey<'a, T, F>
    where
        K: PartialEq,
        F: FnMut(&'a T) -> K,
    {
        let iter = self.tables.key_to_item.range_by(|_| Ordering::Equal);
        ChunkByKey::new(&self.items, iter, chunk_key)
    }

    /// Checks general invariants of the map.
    ///
    /// The code below always upholds these invariants, but it's useful to have
    /// an explicit check for tests.
    #[doc(hidden)]
    pub fn validate(
        &self,
        compactness: ValidateCompact,
        chaos: ValidateChaos,
    ) -> Result<(), ValidationError>
    where
        T: fmt::Debug,
    {
        self.items.validate(compactness)?;
        self.tables.validate(&self.items, compactness)?;

        // Check that the indexes are all correct.

        for (ix, item) in self.items.iter() {
            let key = item.key();
            let ix1 = match chaos {
                ValidateChaos::Yes => {
                    // Fall back to a linear search.
                    self.linear_search_index(&key)
                }
                ValidateChaos::No => {
                    // Use the B-Tree table to find the index.
                    self.find_index(&key)
                }
            };
            let Some(ix1) = ix1 else {
                return Err(ValidationError::general(format!(
                    "item at index {ix} has no key1 index"
                )));
            };

            if ix1 != ix {
                return Err(ValidationError::General(format!(
                    "item at index {ix} has mismatched indexes: ix1: {ix1}",
                )));
            }
        }

        Ok(())
    }

    /// Checks the structural invariants of the map:
    ///
    /// * The item set is well-formed.
    /// * The B-tree table holds exactly one entry per live item, with no
    ///   duplicate `ItemIndex`es.
    ///
    /// Unlike [`validate`](Self::validate), this does not re-look-up keys
    /// through the user `Ord`, so it holds regardless of whether that `Ord` is
    /// lawful. A buggy comparator can desync the logical key to item mapping,
    /// but it must never break these structural invariants! Doing so would
    /// cause unsoundness, e.g. duplicate indexes enabling mutable aliasing.
    #[doc(hidden)]
    pub fn validate_structural(
        &self,
        compactness: ValidateCompact,
    ) -> Result<(), ValidationError> {
        self.items.validate(compactness)?;
        self.tables.validate(&self.items, compactness)?;
        Ok(())
    }

    /// Inserts a value into the set, returning an error if any duplicates were
    /// added.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    ///
    /// // Successful insertion
    /// assert!(
    ///     map.insert_unique(Item { id: "foo".to_string(), value: 42 }).is_ok()
    /// );
    /// assert!(
    ///     map.insert_unique(Item { id: "bar".to_string(), value: 99 }).is_ok()
    /// );
    ///
    /// // Duplicate key
    /// assert!(
    ///     map.insert_unique(Item { id: "foo".to_string(), value: 100 }).is_err()
    /// );
    /// ```
    pub fn insert_unique(
        &mut self,
        value: T,
    ) -> Result<(), DuplicateItem<T, &T>> {
        let _ = self.insert_unique_impl(value)?;
        Ok(())
    }

    /// Inserts a value into the map, removing and returning the conflicting
    /// item, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    ///
    /// // First insertion - no conflict
    /// let old = map.insert_overwrite(Item { id: "foo".to_string(), value: 42 });
    /// assert!(old.is_none());
    ///
    /// // Overwrite existing key - returns old value
    /// let old = map.insert_overwrite(Item { id: "foo".to_string(), value: 99 });
    /// assert!(old.is_some());
    /// assert_eq!(old.unwrap().value, 42);
    ///
    /// // Verify new value is in the map
    /// assert_eq!(map.get("foo").unwrap().value, 99);
    /// ```
    #[doc(alias = "insert")]
    pub fn insert_overwrite(&mut self, value: T) -> Option<T> {
        // Look up the index directly so all user code is called before any
        // table mutation. A panic in user code therefore leaves the map in its
        // pre-call state.
        //
        // * In the occupied (Some) case, we replace the item in its slot
        //   directly. Going through `OccupiedEntry` would check for key
        //   equality a second time, which is unnecessary. (Even under an
        //   adversarial/lawless Ord, the map remains structurally sound.)
        //
        // * In the vacant case, the lookup has already established that
        //   the key is unique. Calling `insert_unique_impl` would check
        //   for duplicates again, and going through a `VacantEntry`
        //   would also create a `RefMut` and hash the key. We use
        //   `insert_known_unique_impl` instead, which avoids both.
        match self.find_index_by_key(value.key()) {
            Some(index) => Some(self.items.replace(index, value)),
            None => {
                self.insert_known_unique_impl(value);
                None
            }
        }
    }

    /// Returns true if the map contains the given `key`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    ///
    /// assert!(map.contains_key("foo"));
    /// assert!(!map.contains_key("bar"));
    /// ```
    pub fn contains_key<'a, Q>(&'a self, key: &Q) -> bool
    where
        Q: ?Sized + Comparable<T::Key<'a>>,
    {
        self.find_index(key).is_some()
    }

    /// Gets a reference to the value associated with the given `key`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    ///
    /// assert_eq!(map.get("foo").unwrap().value, 42);
    /// assert!(map.get("bar").is_none());
    /// ```
    pub fn get<'a, Q>(&'a self, key: &Q) -> Option<&'a T>
    where
        Q: ?Sized + Comparable<T::Key<'a>>,
    {
        self.find(key)
    }

    /// Gets a mutable reference to the item associated with the given `key`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    ///
    /// if let Some(mut item) = map.get_mut("foo") {
    ///     item.value = 99;
    /// }
    ///
    /// assert_eq!(map.get("foo").unwrap().value, 99);
    /// ```
    pub fn get_mut(&mut self, key: T::Key<'_>) -> Option<RefMut<'_, T>> {
        let index = self.find_index_by_key(key)?;
        self.get_by_index_mut(index)
    }

    /// Removes an item from the map by its `key`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    ///
    /// let removed = map.remove("foo");
    /// assert!(removed.is_some());
    /// assert_eq!(removed.unwrap().value, 42);
    /// assert!(map.is_empty());
    ///
    /// // Removing a non-existent key returns None
    /// assert!(map.remove("bar").is_none());
    /// ```
    pub fn remove(&mut self, key: T::Key<'_>) -> Option<T> {
        let remove_index = self.find_index_by_key(key)?;
        self.remove_by_index(remove_index)
    }

    /// Retrieves an entry by its `key`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_ord_map, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    ///
    /// // Insert via vacant entry
    /// match map.entry("foo") {
    ///     id_ord_map::Entry::Vacant(entry) => {
    ///         entry.insert(Item { id: "foo".to_string(), value: 42 });
    ///     }
    ///     id_ord_map::Entry::Occupied(_) => {}
    /// }
    ///
    /// // Update via occupied entry
    /// match map.entry("foo") {
    ///     id_ord_map::Entry::Occupied(mut entry) => {
    ///         entry.get_mut().value = 99;
    ///     }
    ///     id_ord_map::Entry::Vacant(_) => {}
    /// }
    ///
    /// assert_eq!(map.get("foo").unwrap().value, 99);
    /// ```
    pub fn entry(&mut self, key: T::Key<'_>) -> Entry<'_, T> {
        // See the "Mutable lookups take owned keys" section in the crate docs
        // for why this takes `T::Key<'_>` rather than a `Q`.
        let key = T::upcast_key(key);
        if let Some(index) = self.find_index(&key) {
            drop(key);
            return Entry::Occupied(OccupiedEntry::new(self, index));
        }
        let hash = MapBTreeTable::compute_hash(&key);
        drop(key);
        Entry::Vacant(VacantEntry::new(self, hash))
    }

    /// Returns the first item in the map. The key of this item is the minimum
    /// key in the map.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "charlie".to_string(), value: 30 }).unwrap();
    /// map.insert_unique(Item { id: "alice".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bob".to_string(), value: 99 }).unwrap();
    ///
    /// // First item has the minimum key.
    /// let first = map.first().unwrap();
    /// assert_eq!(first.id, "alice");
    /// assert_eq!(first.value, 42);
    ///
    /// // Empty map returns None.
    /// let empty_map: IdOrdMap<Item> = IdOrdMap::new();
    /// assert!(empty_map.first().is_none());
    /// ```
    #[inline]
    pub fn first(&self) -> Option<&T> {
        self.tables.key_to_item.first().map(|index| &self.items[index])
    }

    /// Returns the first entry in the map for in-place manipulation. The key of
    /// this entry is the minimum key in the map.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "charlie".to_string(), value: 30 }).unwrap();
    /// map.insert_unique(Item { id: "alice".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bob".to_string(), value: 99 }).unwrap();
    ///
    /// // Modify the first entry.
    /// if let Some(mut entry) = map.first_entry() {
    ///     entry.get_mut().value = 100;
    /// }
    ///
    /// assert_eq!(map.get("alice").unwrap().value, 100);
    /// ```
    pub fn first_entry(&mut self) -> Option<OccupiedEntry<'_, T>> {
        let index = self.tables.key_to_item.first()?;
        Some(OccupiedEntry::new(self, index))
    }

    /// Removes and returns the first element in the map. The key of this
    /// element is the minimum key in the map.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "charlie".to_string(), value: 30 }).unwrap();
    /// map.insert_unique(Item { id: "alice".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bob".to_string(), value: 99 }).unwrap();
    ///
    /// // Remove the first element.
    /// let first = map.pop_first().unwrap();
    /// assert_eq!(first.id, "alice");
    /// assert_eq!(first.value, 42);
    /// assert_eq!(map.len(), 2);
    ///
    /// // Remove the next element.
    /// let first = map.pop_first().unwrap();
    /// assert_eq!(first.id, "bob");
    ///
    /// // Empty map returns None.
    /// map.pop_first();
    /// assert!(map.pop_first().is_none());
    /// ```
    pub fn pop_first(&mut self) -> Option<T> {
        let index = self.tables.key_to_item.first()?;
        self.remove_by_index(index)
    }

    /// Returns the last item in the map. The key of this item is the maximum
    /// key in the map.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "charlie".to_string(), value: 30 }).unwrap();
    /// map.insert_unique(Item { id: "alice".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bob".to_string(), value: 99 }).unwrap();
    ///
    /// // Last item has the maximum key.
    /// let last = map.last().unwrap();
    /// assert_eq!(last.id, "charlie");
    /// assert_eq!(last.value, 30);
    ///
    /// // Empty map returns None.
    /// let empty_map: IdOrdMap<Item> = IdOrdMap::new();
    /// assert!(empty_map.last().is_none());
    /// ```
    #[inline]
    pub fn last(&self) -> Option<&T> {
        self.tables.key_to_item.last().map(|index| &self.items[index])
    }

    /// Returns the last entry in the map for in-place manipulation. The key of
    /// this entry is the maximum key in the map.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "charlie".to_string(), value: 30 }).unwrap();
    /// map.insert_unique(Item { id: "alice".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bob".to_string(), value: 99 }).unwrap();
    ///
    /// // Modify the last entry.
    /// if let Some(mut entry) = map.last_entry() {
    ///     entry.get_mut().value = 200;
    /// }
    ///
    /// assert_eq!(map.get("charlie").unwrap().value, 200);
    /// ```
    pub fn last_entry(&mut self) -> Option<OccupiedEntry<'_, T>> {
        let index = self.tables.key_to_item.last()?;
        Some(OccupiedEntry::new(self, index))
    }

    /// Removes and returns the last element in the map. The key of this
    /// element is the maximum key in the map.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "charlie".to_string(), value: 30 }).unwrap();
    /// map.insert_unique(Item { id: "alice".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bob".to_string(), value: 99 }).unwrap();
    ///
    /// // Remove the last element.
    /// let last = map.pop_last().unwrap();
    /// assert_eq!(last.id, "charlie");
    /// assert_eq!(last.value, 30);
    /// assert_eq!(map.len(), 2);
    ///
    /// // Remove the next element.
    /// let last = map.pop_last().unwrap();
    /// assert_eq!(last.id, "bob");
    ///
    /// // Empty map returns None.
    /// map.pop_last();
    /// assert!(map.pop_last().is_none());
    /// ```
    pub fn pop_last(&mut self) -> Option<T> {
        let index = self.tables.key_to_item.last()?;
        self.remove_by_index(index)
    }

    /// Retains only the elements specified by the predicate.
    ///
    /// In other words, remove all items `T` for which `f(RefMut<T>)` returns
    /// false. The elements are visited in ascending key order.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    /// map.insert_unique(Item { id: "bar".to_string(), value: 20 }).unwrap();
    /// map.insert_unique(Item { id: "baz".to_string(), value: 99 }).unwrap();
    ///
    /// // Retain only items where value is greater than 30
    /// map.retain(|item| item.value > 30);
    ///
    /// assert_eq!(map.len(), 2);
    /// assert_eq!(map.get("foo").unwrap().value, 42);
    /// assert_eq!(map.get("baz").unwrap().value, 99);
    /// assert!(map.get("bar").is_none());
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if `f` changes the item's key, as detected by the [`RefMut`].
    pub fn retain<F>(&mut self, mut f: F)
    where
        F: for<'b> FnMut(RefMut<'b, T>) -> bool,
    {
        let items = &mut self.items;
        // This variable is:
        //
        // * None, if the last time `f` was called, it returned true.
        // * Some with the previous index, if the last time `f` was called,
        //   it returned false.
        let mut pending_remove: Option<ItemIndex> = None;

        self.tables.key_to_item.retain(|index| {
            // If `f` returned false last time, remove that item from `items`
            // now, one call later. We do this because of how `BTree::retain`
            // sequences its work:
            //
            // 1. It calls this closure.
            // 2. If the closure returns false, it erases the entry.
            // 3. It calls this closure again for the next entry.
            //
            // If we removed the item from `items` during step 1, then between
            // steps 1 and 2 the tree would hold an index whose slot is vacant.
            // Only iddqd-btree code runs in that gap today, so nothing can
            // panic there. But if something ever did, the map would be left with a
            // stale index in the tree. A later insert could then reuse the
            // vacant slot, and the tree would hold the same index twice,
            // which breaks the `IterMut` invariant.
            //
            // Removing the item here, during step 3, closes the gap. The tree
            // entry is already gone, so if `items.remove` or the user `Drop`
            // below panics, `key_to_item` and `items` are still in sync.
            if let Some(prev) = pending_remove.take() {
                drop(
                    items
                        .remove(prev)
                        .expect("all indexes are present in self.items"),
                );
            }

            let retain = {
                let item = items
                    .get_mut(index)
                    .expect("all indexes are present in self.items");
                f(RefMut::new(item))
            };

            if retain {
                true
            } else {
                pending_remove = Some(index);
                false
            }
        });

        // The last rejected item, if any, is freed and dropped now that its
        // tree entry is gone.
        if let Some(prev) = pending_remove {
            drop(
                items
                    .remove(prev)
                    .expect("all indexes are present in self.items"),
            );
        }
    }

    fn find<'a, Q>(&'a self, k: &Q) -> Option<&'a T>
    where
        Q: ?Sized + Comparable<T::Key<'a>>,
    {
        self.find_index(k).map(|ix| &self.items[ix])
    }

    fn linear_search_index<'a, Q>(&'a self, k: &Q) -> Option<ItemIndex>
    where
        Q: ?Sized + Ord + Equivalent<T::Key<'a>>,
    {
        self.items.iter().find_map(|(index, item)| {
            (k.equivalent(&item.key())).then_some(index)
        })
    }

    fn find_index<'a, Q>(&'a self, k: &Q) -> Option<ItemIndex>
    where
        Q: ?Sized + Comparable<T::Key<'a>>,
    {
        self.tables.key_to_item.find_index(k, |index| self.items[index].key())
    }

    /// Looks up an owned key, borrowing `self` only for as long as the
    /// upcast key lives.
    ///
    /// The `&mut self` methods use this rather than `find_index` so that the
    /// caller's key never observes a borrow at the mutable lifetime. See the
    /// "Mutable lookups take owned keys" section in the crate docs.
    fn find_index_by_key(&self, key: T::Key<'_>) -> Option<ItemIndex> {
        let key = T::upcast_key(key);
        self.find_index(&key)
    }

    pub(super) fn get_by_index(&self, index: ItemIndex) -> Option<&T> {
        self.items.get(index)
    }

    pub(super) fn get_by_index_mut<'a>(
        &'a mut self,
        index: ItemIndex,
    ) -> Option<RefMut<'a, T>> {
        let item = self.items.get_mut(index)?;
        Some(RefMut::new(item))
    }

    pub(super) fn insert_unique_impl(
        &mut self,
        value: T,
    ) -> Result<ItemIndex, DuplicateItem<T, &T>> {
        // Check for duplicates *before* inserting the new item, because we
        // don't want to partially insert the new item and then have to roll
        // back.
        //
        // Scope this `key` to avoid lifetime issues.
        {
            let key = value.key();
            if let Some(index) = self
                .tables
                .key_to_item
                .find_index(&key, |index| self.items[index].key())
            {
                drop(key);
                return Err(DuplicateItem::__internal_new(
                    value,
                    vec![&self.items[index]],
                ));
            }
        }

        Ok(self.insert_known_unique_impl(value))
    }

    /// Inserts `value` without checking for duplicates.
    ///
    /// Only call this after verifying that `value` does not conflict with any
    /// existing item. Callers that haven't determined uniqueness should use
    /// `insert_unique_impl` instead.
    fn insert_known_unique_impl(&mut self, value: T) -> ItemIndex {
        // Take the `GrowHandle` now, after the caller has checked that `value`
        // does not conflict with any existing item, but before the B-tree
        // mutation. With this approach, a panic from `assert_can_grow` (which
        // means that the map is full) cannot leave the B-tree referencing an
        // index that was never assigned to an item.
        //
        // The handle holds `&mut self.items` and is consumed by
        // `GrowHandle::insert`, so the type system enforces that we cannot
        // reach the push without the cap check.
        let grow_handle = self.items.assert_can_grow();
        let key = value.key();
        let insert = self.tables.key_to_item.prepare_insert(
            grow_handle.next_index(),
            &key,
            |index| grow_handle[index].key(),
        );
        drop(key);

        // Commit the item set push *before* the B-tree commit.
        //
        // This matches the *HashMap insert order and gives stronger
        // panic-safety against allocator panics:
        //
        // * If `grow_handle.insert` panics on allocation (what this code does
        //   first), the `insert` handle is dropped without committing, so
        //   neither the item set nor the B-tree is mutated.
        // * If `insert.insert` panics on allocation (a B-tree node split is the
        //   only way this is possible), the item set holds an orphan slot, but it's
        //   invisible to every map operation because no B-tree entry points to
        //   it.
        //
        // This isn't an issue today because the global allocator aborts on
        // panic, but this is defensively coded. (But in any case this is quite
        // theoretical -- most Rust code in the wild is likely not prepared for
        // allocator panics that don't abort.)
        let next_index = grow_handle.insert(value);
        insert.insert();

        next_index
    }

    pub(super) fn remove_by_index(
        &mut self,
        remove_index: ItemIndex,
    ) -> Option<T> {
        // For panic safety, read the key while self.items still holds the slot,
        // then locate the B-tree entry before mutating self.items.
        //
        // `BTree::entry` is panic-safe under user-`Ord` panics, since
        // comparator panics during the search abort the lookup without
        // modifying the tree. This means that a panic at this point leaves
        // both items and the B-tree unmodified. After the entry has been
        // located, `drop(key)` can run user code, so it must happen before the
        // B-tree or item slot is mutated.
        //
        // If BTree::entry returns normally but misses due to already-broken
        // tree ordering, the prepared remove falls back to exact-index cleanup
        // before this item slot can be reused.
        let key = self.items.get(remove_index)?.key();
        let remove = self.tables.key_to_item.prepare_remove(
            remove_index,
            &key,
            |index| self.items[index].key(),
        );
        drop(key);
        if !remove.remove() {
            self.tables.key_to_item.remove_exact(remove_index);
        }
        Some(
            self.items
                .remove(remove_index)
                .expect("items[remove_index] was Occupied above"),
        )
    }

    pub(super) fn replace_at_index(&mut self, index: ItemIndex, value: T) -> T {
        // We check the key before removing it, to avoid leaving the map in an
        // inconsistent state.
        let old_key =
            self.get_by_index(index).expect("index is known to be valid").key();
        if T::upcast_key(old_key) != value.key() {
            panic!(
                "must insert a value with \
                 the same key used to create the entry"
            );
        }

        // Now that we know the key is the same, we can replace the value
        // directly without needing to tweak any tables.
        self.items.replace(index, value)
    }
}

impl<T: IdOrdItem + fmt::Debug> IdOrdMap<T> {
    /// Returns a value that formats the map as `{key: item, ...}`, in key
    /// order.
    ///
    /// The [`Debug`](fmt::Debug) impl for `IdOrdMap` formats items only, as a
    /// set, and requires just `T: Debug`. This method also requires the key
    /// type to be `Debug` for the lifetime of the borrow.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
    ///
    /// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    /// struct Item {
    ///     id: String,
    ///     value: u32,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.id
    ///     }
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// map.insert_unique(Item { id: "foo".to_string(), value: 42 }).unwrap();
    ///
    /// assert_eq!(
    ///     format!("{:?}", map.debug_with_keys()),
    ///     "{\"foo\": Item { id: \"foo\", value: 42 }}",
    /// );
    /// assert_eq!(format!("{map:?}"), "{Item { id: \"foo\", value: 42 }}");
    /// ```
    pub fn debug_with_keys<'a>(&'a self) -> impl fmt::Debug + 'a
    where
        T::Key<'a>: fmt::Debug,
    {
        struct DebugWithKeys<'a, T: IdOrdItem>(&'a IdOrdMap<T>);

        impl<'a, T: IdOrdItem + fmt::Debug> fmt::Debug for DebugWithKeys<'a, T>
        where
            T::Key<'a>: fmt::Debug,
        {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut map = f.debug_map();
                for item in self.0.iter() {
                    // `self.0` is borrowed for 'a, so `item: &'a T` and the
                    // key is `T::Key<'a>` without any lifetime extension.
                    let key: T::Key<'a> = item.key();
                    map.entry(&key, item);
                }
                map.finish()
            }
        }

        DebugWithKeys(self)
    }
}

impl<T: IdOrdItem + fmt::Debug> fmt::Debug for IdOrdMap<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<T: IdOrdItem + PartialEq> PartialEq for IdOrdMap<T> {
    fn eq(&self, other: &Self) -> bool {
        // Items are stored in sorted order, so we can just walk over both
        // iterators.
        if self.items.len() != other.items.len() {
            return false;
        }

        self.iter().zip(other.iter()).all(|(item1, item2)| {
            // Check that the items are equal.
            item1 == item2
        })
    }
}

// The Eq bound on T ensures that the IdOrdMap forms an equivalence class.
impl<T: IdOrdItem + Eq> Eq for IdOrdMap<T> {}

/// The `Extend` implementation overwrites duplicates. In the future, there will
/// also be an `extend_unique` method that will return an error.
impl<T: IdOrdItem> Extend<T> for IdOrdMap<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        // Keys may already be present in the map, or multiple times in the
        // iterator. Reserve the entire hint lower bound if the map is empty.
        // Otherwise reserve half the hint (rounded up), so the map will only
        // resize twice in the worst case.
        let iter = iter.into_iter();
        let reserve = if self.is_empty() {
            iter.size_hint().0
        } else {
            iter.size_hint().0.div_ceil(2)
        };
        self.reserve(reserve);
        for item in iter {
            self.insert_overwrite(item);
        }
    }
}

impl<'a, T: IdOrdItem> IntoIterator for &'a IdOrdMap<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T: IdOrdItem> IntoIterator for &'a mut IdOrdMap<T> {
    type Item = RefMut<'a, T>;
    type IntoIter = IterMut<'a, T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<T: IdOrdItem> IntoIterator for IdOrdMap<T> {
    type Item = T;
    type IntoIter = IntoIter<T>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        IntoIter::new(self.items, self.tables)
    }
}

/// The `FromIterator` implementation for `IdOrdMap` overwrites duplicate
/// items.
///
/// To reject duplicates, use [`IdOrdMap::from_iter_unique`].
///
/// # Examples
///
/// ```
/// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
///
/// #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
/// struct Item {
///     id: String,
///     value: u32,
/// }
///
/// impl IdOrdItem for Item {
///     type Key<'a> = &'a str;
///
///     fn key(&self) -> Self::Key<'_> {
///         &self.id
///     }
///
///     id_upcast!();
/// }
///
/// let items = vec![
///     Item { id: "foo".to_string(), value: 42 },
///     Item { id: "bar".to_string(), value: 20 },
///     Item { id: "foo".to_string(), value: 100 }, // duplicate key, overwrites
/// ];
///
/// let map: IdOrdMap<Item> = items.into_iter().collect();
/// assert_eq!(map.len(), 2);
/// assert_eq!(map.get("foo").unwrap().value, 100); // last value wins
/// assert_eq!(map.get("bar").unwrap().value, 20);
/// ```
impl<T: IdOrdItem> FromIterator<T> for IdOrdMap<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut map = IdOrdMap::new();
        map.extend(iter);
        map
    }
}
