//! A fork of std's BTreeMap (Rust 1.100.1, commit 20ddd0171) that iddqd uses to
//! search with external comparators.

#![no_std]
// The vendored code is from std -- we keep std's lint state until later
// commits fix some of these things.
#![allow(
    clippy::all,
    clippy::undocumented_unsafe_blocks,
    rustdoc::broken_intra_doc_links,
    rustdoc::private_intra_doc_links
)]

#[cfg_attr(test, macro_use)]
extern crate alloc as real_alloc;
#[cfg(test)]
extern crate std;

mod btree;
#[cfg(test)]
mod testing;

pub use btree::map::tree::{
    BTree, Entry, IntoIter, Iter, IterMut, OccupiedEntry, VacantEntry,
};

// The modules below stand in for the paths std's B-tree uses inside liballoc
// (`crate::alloc`, `crate::boxed`, and so on), so the vendored files need
// as few edits as possible.

mod alloc {
    pub(crate) use allocator_api2::alloc::{Allocator, Global, Layout};

    // std's AllocatorClone is unstable. This crate only ever uses Global,
    // so the trait is sealed to it.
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
