use super::{
    super::search::SearchResult::*, BTreeMap, IntoValues, Range as MapRange,
    RangeMut as MapRangeMut, Values, ValuesMut, entry as map_entry,
};
use core::{cmp::Ordering, fmt, iter::FusedIterator};

/// An ordered set based on a B-Tree with an external comparator.
///
/// Unlike std's [`BTreeSet`] or [`BTreeMap`], this tree does not use or require
/// [`Ord`] for its elements. Instead, methods that need to perform ordering
/// accept a comparator function, similar to [`slice::binary_search_by`].
///
/// It is a logic error for an item's ordering relative to any other item, as
/// determined by the provided comparator function, to change while it is in the
/// set. The behavior resulting from such a logic error is not specified, but
/// will be encapsulated to the `BTree` that observed the logic error and not
/// result in undefined behavior. This could include panics, incorrect results,
/// aborts, memory leaks, and non-termination.
///
/// # Examples
///
/// ```
/// use iddqd_btree::{BTree, Entry};
///
/// let mut tree: BTree<&str> = BTree::new();
///
/// // There is no `insert` method. To insert an element, use `entry`, then
/// // `insert` if vacant.
/// for name in ["cherry", "apple", "banana"] {
///     match tree.entry(|stored| stored.cmp(&name)) {
///         Entry::Vacant(entry) => {
///             entry.insert(name);
///         }
///         Entry::Occupied(_) => panic!("{name} is already in the tree"),
///     }
/// }
///
/// // Iteration follows the order defined by the comparator.
/// assert_eq!(
///     tree.iter().collect::<Vec<_>>(),
///     [&"apple", &"banana", &"cherry"]
/// );
///
/// assert_eq!(tree.find(|stored| stored.cmp(&"banana")), Some(&"banana"));
/// assert_eq!(tree.find(|stored| stored.cmp(&"durian")), None);
/// ```
///
/// An example showing a comparator that refers to external data. Here, the tree
/// holds indexes into a separate array. (This is roughly how `iddqd` uses
/// `BTree`.)
///
/// ```
/// use iddqd_btree::{BTree, Entry};
///
/// let names = ["cherry", "apple", "banana"];
///
/// let mut by_name: BTree<usize> = BTree::new();
/// for index in 0..names.len() {
///     let entry = by_name.entry(|&stored| names[stored].cmp(names[index]));
///     if let Entry::Vacant(entry) = entry {
///         entry.insert(index);
///     }
/// }
///
/// assert_eq!(by_name.iter().collect::<Vec<_>>(), [&1, &2, &0]);
/// assert_eq!(by_name.find(|&stored| names[stored].cmp("banana")), Some(&2));
/// ```
///
/// [`BTreeSet`]: real_alloc::collections::BTreeSet
/// [`BTreeMap`]: real_alloc::collections::BTreeMap
/// [`slice::binary_search_by`]: slice::binary_search_by
#[derive(Clone)]
pub struct BTree<T> {
    // Elements are stored as the values of a `BTreeMap` with `()` keys. Storing
    // elements as values lets `iter_mut` reuse `BTreeMap::values_mut`.
    pub(super) map: BTreeMap<(), T>,
}

impl<T> BTree<T> {
    /// Makes a new, empty `BTree`.
    /// Does not allocate anything on its own.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::BTree;
    ///
    /// let tree: BTree<u32> = BTree::new();
    /// assert!(tree.is_empty());
    /// ```
    pub const fn new() -> Self {
        Self { map: BTreeMap::new() }
    }

    /// Returns the number of elements in the set.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// assert_eq!(tree.len(), 0);
    ///
    /// if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&1)) {
    ///     entry.insert(1);
    /// }
    /// assert_eq!(tree.len(), 1);
    /// ```
    pub const fn len(&self) -> usize {
        self.map.len()
    }

