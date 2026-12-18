use crate::{
    TriHashItem,
    internal::{ValidateCompact, ValidationError},
    support::{
        alloc::{Allocator, Global, global_alloc},
        hash_table::MapHashTable,
        item_set::ItemSet,
        map_hash::MapHash,
    },
};
use core::hash::BuildHasher;

#[derive(Clone, Debug, Default)]
pub(super) struct TriHashMapTables<S, A: Allocator> {
    pub(super) state: S,
    pub(super) k1_to_item: MapHashTable<A>,
    pub(super) k2_to_item: MapHashTable<A>,
    pub(super) k3_to_item: MapHashTable<A>,
}

impl<S: BuildHasher> TriHashMapTables<S, Global> {
    pub(super) const fn with_hasher(hasher: S) -> Self {
        Self {
            state: hasher,
            k1_to_item: MapHashTable::new_in(global_alloc()),
            k2_to_item: MapHashTable::new_in(global_alloc()),
            k3_to_item: MapHashTable::new_in(global_alloc()),
        }
    }
}

impl<S: BuildHasher, A: Clone + Allocator> TriHashMapTables<S, A> {
    pub(super) fn with_capacity_and_hasher_in(
        capacity: usize,
        hasher: S,
        alloc: A,
    ) -> Self {
        Self {
            state: hasher,
            k1_to_item: MapHashTable::with_capacity_in(capacity, alloc.clone()),
            k2_to_item: MapHashTable::with_capacity_in(capacity, alloc.clone()),
            k3_to_item: MapHashTable::with_capacity_in(capacity, alloc),
        }
    }
}

impl<S: Clone + BuildHasher, A: Allocator> TriHashMapTables<S, A> {
    #[cfg(feature = "daft")]
    pub(super) fn hasher(&self) -> &S {
        &self.state
    }

    pub(super) fn validate<T>(
        &self,
        items: &ItemSet<T, A>,
        compactness: ValidateCompact,
    ) -> Result<(), ValidationError> {
        // Each table must hold exactly the occupied slots of the item set.
        self.k1_to_item.validate(items, compactness).map_err(|error| {
            ValidationError::Table { name: "k1_to_table", error }
        })?;
        self.k2_to_item.validate(items, compactness).map_err(|error| {
            ValidationError::Table { name: "k2_to_table", error }
        })?;
        self.k3_to_item.validate(items, compactness).map_err(|error| {
            ValidationError::Table { name: "k3_to_table", error }
        })?;

        Ok(())
    }

    pub(super) fn make_hashes<T: TriHashItem>(&self, item: &T) -> [MapHash; 3] {
        let k1 = item.key1();
        let k2 = item.key2();
        let k3 = item.key3();

        self.make_hashes_for_keys::<T>(&k1, &k2, &k3)
    }

    pub(super) fn make_hashes_for_keys<T: TriHashItem>(
        &self,
        key1: &T::K1<'_>,
        key2: &T::K2<'_>,
        key3: &T::K3<'_>,
    ) -> [MapHash; 3] {
        [
            self.k1_to_item.compute_hash(&self.state, key1),
            self.k2_to_item.compute_hash(&self.state, key2),
            self.k3_to_item.compute_hash(&self.state, key3),
        ]
    }
}
