//! A low-level ordered set with support for external comparators.
//!
//! This is a fork of std's [`BTreeMap`] (Rust 1.100.1, commit 20ddd0171) that
//! allows for comparisons to be performed using a passed-in comparator
//! function, as opposed to using the [`Ord`] trait. This is similar to:
//!
//! * [`slice::binary_search_by`], which accepts an external comparator
//!   function.
//! * hashbrown's [`HashTable`], which allows for the use of a passed-in hash
//!   function.
//!
//! # Motivation
//!
//! The standard library's [`BTreeMap`] (respectively, [`BTreeSet`]) require
//! that the key (resp., item) type implement [`Ord`]. This is suitable for many
//! cases, but doesn't work where the comparison requires data not stored on the
//! key type. The [`iddqd`] crate is one such use case, since its maps store
//! data externally from the key type.
//!
//! Using [`BTree`] correctly requires a certain degree of care, similar to
//! using [`HashTable`]. In particular, consistent comparators should be used
//! for all operations on the tree. If you make a mistake, the tree will behave
//! incorrectly; see the documentation on [`BTree`] for more details.
//!
//! # Examples
//!
//! ```
//! use iddqd_btree::{BTree, Entry};
//!
//! let mut tree: BTree<&str> = BTree::new();
//!
//! // There is no `insert` method. To insert an element, use `entry`, then
//! // `insert` if vacant.
//! for name in ["cherry", "apple", "banana"] {
//!     match tree.entry(|stored| stored.cmp(&name)) {
//!         Entry::Vacant(entry) => {
//!             entry.insert(name);
//!         }
//!         Entry::Occupied(_) => panic!("{name} is already in the tree"),
//!     }
//! }
//!
//! // Iteration follows the order defined by the comparator.
//! assert_eq!(
//!     tree.iter().collect::<Vec<_>>(),
//!     [&"apple", &"banana", &"cherry"]
//! );
//!
//! assert_eq!(tree.find(|stored| stored.cmp(&"banana")), Some(&"banana"));
//! assert_eq!(tree.find(|stored| stored.cmp(&"durian")), None);
//! ```
//!
//! An example showing a comparator that refers to external data. Here, the tree
//! holds indexes into a separate array. (This is roughly how [`iddqd`] uses
//! `BTree`.)
//!
//! ```
//! use iddqd_btree::{BTree, Entry};
//!
//! let names = ["cherry", "apple", "banana"];
//!
//! let mut by_name: BTree<usize> = BTree::new();
//! for index in 0..names.len() {
//!     let entry = by_name.entry(|&stored| names[stored].cmp(names[index]));
//!     if let Entry::Vacant(entry) = entry {
//!         entry.insert(index);
//!     }
//! }
//!
//! assert_eq!(by_name.iter().collect::<Vec<_>>(), [&1, &2, &0]);
//! assert_eq!(by_name.find(|&stored| names[stored].cmp("banana")), Some(&2));
//! ```
//!
//! # Unsafe code
//!
//! Like std's [`BTreeMap`], [`BTree`] uses a large amount of unsafe code
//! internally. This code is ported wholesale from `std`. There are large chunks
//! of code removed compared to `std`. Most unsafe code in `iddqd-btree` is
//! inherited from `std`, and new unsafe blocks have been carefully documented
//! and architected to fit into the (excellent!) idioms of existing `std` code.
//! [`BTreeMap`]'s existing use of unsafe is not fully documented with `SAFETY`
//! comments, though it has received a great deal of scrutiny (including more
//! recently with LLM-driven review).
//!
//! While doing this work, we found one example of unsoundness in std's
//! [`BTreeMap`]. See [rust-lang/rust#167157]. `iddqd-btree` removes this code
//! so is not susceptible to this unsoundness.
//!
//! # Testing and verification
//!
//! `iddqd-btree` is independently validated through many of [the same means] as
//! `iddqd`:
//!
//! * Unit tests
//! * Model-based tests (stateful property-based tests) using [`BTreeSet`] as
//!   the oracle
//! * Property-based tests for panic safety
//! * Miri tests for unsafe code, checked against both Stacked and Tree Borrows
//! * Compile-fail UI tests to ensure invalid patterns are rejected by the borrow
//!   checker
//! * Bounded formal verification for core invariants and UB using [Soteria]
//! * LLM-driven adversarial review, via Google's [unsafe code review skill];
//!   neither Claude Mythos 5.2 nor GPT-6 Sol found any unsoundness
//!
//! Transitively, through the corresponding tests in `iddqd`, the following are
//! also validated:
//!
//! * Unit and property-based tests for several different kinds of pathological
//!   `Ord` implementations
//!
//! Pathological user implementations written in safe Rust might corrupt
//! internal [`BTree`] state and result in panics, but should never cause UB.
//!
//! For more information on our validation philosophy, see [this Oxide blog entry].
//!
//! [`BTreeMap`]: real_alloc::collections::BTreeMap
//! [`BTreeSet`]: real_alloc::collections::BTreeSet
//! [`slice::binary_search_by`]: slice::binary_search_by
//! [`HashTable`]: https://docs.rs/hashbrown/latest/hashbrown/struct.HashTable.html
//! [`Ord`]: core::cmp::Ord
//! [`iddqd`]: https://docs.rs/iddqd
//! [rust-lang/rust#167157]: https://github.com/rust-lang/rust/issues/167157
//! [the same means]: https://docs.rs/iddqd/latest/iddqd/#testing-and-verification
//! [Soteria]: https://github.com/giltho/soteria
//! [this Oxide blog entry]: https://oxide.computer/blog/iddqd-unsafe#validating-iddqd
//! [unsafe code review skill]: https://github.com/google/rust-skills