    /// Returns `true` if the set contains no elements.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// assert!(tree.is_empty());
    ///
    /// if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&1)) {
    ///     entry.insert(1);
    /// }
    /// assert!(!tree.is_empty());
    /// ```
    pub const fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Clears the set, removing all elements.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// for value in [3, 1, 2] {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&value)) {
    ///         entry.insert(value);
    ///     }
    /// }
    ///
    /// tree.clear();
    /// assert!(tree.is_empty());
    /// ```
    pub fn clear(&mut self) {
        self.map.clear();
    }

    /// Searches the set with a comparator function, and returns a reference to
    /// the matching element, if any.
    ///
    /// The comparator function should return an order code that indicates
    /// whether its argument is `Less` than, `Equal` to, or `Greater` than the
    /// desired target. If the comparator function does not implement an order
    /// consistent with the order of the set, the returned result is unspecified
    /// and meaningless.
    ///
    /// If the comparator function uses a broader equivalence class than the
    /// comparator function used to store the element, any of the elements in the
    /// equivalence class may be returned.
    ///
    /// If the comparator function panics, the panic propagates and the set is
    /// left unchanged.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<(u32, &str)> = BTree::new();
    ///
    /// // Fill the tree with pairs, ordered by the first element (the number).
    /// for pair in [(3, "three"), (1, "one"), (2, "two")] {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.0.cmp(&pair.0))
    ///     {
    ///         entry.insert(pair);
    ///     }
    /// }
    ///
    /// // Search by the number in each pair.
    /// assert_eq!(tree.find(|stored| stored.0.cmp(&2)), Some(&(2, "two")));
    /// assert_eq!(tree.find(|stored| stored.0.cmp(&4)), None);
    /// ```
    pub fn find<'a, F>(&'a self, cmp: F) -> Option<&'a T>
    where
        F: FnMut(&'a T) -> Ordering,
    {
        let root = self.map.root.as_ref()?.reborrow();
        match root.search_tree_by_immut(cmp) {
            Found(handle) => Some(handle.into_kv().1),
            GoDown(_) => None,
        }
    }

    /// Constructs a double-ended iterator over a sub-range of elements in the
    /// set, as determined by the comparator function.
    ///
    /// The comparator function is expected to return:
    ///
    /// * `Less` for elements below the range.
    /// * `Equal` for elements in the range.
    /// * `Greater` for elements above the range.
    ///
    /// (This is the same convention as [`find`](Self::find), though that is
    /// typically intended for single elements while this is intended for an
    /// entire range.)
    ///
    /// The comparator function must be consistent with the order of the set.
    /// Going through the set in order, it must return zero or more `Less`s,
    /// then zero or more `Equal`s, then zero or more `Greater`s. If it doesn't,
    /// the elements that the iterator returns are unspecified and meaningless.
    /// As with the other logic errors described on [`BTree`], this never
    /// results in undefined behavior.
    ///
    /// Regardless of whether the comparator function is buggy, the iterator
    /// returns each element at most once.
    ///
    /// The comparator function is called as much as necessary before this
    /// function returns. (In other words, the returned [`Range`] does not hold
    /// on to the comparator.)
    ///
    /// # Examples
    ///
    /// A simple example:
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    /// use std::cmp::Ordering;
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// for value in 0..10 {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&value)) {
    ///         entry.insert(value);
    ///     }
    /// }
    ///
    /// // The elements from 3 (inclusive) to 8 (exclusive). For constant bounds,
    /// // you can use this style.
    /// let range = tree.range(|value| match *value {
    ///     ..3 => Ordering::Less,
    ///     3..8 => Ordering::Equal,
    ///     8.. => Ordering::Greater,
    /// });
    /// assert_eq!(range.collect::<Vec<_>>(), [&3, &4, &5, &6, &7]);
    ///
    /// // For non-constant bounds, use an `if`/`else` chain. This range is
    /// // from `start` (exclusive) to `end` (inclusive).
    /// let start = 3;
    /// let end = 8;
    /// let range = tree.range(|value| {
    ///     if *value <= start {
    ///         Ordering::Less
    ///     } else if *value > end {
    ///         Ordering::Greater
    ///     } else {
    ///         Ordering::Equal
    ///     }
    /// });
    /// // The iterator is double-ended so reversing it works.
    /// assert_eq!(range.rev().collect::<Vec<_>>(), [&8, &7, &6, &5, &4]);
    /// ```
    ///
    /// A comparator function can also select every element that matches a
    /// prefix of the order. Here, the set is ordered by both fields of each
    /// pair, and the range selects the pairs whose first field is 3. This is a
    /// well-defined comparator and will not cause the B-tree to malfunction.
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<(u32, &str)> = BTree::new();
    /// for pair in [(3, "c"), (2, "a"), (3, "a"), (4, "a"), (3, "b")] {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&pair)) {
    ///         entry.insert(pair);
    ///     }
    /// }
    ///
    /// let range = tree.range(|stored| stored.0.cmp(&3));
    /// let expected = [&(3, "a"), &(3, "b"), &(3, "c")];
    /// assert_eq!(range.collect::<Vec<_>>(), expected);
    /// ```
    pub fn range<'a, F>(&'a self, cmp: F) -> Range<'a, T>
    where
        F: FnMut(&'a T) -> Ordering,
    {
        Range { inner: self.map.range_by(cmp) }
    }

    /// Constructs a mutable double-ended iterator over a sub-range of elements
    /// in the set, as determined by the comparator function.
    ///
    /// The comparator function is expected to return:
    ///
    /// * `Less` for elements below the range.
    /// * `Equal` for elements in the range.
    /// * `Greater` for elements above the range.
    ///
    /// (This is the same convention as [`entry`](Self::entry), though that is
    /// typically intended for single elements while this is intended for an
    /// entire range.)
    ///
    /// The comparator function must be consistent with the order of the set.
    /// Going through the set in order, it must return zero or more `Less`s,
    /// then zero or more `Equal`s, then zero or more `Greater`s. If it doesn't,
    /// the elements that the iterator returns are unspecified and meaningless.
    /// As with the other logic errors described on [`BTree`], this never
    /// results in undefined behavior. (In particular, the iterator never
    /// returns two mutable references to the same element.)
    ///
    /// The comparator function is only called before this function returns. (In
    /// other words, the returned [`RangeMut`] does not hold on to the
    /// comparator.)
    ///
    /// Changing an element must not change its relative sort order. Doing so is
    /// a logic error, as described in the type-level documentation for `BTree`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    /// use std::cmp::Ordering;
    ///
    /// let mut tree: BTree<(u32, u32)> = BTree::new();
    /// for pair in [(1, 0), (2, 0), (3, 0), (4, 0)] {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&pair)) {
    ///         entry.insert(pair);
    ///     }
    /// }
    ///
    /// // Count a visit to each pair from 2 (inclusive) to 4 (exclusive). No
    /// // two pairs share a first field, so changing only the second field
    /// // keeps them in the same order.
    /// let range = tree.range_mut(|pair| match pair.0 {
    ///     ..2 => Ordering::Less,
    ///     2..4 => Ordering::Equal,
    ///     4.. => Ordering::Greater,
    /// });
    /// for pair in range {
    ///     pair.1 += 1;
    /// }
    ///
    /// let expected = [&(1, 0), &(2, 1), &(3, 1), &(4, 0)];
    /// assert_eq!(tree.iter().collect::<Vec<_>>(), expected);
    /// ```
    pub fn range_mut<F>(&mut self, cmp: F) -> RangeMut<'_, T>
    where
        F: FnMut(&T) -> Ordering,
    {
        RangeMut { inner: self.map.range_mut_by(cmp) }
    }

    /// Gets the entry that a comparator function finds in the set, for in-place
    /// manipulation.
    ///
    /// The comparator function has the same semantics as [`find`](Self::find).
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut counts: BTree<(&str, u32)> = BTree::new();
    ///
    /// // Count how many times each word occurs.
    /// for word in ["a", "b", "a", "c", "a", "b"] {
    ///     match counts.entry(|stored| stored.0.cmp(word)) {
    ///         Entry::Occupied(mut entry) => entry.get_mut().1 += 1,
    ///         Entry::Vacant(entry) => {
    ///             entry.insert((word, 1));
    ///         }
    ///     }
    /// }
    /// assert_eq!(
    ///     counts.iter().collect::<Vec<_>>(),
    ///     [&("a", 3), &("b", 2), &("c", 1)],
    /// );
    ///
    /// // With an occupied entry, you can also remove the corresponding element.
    /// if let Entry::Occupied(entry) = counts.entry(|stored| stored.0.cmp("b")) {
    ///     assert_eq!(entry.remove(), ("b", 2));
    /// }
    /// assert_eq!(counts.len(), 2);
    /// ```
    pub fn entry<F>(&mut self, cmp: F) -> Entry<'_, T>
    where
        F: FnMut(&T) -> Ordering,
    {
        match self.map.entry_by((), cmp) {
            map_entry::Entry::Occupied(inner) => {
                Entry::Occupied(OccupiedEntry { inner })
            }
            map_entry::Entry::Vacant(inner) => {
                Entry::Vacant(VacantEntry { inner })
            }
        }
    }

    /// Finds `N` different elements in the tree.
    ///
    /// This is intended for two-phase bulk removal of several elements from the
    /// tree. All comparisons are performed in this initial phase, and removal
    /// afterwards is a purely structural operation.
    ///
    /// `cmp` is called with the number of the element being searched for, from
    /// 0 to `N - 1`, and a stored element. The expected semantics are the same
    /// as [`find`](Self::find).
    ///
    /// If all searches were successful and distinct, returns `Ok` with the
    /// found elements. Otherwise, returns `Err`:
    ///
    /// * [`OccupiedEntriesError::NotFound`] if a particular search was unable to
    ///   find an element.
    /// * [`OccupiedEntriesError::Overlapping`] if two searches found the same
    ///   element.
    ///
    /// With the current algorithm, `N` must be 6 or below. Above that, a
    /// compile error is produced.
    ///
    /// # Examples
    ///
    /// Two-phase search and removal:
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// struct Person {
    ///     name: &'static str,
    ///     email: &'static str,
    /// }
    ///
    /// let people = [
    ///     Person { name: "Ada", email: "ada@example.com" },
    ///     Person { name: "Grace", email: "grace@example.com" },
    ///     Person { name: "Edsger", email: "edsger@example.com" },
    /// ];
    ///
    /// let mut by_name: BTree<usize> = BTree::new();
    /// let mut by_email: BTree<usize> = BTree::new();
    /// for index in 0..people.len() {
    ///     let name = people[index].name;
    ///     if let Entry::Vacant(entry) =
    ///         by_name.entry(|&stored| people[stored].name.cmp(name))
    ///     {
    ///         entry.insert(index);
    ///     }
    ///     let email = people[index].email;
    ///     if let Entry::Vacant(entry) =
    ///         by_email.entry(|&stored| people[stored].email.cmp(email))
    ///     {
    ///         entry.insert(index);
    ///     }
    /// }
    /// assert_eq!(by_name.iter().collect::<Vec<_>>(), [&0, &2, &1]);
    /// assert_eq!(by_email.iter().collect::<Vec<_>>(), [&0, &2, &1]);
    ///
    /// let remove = [0, 2];
    /// // Phase 1: bulk search and preparation.
    /// let name_entries = by_name
    ///     .occupied_entries::<2, _>(|i, &stored| {
    ///         people[stored].name.cmp(people[remove[i]].name)
    ///     })
    ///     .expect("both people are in by_name");
    /// // We can also do the same preparation in another tree.
    /// let email_entries = by_email
    ///     .occupied_entries::<2, _>(|i, &stored| {
    ///         people[stored].email.cmp(people[remove[i]].email)
    ///     })
    ///     .expect("both people are in by_email");
    ///
    /// // Phase 2: bulk removal.
    /// assert_eq!(name_entries.remove(), [0, 2]);
    /// assert_eq!(email_entries.remove(), [0, 2]);
    ///
    /// assert_eq!(by_name.iter().collect::<Vec<_>>(), [&1]);
    /// assert_eq!(by_email.iter().collect::<Vec<_>>(), [&1]);
    /// ```
    pub fn occupied_entries<const N: usize, F>(
        &mut self,
        cmp: F,
    ) -> Result<OccupiedEntries<'_, T, N>, OccupiedEntriesError>
    where
        F: FnMut(usize, &T) -> Ordering,
    {
        let inner = map_entry::OccupiedEntries::find_by(&mut self.map, cmp)?;
        Ok(OccupiedEntries { inner })
    }

    /// Returns a reference to the first element in the set, if any.
    /// This element is always the minimum of all elements in the set.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// assert_eq!(tree.first(), None);
    ///
    /// for value in [3, 1, 2] {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&value)) {
    ///         entry.insert(value);
    ///     }
    /// }
    /// assert_eq!(tree.first(), Some(&1));
    /// ```
    pub fn first(&self) -> Option<&T> {
        self.map.first_key_value().map(|((), value)| value)
    }

    /// Returns a reference to the last element in the set, if any.
    /// This element is always the maximum of all elements in the set.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// assert_eq!(tree.last(), None);
    ///
    /// for value in [3, 1, 2] {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&value)) {
    ///         entry.insert(value);
    ///     }
    /// }
    /// assert_eq!(tree.last(), Some(&3));
    /// ```
    pub fn last(&self) -> Option<&T> {
        self.map.last_key_value().map(|((), value)| value)
    }

    /// Retains only the elements specified by the predicate.
    ///
    /// In other words, remove all elements `e` for which `f(&mut e)` returns
    /// `false`. The elements are visited in ascending order.
    ///
    /// The predicate is allowed to change retained elements. Changing an
    /// element must not change its relative sort order. Doing so is a logic
    /// error, as described in the type-level documentation for `BTree`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// for value in 0..8 {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&value)) {
    ///         entry.insert(value);
    ///     }
    /// }
    ///
    /// // Keep only the even numbers.
    /// tree.retain(|value| *value % 2 == 0);
    /// assert_eq!(tree.iter().collect::<Vec<_>>(), [&0, &2, &4, &6]);
    ///
    /// // Change the elements. Halving every element keeps them in the same
    /// // order.
    /// tree.retain(|value| {
    ///     *value /= 2;
    ///     true
    /// });
    /// assert_eq!(tree.iter().collect::<Vec<_>>(), [&0, &1, &2, &3]);
    /// ```
    pub fn retain<F>(&mut self, mut f: F)
    where
        F: FnMut(&mut T) -> bool,
    {
        self.map.retain(|(), value| f(value));
    }

    /// Gets an iterator that visits the elements in the `BTree` in ascending
    /// order.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// for value in [3, 1, 2] {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&value)) {
    ///         entry.insert(value);
    ///     }
    /// }
    ///
    /// let mut iter = tree.iter();
    /// assert_eq!(iter.next(), Some(&1));
    /// assert_eq!(iter.next(), Some(&2));
    /// assert_eq!(iter.next(), Some(&3));
    /// assert_eq!(iter.next(), None);
    /// ```
    pub fn iter(&self) -> Iter<'_, T> {
        Iter { inner: self.map.values() }
    }

    /// Gets a mutable iterator over the elements of the set, in ascending order.
    ///
    /// Changing an element must not change its relative sort order. Doing so is
    /// a logic error, as described in the type-level documentation for `BTree`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd_btree::{BTree, Entry};
    ///
    /// let mut tree: BTree<u32> = BTree::new();
    /// for value in [3, 1, 2] {
    ///     if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&value)) {
    ///         entry.insert(value);
    ///     }
    /// }
    ///
    /// // Adding the same amount to every element keeps them in the same order.
    /// for value in tree.iter_mut() {
    ///     *value += 10;
    /// }
    /// assert_eq!(tree.iter().collect::<Vec<_>>(), [&11, &12, &13]);
    /// ```
    pub fn iter_mut(&mut self) -> IterMut<'_, T> {
        IterMut { inner: self.map.values_mut() }
    }
}

