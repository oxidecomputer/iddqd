use super::{IdOrdItem, IdOrdMap, RefMut};
use crate::support::{ItemIndex, btree_table::HASH_STATE, map_hash::MapHash};
use core::fmt;

/// An implementation of the Entry API for [`IdOrdMap`].
pub enum Entry<'a, T: IdOrdItem> {
    /// A vacant entry.
    Vacant(VacantEntry<'a, T>),
    /// An occupied entry.
    Occupied(OccupiedEntry<'a, T>),
}

impl<'a, T: IdOrdItem> fmt::Debug for Entry<'a, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Entry::Vacant(entry) => {
                f.debug_tuple("Vacant").field(entry).finish()
            }
            Entry::Occupied(entry) => {
                f.debug_tuple("Occupied").field(entry).finish()
            }
        }
    }
}

impl<'a, T: IdOrdItem> Entry<'a, T> {
    /// Ensures a value is in the entry by inserting the default if empty, and
    /// returns a shared reference to the value in the entry.
    ///
    /// # Panics
    ///
    /// Panics if the entry is vacant, and the value's key isn't the key passed
    /// into [`IdOrdMap::entry`]. This is detected in two different ways: by
    /// hashing the keys, and (if the hashes match) seeing if the key is already
    /// present in the map.
    #[inline]
    pub fn or_insert_ref(self, default: T) -> &'a T {
        match self {
            Entry::Occupied(entry) => entry.into_ref(),
            Entry::Vacant(entry) => entry.insert_ref(default),
        }
    }

    /// Ensures a value is in the entry by inserting the default if empty, and
    /// returns a mutable reference to the value in the entry.
    ///
    /// # Panics
    ///
    /// Panics if the entry is vacant, and the value's key isn't the key passed
    /// into [`IdOrdMap::entry`]. This is detected in two different ways: by
    /// hashing the keys, and (if the hashes match) seeing if the key is already
    /// present in the map.
    #[inline]
    pub fn or_insert(self, default: T) -> RefMut<'a, T> {
        match self {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(default),
        }
    }

    /// Ensures a value is in the entry by inserting the result of the default
    /// function if empty, and returns a shared reference to the value in the
    /// entry.
    ///
    /// # Panics
    ///
    /// Panics if the entry is vacant, and the value's key isn't the key passed
    /// into [`IdOrdMap::entry`]. This is detected in two different ways: by
    /// hashing the keys, and (if the hashes match) seeing if the key is already
    /// present in the map.
    #[inline]
    pub fn or_insert_with_ref<F: FnOnce() -> T>(self, default: F) -> &'a T {
        match self {
            Entry::Occupied(entry) => entry.into_ref(),
            Entry::Vacant(entry) => entry.insert_ref(default()),
        }
    }

    /// Ensures a value is in the entry by inserting the result of the default
    /// function if empty, and returns a mutable reference to the value in the
    /// entry.
    ///
    /// # Panics
    ///
    /// Panics if the entry is vacant, and the value's key isn't the key passed
    /// into [`IdOrdMap::entry`]. This is detected in two different ways: by
    /// hashing the keys, and (if the hashes match) seeing if the key is already
    /// present in the map.
    #[inline]
    pub fn or_insert_with<F: FnOnce() -> T>(self, default: F) -> RefMut<'a, T> {
        match self {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(default()),
        }
    }

    /// Provides in-place mutable access to an occupied entry before any
    /// potential inserts into the map.
    ///
    /// # Panics
    ///
    /// Panics if `f` changes the item's key, as detected by the `RefMut`.
    #[inline]
    pub fn and_modify<F>(self, f: F) -> Self
    where
        F: FnOnce(RefMut<'_, T>),
    {
        match self {
            Entry::Occupied(entry) => {
                {
                    let map = &mut *entry.map;
                    let item =
                        map.items.get_mut(entry.index).expect("index is valid");
                    let hash = map.tables.make_hash(&*item);
                    f(RefMut::new(hash, item));
                }
                Entry::Occupied(entry)
            }
            Entry::Vacant(entry) => Entry::Vacant(entry),
        }
    }
}

/// A vacant entry.
pub struct VacantEntry<'a, T: IdOrdItem> {
    map: &'a mut IdOrdMap<T>,
    hash: MapHash,
}

impl<'a, T: IdOrdItem> fmt::Debug for VacantEntry<'a, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VacantEntry")
            .field("hash", &self.hash)
            .finish_non_exhaustive()
    }
}

impl<'a, T: IdOrdItem> VacantEntry<'a, T> {
    pub(super) fn new(map: &'a mut IdOrdMap<T>, hash: MapHash) -> Self {
        VacantEntry { map, hash }
    }

