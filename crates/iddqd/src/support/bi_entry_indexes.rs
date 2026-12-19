use crate::support::ItemIndex;

#[derive(Clone, Copy, Debug)]
pub(crate) enum BiEntryIndexes {
    Unique(ItemIndex),
    NonUnique {
        // Invariant: at least one index is Some, and indexes are different from
        // each other.
        index1: Option<ItemIndex>,
        index2: Option<ItemIndex>,
    },
}

impl BiEntryIndexes {
    #[inline]
    pub(crate) fn is_unique(&self) -> bool {
        matches!(self, BiEntryIndexes::Unique(_))
    }

    #[inline]
    pub(crate) fn disjoint_keys(&self) -> BiDisjointKeys<'_> {
        match self {
            BiEntryIndexes::Unique(index) => BiDisjointKeys::Unique(*index),
            BiEntryIndexes::NonUnique {
                index1: Some(index1),
                index2: Some(index2),
            } => {
                debug_assert_ne!(
                    index1, index2,
                    "index1 and index2 shouldn't match"
                );
                BiDisjointKeys::Key12([index1, index2])
            }
            BiEntryIndexes::NonUnique { index1: Some(index), index2: None } => {
                BiDisjointKeys::Key1(*index)
            }
            BiEntryIndexes::NonUnique { index1: None, index2: Some(index) } => {
                BiDisjointKeys::Key2(*index)
            }
            BiEntryIndexes::NonUnique { index1: None, index2: None } => {
                unreachable!("At least one index must be Some")
            }
        }
    }
}

pub(crate) enum BiDisjointKeys<'a> {
    Unique(ItemIndex),
    Key1(ItemIndex),
    Key2(ItemIndex),
    Key12([&'a ItemIndex; 2]),
}
