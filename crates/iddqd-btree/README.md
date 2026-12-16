<!-- cargo-sync-rdme title [[ -->
# iddqd-btree
<!-- cargo-sync-rdme ]] -->
<!-- cargo-sync-rdme badge [[ -->
![License: MIT OR Apache-2.0](https://img.shields.io/crates/l/iddqd-btree.svg?)
[![crates.io](https://img.shields.io/crates/v/iddqd-btree.svg?logo=rust)](https://crates.io/crates/iddqd-btree)
[![docs.rs](https://img.shields.io/docsrs/iddqd-btree.svg?logo=docs.rs)](https://docs.rs/iddqd-btree)
[![Rust: ^1.89.0](https://img.shields.io/badge/rust-%5E1.89.0-93450a.svg?logo=rust)](https://doc.rust-lang.org/cargo/reference/manifest.html#the-rust-version-field)
<!-- cargo-sync-rdme ]] -->
<!-- cargo-sync-rdme rustdoc [[ -->
A low-level ordered set with support for external comparators.

This is a fork of std’s [`BTreeMap`] (Rust 1.100.1, commit 20ddd0171) that
allows for comparisons to be performed using a passed-in comparator
function, as opposed to using the [`Ord`] trait. This is similar to:

* [`slice::binary_search_by`], which accepts an external comparator
  function.
* hashbrown’s [`HashTable`], which allows for the use of a passed-in hash
  function.

## Motivation

The standard library’s [`BTreeMap`] (respectively, [`BTreeSet`]) require
that the key (resp., item) type implement [`Ord`]. This is suitable for many
cases, but doesn’t work where the comparison requires data not stored on the
key type. The [`iddqd`] crate is one such use case, since its maps store
data externally from the key type.

Using [`BTree`] correctly requires a certain degree of care, similar to
using [`HashTable`]. In particular, consistent comparators should be used
for all operations on the tree. If you make a mistake, the tree will behave
incorrectly; see the documentation on [`BTree`] for more details.

## Examples

````rust
use iddqd_btree::{BTree, Entry};

let mut tree: BTree<&str> = BTree::new();

// There is no `insert` method. To insert an element, use `entry`, then
// `insert` if vacant.
for name in ["cherry", "apple", "banana"] {
    match tree.entry(|stored| stored.cmp(&name)) {
        Entry::Vacant(entry) => {
            entry.insert(name);
        }
        Entry::Occupied(_) => panic!("{name} is already in the tree"),
    }
}

// Iteration follows the order defined by the comparator.
assert_eq!(
    tree.iter().collect::<Vec<_>>(),
    [&"apple", &"banana", &"cherry"]
);

assert_eq!(tree.find(|stored| stored.cmp(&"banana")), Some(&"banana"));
assert_eq!(tree.find(|stored| stored.cmp(&"durian")), None);
````

An example showing a comparator that refers to external data. Here, the tree
holds indexes into a separate array. (This is roughly how [`iddqd`] uses
`BTree`.)

````rust
use iddqd_btree::{BTree, Entry};

let names = ["cherry", "apple", "banana"];

let mut by_name: BTree<usize> = BTree::new();
for index in 0..names.len() {
    let entry = by_name.entry(|&stored| names[stored].cmp(names[index]));
    if let Entry::Vacant(entry) = entry {
        entry.insert(index);
    }
}

assert_eq!(by_name.iter().collect::<Vec<_>>(), [&1, &2, &0]);
assert_eq!(by_name.find(|&stored| names[stored].cmp("banana")), Some(&2));
````

## Unsafe code

Like std’s [`BTreeMap`], [`BTree`] uses a large amount of unsafe code
internally. This code is ported wholesale from `std`. There are large chunks
of code removed compared to `std`. Most unsafe code in `iddqd-btree` is
inherited from `std`, and new unsafe blocks have been carefully documented
and architected to fit into the (excellent!) idioms of existing `std` code.
[`BTreeMap`]’s existing use of unsafe is not fully documented with `SAFETY`
comments, though it has received a great deal of scrutiny (including more
recently with LLM-driven review).

While doing this work, we found one example of unsoundness in std’s
[`BTreeMap`]. See [rust-lang/rust#167157]. `iddqd-btree` removes this code
so is not susceptible to this unsoundness.

## Testing and verification

`iddqd-btree` is independently validated through many of [the same means] as
`iddqd`:

* Unit tests
* Model-based tests (stateful property-based tests) using [`BTreeSet`] as
  the oracle
* Property-based tests for panic safety
* Miri tests for unsafe code, checked against both Stacked and Tree Borrows
* Compile-fail UI tests to ensure invalid patterns are rejected by the borrow
  checker
* Bounded formal verification for core invariants and UB using [Soteria]
* LLM-driven adversarial review, via Google’s [unsafe code review skill];
  neither Claude Mythos 5.2 nor GPT-6 Sol found any unsoundness

Transitively, through the corresponding tests in `iddqd`, the following are
also validated:

* Unit and property-based tests for several different kinds of pathological
  `Ord` implementations

Pathological user implementations written in safe Rust might corrupt
internal [`BTree`] state and result in panics, but should never cause UB.

For more information on our validation philosophy, see [this Oxide blog entry].

[`BTreeMap`]: https://doc.rust-lang.org/stable/alloc/collections/btree/map/struct.BTreeMap.html "struct alloc::collections::btree::map::BTreeMap"
[`Ord`]: https://doc.rust-lang.org/stable/core/cmp/trait.Ord.html "trait core::cmp::Ord"
[`slice::binary_search_by`]: https://doc.rust-lang.org/stable/core/primitive.slice.html#method.binary_search_by "method core::slice::binary_search_by"
[`HashTable`]: https://docs.rs/hashbrown/latest/hashbrown/struct.HashTable.html
[`BTreeSet`]: https://doc.rust-lang.org/stable/alloc/collections/btree/set/struct.BTreeSet.html "struct alloc::collections::btree::set::BTreeSet"
[`iddqd`]: https://docs.rs/iddqd
[`BTree`]: https://docs.rs/iddqd-btree/0.1.1/iddqd_btree/btree/map/tree/struct.BTree.html "struct iddqd_btree::btree::map::tree::BTree"
[rust-lang/rust#167157]: https://github.com/rust-lang/rust/issues/167157
[the same means]: https://docs.rs/iddqd/latest/iddqd/#testing-and-verification
[Soteria]: https://github.com/giltho/soteria
[unsafe code review skill]: https://github.com/google/rust-skills
[this Oxide blog entry]: https://oxide.computer/blog/iddqd-unsafe#validating-iddqd
<!-- cargo-sync-rdme ]] -->

## License

This project is available under the terms of either the [Apache 2.0 license](LICENSE-APACHE) or the [MIT
license](LICENSE-MIT).

Portions adapted from [The Rust Programming Language](https://github.com/rust-lang/rust) and used under the MIT and Apache 2.0 licenses. The Rust Programming Language is (c) The Rust Project Contributors.
