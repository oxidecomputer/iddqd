//! An ordered map where the keys are part of the values, based on a B-Tree.
//!
//! For more information, see [`IdOrdMap`].

mod cmp_key;
#[cfg(feature = "daft")]
mod daft_impls;
mod entry;
pub(crate) mod imp;
mod iter;
#[cfg(feature = "proptest")]
mod proptest_impls;
mod ref_mut;
#[cfg(feature = "schemars08")]
mod schemars_impls;
#[cfg(feature = "serde")]
mod serde_impls;
mod tables;
pub(crate) mod trait_defs;

pub use cmp_key::CmpKey;
#[cfg(feature = "daft")]
pub use daft_impls::Diff;
pub use entry::{Entry, OccupiedEntry, VacantEntry};
pub use imp::IdOrdMap;
pub use iter::{ChunkBy, ChunkByKey, IntoIter, Iter, IterMut, Range, RangeMut};
#[cfg(feature = "proptest")]
pub use proptest_impls::{IdOrdMapStrategy, IdOrdMapValueTree, prop_strategy};
pub use ref_mut::RefMut;
#[cfg(feature = "serde")]
pub use serde_impls::{IdOrdMapAsMap, IdOrdMapAsSeq};
pub use trait_defs::IdOrdItem;