impl<T> Default for BTree<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: fmt::Debug> fmt::Debug for BTree<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<'a, T> IntoIterator for &'a BTree<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;

    fn into_iter(self) -> Iter<'a, T> {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut BTree<T> {
    type Item = &'a mut T;
    type IntoIter = IterMut<'a, T>;

    fn into_iter(self) -> IterMut<'a, T> {
        self.iter_mut()
    }
}

impl<T> IntoIterator for BTree<T> {
    type Item = T;
    type IntoIter = IntoIter<T>;

    fn into_iter(self) -> IntoIter<T> {
        IntoIter { inner: self.map.into_values() }
    }
}

/// A view into a single entry in a set, which may either be vacant or
/// occupied.
///
/// This `enum` is constructed from the [`entry`] method on [`BTree`].
///
/// [`entry`]: BTree::entry
pub enum Entry<'a, T> {
    /// An occupied entry.
    Occupied(OccupiedEntry<'a, T>),
    /// A vacant entry.
    Vacant(VacantEntry<'a, T>),
}

impl<T: fmt::Debug> fmt::Debug for Entry<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Entry::Occupied(entry) => {
                f.debug_tuple("Entry").field(entry).finish()
            }
            Entry::Vacant(entry) => {
                f.debug_tuple("Entry").field(entry).finish()
            }
        }
    }
}

