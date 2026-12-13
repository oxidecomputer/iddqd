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
// AllocatorClone is crate-private and only Global implements it, so users can't
// pass their own allocator. That's deliberate, since std's B-tree isn't sound
// with an allocator that unwinds.
//
// TODO: Stabilized allocators can't unwind either -- we should clean this up
// when we port to them.
#![allow(private_bounds, private_interfaces)]

#[cfg_attr(test, macro_use)]
extern crate alloc as real_alloc;
#[cfg(test)]
extern crate std;

// Some vendored functions were only used by BTreeSet, which isn't vendored.
// We're going to clean this up.
#[allow(dead_code)]
mod btree;
// struct_with_counted_drop is only used by BTreeSet's tests, which aren't
// vendored. Again, we're going to clean this up.
#[cfg(test)]
#[allow(unused)]
mod testing;

pub mod btree_map {
    pub use crate::btree::map::*;
}

pub use btree::map::tree::{
    BTree, Entry, IntoIter, Iter, IterMut, OccupiedEntry, VacantEntry,
};
pub use btree_map::BTreeMap;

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

mod vec {
    pub(crate) use real_alloc::vec::Vec;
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

#[cfg(test)]
mod rc {
    pub(crate) use real_alloc::rc::Rc;
}

#[cfg(test)]
mod string {
    pub(crate) use real_alloc::string::{String, ToString};
}

#[cfg(test)]
mod fmt {
    pub(crate) use core::fmt::*;
}