#![no_std]
// The handle types in the vendored code are deeply nested by design
// (`Handle<NodeRef<BorrowType, K, V, NodeType>, HandleType>`), and std writes
// them out in full. Aliases for them would make the code harder to compare with
// std's.
#![expect(clippy::type_complexity)]

#[cfg_attr(test, macro_use)]
extern crate alloc as real_alloc;
#[cfg(test)]
extern crate std;

mod btree;
#[cfg(test)]
mod testing;

pub use btree::map::tree::{
    BTree, Entry, IntoIter, Iter, IterMut, OccupiedEntries,
    OccupiedEntriesError, OccupiedEntry, Range, RangeMut, VacantEntry,
};

// The modules below stand in for the paths std's B-tree uses inside liballoc
// (`crate::alloc`, `crate::boxed`, and so on), so the vendored files need
// as few edits as possible.

mod alloc {
    pub(crate) use allocator_api2::alloc::{Allocator, Global, Layout};

    // std's AllocatorClone is unstable. This crate only ever uses Global,
    // so the trait is sealed to it.
    //
    /// # Safety
    ///
    /// A clone of the allocator must behave like the original, i.e., memory
    /// allocated through one can be grown, shrunk and freed through the other.
    pub(crate) unsafe trait AllocatorClone:
        Allocator + Clone
    {
    }

    // SAFETY: Global is stateless, so a clone behaves like the original allocator.
    unsafe impl AllocatorClone for Global {}
}

mod boxed {
    pub(crate) use allocator_api2::boxed::Box;
}

mod abort {
    // core doesn't have a stable abort, so simulate it by panicking out of an
    // `extern "C"` function.
    pub(crate) fn abort() -> ! {
        extern "C" fn panic_in_nounwind_abi() -> ! {
            panic!("iddqd-btree: aborting");
        }

        panic_in_nounwind_abi()
    }

    /// Aborts the process if it is dropped.
    ///
    /// Create one before a section that must abort on unwind, and pass it to
    /// `mem::forget` once the section is over.
    pub(crate) struct AbortOnDrop;

    impl Drop for AbortOnDrop {
        fn drop(&mut self) {
            abort()
        }
    }
}