/// A view into an occupied entry in a `BTree`.
/// It is part of the [`Entry`] enum.
pub struct OccupiedEntry<'a, T> {
    inner: map_entry::OccupiedEntry<'a, (), T>,
}

impl<'a, T> OccupiedEntry<'a, T> {
    /// Gets a reference to the element in the entry.
    pub fn get(&self) -> &T {
        self.inner.get()
    }

    /// Gets a mutable reference to the element in the entry.
    ///
    /// If you need a reference to the `OccupiedEntry` that may outlive the
    /// destruction of the `Entry` value, see [`into_mut`].
    ///
    /// [`into_mut`]: OccupiedEntry::into_mut
    pub fn get_mut(&mut self) -> &mut T {
        self.inner.get_mut()
    }

    /// Converts the entry into a mutable reference to its element.
    ///
    /// If you need multiple references to the `OccupiedEntry`, see [`get_mut`].
    ///
    /// [`get_mut`]: OccupiedEntry::get_mut
    pub fn into_mut(self) -> &'a mut T {
        self.inner.into_mut()
    }

    /// Takes the element of the entry out of the set, and returns it.
    pub fn remove(self) -> T {
        self.inner.remove()
    }
}

impl<T: fmt::Debug> fmt::Debug for OccupiedEntry<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("OccupiedEntry").field(self.get()).finish()
    }
}

