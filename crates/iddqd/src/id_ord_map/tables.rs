use super::IdOrdItem;
use crate::{
    internal::{ValidateCompact, ValidationError},
    support::{
        alloc::Global, btree_table::MapBTreeTable, item_set::ItemSet,
        map_hash::MapHash,
    },
};

#[derive(Clone, Debug, Default)]
pub(super) struct IdOrdMapTables {
    pub(super) key_to_item: MapBTreeTable,
}

impl IdOrdMapTables {
    pub(super) const fn new() -> Self {
        Self { key_to_item: MapBTreeTable::new() }
    }

    #[doc(hidden)]
    pub(super) fn validate<T>(
        &self,
        items: &ItemSet<T, Global>,
        compactness: ValidateCompact,
    ) -> Result<(), ValidationError> {
        self.key_to_item.validate(items, compactness).map_err(|error| {
            ValidationError::Table { name: "key_to_item", error }
        })?;

        Ok(())
    }

    pub(super) fn make_hash<T: IdOrdItem>(&self, item: &T) -> MapHash {
        MapBTreeTable::compute_hash(item.key())
    }
}