    /// Sets the entry to a new value, returning a shared reference to the
    /// value.
    ///
    /// # Panics
    ///
    /// Panics if the entry is vacant, and the value's key isn't the key passed
    /// into [`IdOrdMap::entry`]. This is detected in two different ways: by
    /// hashing the keys, and (if the hashes match) seeing if the key is already
    /// present in the map.
    pub fn insert_ref(self, value: T) -> &'a T {
        let map = self.map;
        if !self.hash.is_same_hash(&HASH_STATE, value.key()) {
            panic!("key hashes do not match");
        }
        let Ok(index) = map.insert_unique_impl(value) else {
            panic!("key already present in map");
        };
        map.get_by_index(index).expect("index is known to be valid")
    }

    /// Sets the entry to a new value, returning a mutable reference to the
    /// value.
    ///
    /// # Panics
    ///
    /// Panics if the entry is vacant, and the value's key isn't the key passed
    /// into [`IdOrdMap::entry`]. This is detected in two different ways: by
    /// hashing the keys, and (if the hashes match) seeing if the key is already
    /// present in the map.
    pub fn insert(self, value: T) -> RefMut<'a, T> {
        let map = self.map;
        if !self.hash.is_same_hash(&HASH_STATE, value.key()) {
            panic!("key hashes do not match");
        }
        // Build the `RefMut` from the hash checked above, rather than hashing
        // the key again after inserting. Hashing runs user code, and once the
        // item is in the map, a panic there would leave the map changed even
        // though `insert` panicked.
        let Ok(index) = map.insert_unique_impl(value) else {
            panic!("key already present in map");
        };
        RefMut::new(self.hash, &mut map.items[index])
    }

    /// Sets the value of the entry, and returns an `OccupiedEntry`.
    ///
    /// # Panics
    ///
    /// Panics if the entry is vacant, and the value's key isn't the key passed
    /// into [`IdOrdMap::entry`]. This is detected in two different ways: by
    /// hashing the keys, and (if the hashes match) seeing if the key is already
    /// present in the map.
    #[inline]
    pub fn insert_entry(self, value: T) -> OccupiedEntry<'a, T> {
        if !self.hash.is_same_hash(&HASH_STATE, value.key()) {
            panic!("key hashes do not match");
        }
        let Ok(index) = self.map.insert_unique_impl(value) else {
            panic!("key already present in map");
        };
        OccupiedEntry::new(self.map, index)
    }
}

/// A view into an occupied entry in an [`IdOrdMap`]. Part of the [`Entry`]
/// enum.
pub struct OccupiedEntry<'a, T: IdOrdItem> {
    map: &'a mut IdOrdMap<T>,
    // index is a valid index into the map's internal B-tree table.
    index: ItemIndex,
}

impl<'a, T: IdOrdItem> fmt::Debug for OccupiedEntry<'a, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OccupiedEntry")
            .field("index", &self.index)
            .finish_non_exhaustive()
    }
}

impl<'a, T: IdOrdItem> OccupiedEntry<'a, T> {
    pub(super) fn new(map: &'a mut IdOrdMap<T>, index: ItemIndex) -> Self {
        OccupiedEntry { map, index }
    }

    /// Gets a reference to the value.
    ///
    /// If you need a reference to `T` that may outlive the destruction of the
    /// `Entry` value, see [`into_ref`](Self::into_ref).
    pub fn get(&self) -> &T {
        self.map.get_by_index(self.index).expect("index is known to be valid")
    }

    /// Gets a mutable reference to the value.
    ///
    /// If you need a reference to `T` that may outlive the destruction of the
    /// `Entry` value, see [`into_mut`](Self::into_mut).
    pub fn get_mut(&mut self) -> RefMut<'_, T> {
        self.map
            .get_by_index_mut(self.index)
            .expect("index is known to be valid")
    }

    /// Converts self into a reference to the value.
    ///
    /// If you need multiple references to the `OccupiedEntry`, see
    /// [`get`](Self::get).
    pub fn into_ref(self) -> &'a T {
        self.map.get_by_index(self.index).expect("index is known to be valid")
    }

    /// Converts self into a mutable reference to the value.
    ///
    /// If you need multiple references to the `OccupiedEntry`, see
    /// [`get_mut`](Self::get_mut).
    pub fn into_mut(self) -> RefMut<'a, T> {
        self.map
            .get_by_index_mut(self.index)
            .expect("index is known to be valid")
    }

    /// Sets the entry to a new value, returning the old value.
    ///
    /// # Panics
    ///
    /// Panics if `value.key()` is different from the key of the entry.
    pub fn insert(&mut self, value: T) -> T {
        // Note that `replace_at_index` panics if the keys don't match.
        self.map.replace_at_index(self.index, value)
    }

    /// Takes ownership of the value from the map.
    pub fn remove(self) -> T {
        self.map
            .remove_by_index(self.index)
            .expect("index is known to be valid")
    }
}