/// A view into a vacant entry in a `BTree`.
/// It is part of the [`Entry`] enum.
pub struct VacantEntry<'a, T> {
    inner: map_entry::VacantEntry<'a, (), T>,
}

impl<'a, T> VacantEntry<'a, T> {
    /// Sets the element of the entry to `value`, and returns a mutable reference
    /// to it.
    ///
    /// `value` must be correctly positioned according to the set's order. If
    /// this is not the case, then this is a logic error, as described on
    /// `BTree`.
    pub fn insert(self, value: T) -> &'a mut T {
        self.inner.insert(value)
    }
}

impl<T> fmt::Debug for VacantEntry<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VacantEntry")
    }
}

/// A view into `N` different elements of a [`BTree`].
///
/// Returned by [`BTree::occupied_entries`].
pub struct OccupiedEntries<'a, T, const N: usize> {
    inner: map_entry::OccupiedEntries<'a, (), T, N>,
}

impl<'a, T, const N: usize> OccupiedEntries<'a, T, N> {
    /// Removes the elements from the tree, returning them in the order they
    /// were searched for.
    ///
    /// This is a purely structural operation that doesn't perform any
    /// comparisons or drop any elements.
    pub fn remove(self) -> [T; N] {
        self.inner.remove_kvs().map(|((), value)| value)
    }
}

impl<T, const N: usize> fmt::Debug for OccupiedEntries<'_, T, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OccupiedEntries").finish_non_exhaustive()
    }
}

/// Error returned by [`BTree::occupied_entries`].
///
/// The numbers are positions in the order of the searches, from 0 to `N - 1`,
/// as passed into `cmp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OccupiedEntriesError {
    /// Search number `search` was unable to find an element.
    NotFound { search: usize },
    /// Searches `first` and `second` found the same element.
    ///
    /// `first` is less than `second`. This usually means the same element was
    /// searched for twice.
    Overlapping { first: usize, second: usize },
}

impl fmt::Display for OccupiedEntriesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound { search } => {
                write!(f, "search {search} found no element")
            }
            Self::Overlapping { first, second } => {
                write!(
                    f,
                    "searches {first} and {second} found the same element"
                )
            }
        }
    }
}

impl core::error::Error for OccupiedEntriesError {}

/// An iterator over the items of a `BTree`.
///
/// This `struct` is created by the [`iter`] method on [`BTree`].
/// See its documentation for more.
///
/// [`iter`]: BTree::iter
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct Iter<'a, T> {
    inner: Values<'a, (), T>,
}

impl<T> Clone for Iter<'_, T> {
    fn clone(&self) -> Self {
        Self { inner: self.inner.clone() }
    }
}

impl<T> Default for Iter<'_, T> {
    fn default() -> Self {
        Self { inner: Values::default() }
    }
}

impl<T: fmt::Debug> fmt::Debug for Iter<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.fmt(f)
    }
}

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;

    #[inline]
    fn next(&mut self) -> Option<&'a T> {
        self.inner.next()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }

    fn last(self) -> Option<&'a T> {
        self.inner.last()
    }
}

impl<T> DoubleEndedIterator for Iter<'_, T> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.next_back()
    }
}

impl<T> ExactSizeIterator for Iter<'_, T> {
    #[inline]
    fn len(&self) -> usize {
        self.inner.len()
    }
}

impl<T> FusedIterator for Iter<'_, T> {}

/// An iterator over a sub-range of the items of a `BTree`, in ascending order.
///
/// Created by the [`range`] method on [`BTree`]. See its documentation for
/// more.
///
/// [`range`]: BTree::range
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct Range<'a, T> {
    inner: MapRange<'a, (), T>,
}

impl<T> Clone for Range<'_, T> {
    fn clone(&self) -> Self {
        Self { inner: self.inner.clone() }
    }
}

impl<T> Default for Range<'_, T> {
    fn default() -> Self {
        Self { inner: MapRange::default() }
    }
}

impl<T: fmt::Debug> fmt::Debug for Range<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.clone()).finish()
    }
}

impl<'a, T> Iterator for Range<'a, T> {
    type Item = &'a T;

    #[inline]
    fn next(&mut self) -> Option<&'a T> {
        self.inner.next().map(|((), value)| value)
    }

    fn last(self) -> Option<&'a T> {
        self.inner.last().map(|((), value)| value)
    }
}

impl<T> DoubleEndedIterator for Range<'_, T> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.next_back().map(|((), value)| value)
    }
}

impl<T> FusedIterator for Range<'_, T> {}

/// A mutable iterator over the items of a `BTree`.
///
/// This `struct` is created by the [`iter_mut`] method on [`BTree`]. See its
/// documentation for more.
///
/// [`iter_mut`]: BTree::iter_mut
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct IterMut<'a, T> {
    inner: ValuesMut<'a, (), T>,
}

impl<T> Default for IterMut<'_, T> {
    fn default() -> Self {
        Self { inner: ValuesMut::default() }
    }
}

// This doesn't print the remaining elements because that doesn't seem very
// useful, and the similar code in `std` was found to be unsound
// (https://github.com/rust-lang/rust/issues/167157). The `std` code can be
// fixed, but it's better to just delete the unsafety.
impl<T> fmt::Debug for IterMut<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IterMut")
            .field("len", &self.len())
            .finish_non_exhaustive()
    }
}

impl<'a, T> Iterator for IterMut<'a, T> {
    type Item = &'a mut T;

    #[inline]
    fn next(&mut self) -> Option<&'a mut T> {
        self.inner.next()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }

    fn last(self) -> Option<&'a mut T> {
        self.inner.last()
    }
}

impl<T> DoubleEndedIterator for IterMut<'_, T> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.next_back()
    }
}

impl<T> ExactSizeIterator for IterMut<'_, T> {
    #[inline]
    fn len(&self) -> usize {
        self.inner.len()
    }
}

impl<T> FusedIterator for IterMut<'_, T> {}

/// A mutable iterator over a sub-range of the items of a `BTree`, in ascending
/// order.
///
/// This `struct` is created by the [`range_mut`] method on [`BTree`]. See its
/// documentation for more.
///
/// [`range_mut`]: BTree::range_mut
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct RangeMut<'a, T> {
    inner: MapRangeMut<'a, (), T>,
}

impl<T> Default for RangeMut<'_, T> {
    fn default() -> Self {
        Self { inner: MapRangeMut::default() }
    }
}

// Like `IterMut`, this doesn't print the remaining elements to avoid the risk
// that we create a shared reference to memory that the caller has a mutable
// reference to (https://github.com/rust-lang/rust/issues/167157).
impl<T> fmt::Debug for RangeMut<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RangeMut").finish_non_exhaustive()
    }
}

impl<'a, T> Iterator for RangeMut<'a, T> {
    type Item = &'a mut T;

    #[inline]
    fn next(&mut self) -> Option<&'a mut T> {
        self.inner.next().map(|((), value)| value)
    }

    fn last(self) -> Option<&'a mut T> {
        self.inner.last().map(|((), value)| value)
    }
}

impl<T> DoubleEndedIterator for RangeMut<'_, T> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.next_back().map(|((), value)| value)
    }
}

impl<T> FusedIterator for RangeMut<'_, T> {}

/// An owning iterator over the items of a `BTree` in ascending order.
///
/// This `struct` is created by the [`into_iter`] method on [`BTree`]
/// (provided by the [`IntoIterator`] trait). See its documentation for more.
///
/// [`into_iter`]: BTree#method.into_iter
#[must_use = "iterators are lazy and do nothing unless consumed"]
pub struct IntoIter<T> {
    inner: IntoValues<(), T>,
}

impl<T> Default for IntoIter<T> {
    fn default() -> Self {
        Self { inner: IntoValues::default() }
    }
}

// Like `IterMut`, this doesn't print the remaining elements. It's risky without
// a discernible benefit.
impl<T> fmt::Debug for IntoIter<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntoIter")
            .field("len", &self.len())
            .finish_non_exhaustive()
    }
}

impl<T> Iterator for IntoIter<T> {
    type Item = T;

    #[inline]
    fn next(&mut self) -> Option<T> {
        self.inner.next()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }

    fn last(self) -> Option<T> {
        self.inner.last()
    }
}

impl<T> DoubleEndedIterator for IntoIter<T> {
    #[inline]
    fn next_back(&mut self) -> Option<T> {
        self.inner.next_back()
    }
}

impl<T> ExactSizeIterator for IntoIter<T> {
    #[inline]
    fn len(&self) -> usize {
        self.inner.len()
    }
}

impl<T> FusedIterator for IntoIter<T> {}
