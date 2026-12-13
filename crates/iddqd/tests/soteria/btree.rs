//! Soteria proofs for `BTree`.
//!
//! These are built with `--cfg iddqd_btree_small_nodes`, so iddqd-btree's nodes
//! have up to 3 elements, not 11, and we only need a handful of elements to
//! exercise the split/merge/steal paths.

use crate::params::nondet_u8_below;
use core::cmp::Ordering;
use iddqd_btree::{BTree, Entry};

// With 3 elements per node and 13 elements inserted in ascending order, we get a
// tree three levels deep. (12 elements still fit in two levels.)
const LAWFUL_LEN: u32 = 13;

// 13 is the fewest elements that give a tree three levels deep, so that the
// range search descends through two internal nodes.
const SYMBOLIC_RANGE_LEN: u32 = 13;

// With 3 elements per node and 4 elements, we get a root with two leaves.
const LAWLESS_SEED_LEN: u32 = 4;

const LAWLESS_OPS: usize = 2;

/// Returns a fresh nondeterministic `Ordering` on every call.
///
/// A comparator built on this is not reflexive, not transitive, and not
/// consistent from one call to the next.
fn lawless() -> Ordering {
    let n: u8 = soteria::nondet_bytes();
    soteria::assume(n < 3);
    match n {
        0 => Ordering::Less,
        1 => Ordering::Equal,
        _ => Ordering::Greater,
    }
}

fn nondet_u32_below(n: u32) -> u32 {
    let k: u32 = soteria::nondet_bytes();
    soteria::assume(k < n);
    k
}

fn insert_lawful(tree: &mut BTree<u32>, value: u32) {
    match tree.entry(|stored| stored.cmp(&value)) {
        Entry::Vacant(entry) => {
            entry.insert(value);
        }
        Entry::Occupied(_) => {
            soteria::assert(false, "the value is not in the tree yet");
        }
    }
}

fn remove_lawful(tree: &mut BTree<u32>, value: u32) {
    match tree.entry(|stored| stored.cmp(&value)) {
        Entry::Vacant(_) => {
            soteria::assert(false, "the value is in the tree");
        }
        Entry::Occupied(entry) => {
            soteria::assert(
                entry.remove() == value,
                "remove returns the value that was found",
            );
        }
    }
}

fn seeded(len: u32) -> BTree<u32> {
    let mut tree = BTree::new();
    for value in 0..len {
        insert_lawful(&mut tree, value);
    }
    tree
}

/// Walks the whole tree to detect memory access or aliasing violations, and
/// verifies that the count is consistent.
fn check_len(tree: &BTree<u32>) {
    let mut count = 0;
    for _ in tree.iter() {
        count += 1;
    }
    soteria::assert(count == tree.len(), "iteration visits len elements");
}

/// With a lawful comparator and concrete values, a tree with a root over
/// several leaves behaves like an ordered set through inserts, lookups and
/// removals.
#[soteria::test]
fn lawful_multilevel_roundtrip() {
    let mut tree: BTree<u32> = BTree::new();
    for value in 0..LAWFUL_LEN {
        insert_lawful(&mut tree, value);
        check_len(&tree);
    }

    for value in 0..LAWFUL_LEN {
        soteria::assert(
            tree.find(|stored| stored.cmp(&value)) == Some(&value),
            "an inserted value is found",
        );
    }
    soteria::assert(
        tree.find(|stored| stored.cmp(&LAWFUL_LEN)).is_none(),
        "an absent value is not found",
    );
    soteria::assert(tree.first() == Some(&0), "first is the smallest");
    soteria::assert(
        tree.last() == Some(&(LAWFUL_LEN - 1)),
        "last is the largest",
    );

    let mut expected = 0;
    for value in tree.iter() {
        soteria::assert(*value == expected, "iteration is in order");
        expected += 1;
    }

    // 7 and 13 are coprime, so this visits every value once, in an order that
    // jumps around the tree.
    for step in 0..LAWFUL_LEN {
        remove_lawful(&mut tree, (step * 7 + 3) % LAWFUL_LEN);
        check_len(&tree);
    }
    soteria::assert(tree.is_empty(), "the tree is empty at the end");
}

/// Tests that the operations that visit or tear down a whole tree are sound on
/// a tree with a root over several leaves:
///
/// * `iter_mut`.
/// * `retain`.
/// * `clear`.
/// * A partly consumed `into_iter`.
/// * Dropping a populated tree.
#[soteria::test]
fn lawful_multilevel_teardown() {
    let mut tree = seeded(LAWFUL_LEN);
    for value in tree.iter_mut() {
        *value += 100;
    }
    soteria::assert(tree.first() == Some(&100), "iter_mut wrote through");

    tree.retain(|value| *value % 2 == 0);
    soteria::assert(
        tree.len() == (LAWFUL_LEN as usize).div_ceil(2),
        "retain kept the even values",
    );
    check_len(&tree);

    tree.clear();
    soteria::assert(tree.is_empty(), "clear empties the tree");

    let tree = seeded(LAWFUL_LEN);
    let mut iter = tree.into_iter();
    soteria::assert(iter.next() == Some(0), "into_iter starts at the front");
    soteria::assert(
        iter.next_back() == Some(LAWFUL_LEN - 1),
        "into_iter ends at the back",
    );
    drop(iter);

    drop(seeded(LAWFUL_LEN));
}

/// Tests that inserting a symbolic value into a tree with a root over several
/// leaves, then removing a symbolic value, is sound regardless of where the two
/// land.
#[soteria::test]
fn lawful_symbolic_insert_remove() {
    let mut tree: BTree<u32> = BTree::new();
    for value in 0..LAWFUL_LEN {
        insert_lawful(&mut tree, value * 2);
    }

    let inserted = nondet_u32_below(LAWFUL_LEN) * 2 + 1;
    insert_lawful(&mut tree, inserted);
    check_len(&tree);

    let removed = nondet_u32_below(LAWFUL_LEN) * 2;
    remove_lawful(&mut tree, removed);
    check_len(&tree);
    soteria::assert(
        tree.find(|stored| stored.cmp(&inserted)) == Some(&inserted),
        "the inserted value is still found",
    );
    soteria::assert(
        tree.find(|stored| stored.cmp(&removed)).is_none(),
        "the removed value is gone",
    );

    // Drop is slow under Soteria, and `lawful_multilevel_teardown` already
    // covers it.
    core::mem::forget(tree);
}

/// Tests that a tree with more than one level stays memory-safe through any
/// sequence of inserts and removals whose comparator returns arbitrary answers.
///
/// This is the multi-level counterpart of
/// `id_ord_map::lawless_operation_sequence`. We check that there's no UB, and
/// that the tree still has exactly `len` elements.
#[soteria::test]
fn lawless_sequence_multilevel() {
    let mut tree = seeded(LAWLESS_SEED_LEN);

    for step in 0..LAWLESS_OPS {
        let op: u8 = soteria::nondet_bytes();
        soteria::assume(op < 2);
        match (op, tree.entry(|_| lawless())) {
            (0, Entry::Vacant(entry)) => {
                entry.insert(100 + step as u32);
            }
            (_, Entry::Vacant(_)) => {}
            (_, Entry::Occupied(entry)) => {
                entry.remove();
            }
        }
        check_len(&tree);
    }

    // Drop is slow under Soteria, and `lawful_multilevel_teardown` already
    // covers it.
    core::mem::forget(tree);
}

// A range over the seeded tree has at most `LAWLESS_SEED_LEN` elements, so if
// we add 1 to it it'll always go past the end.
const RANGE_STEPS: usize = LAWLESS_SEED_LEN as usize + 1;

/// Establishes that `range` with a lawless comparator, driven from both ends in
/// any order, yields distinct elements of the tree in ascending order and then
/// stops.
#[soteria::test]
fn lawless_range_multilevel() {
    let tree = seeded(LAWLESS_SEED_LEN);
    let mut range = tree.range(|_| lawless());

    // Every element must be above everything yielded from the front so far and
    // below everything yielded from the back -- this makes the whole sequence
    // strictly ascending.
    let mut above: Option<u32> = None;
    let mut below: Option<u32> = None;
    let mut exhausted = false;
    for _ in 0..RANGE_STEPS {
        let from_back = nondet_u8_below(2) == 1;
        let next = if from_back { range.next_back() } else { range.next() };
        let Some(&value) = next else {
            exhausted = true;
            continue;
        };
        soteria::assert(!exhausted, "range stays exhausted");
        soteria::assert(value < LAWLESS_SEED_LEN, "range yields tree elements");
        if let Some(above) = above {
            soteria::assert(above < value, "range yields ascending elements");
        }
        if let Some(below) = below {
            soteria::assert(value < below, "range yields ascending elements");
        }
        if from_back {
            below = Some(value);
        } else {
            above = Some(value);
        }
    }
    soteria::assert(exhausted, "range ends");

    // Drop is slow under Soteria, and `lawful_multilevel_teardown` already
    // covers it.
    core::mem::forget(tree);
}

/// Establishes that `range_mut` with a lawless comparator, driven from both
/// ends in any order, never yields two mutable references to the same element.
#[soteria::test]
fn lawless_range_mut_multilevel() {
    let mut tree = seeded(LAWLESS_SEED_LEN);
    let mut range = tree.range_mut(|_| lawless());

    let mut yielded: [Option<&mut u32>; RANGE_STEPS] =
        [const { None }; RANGE_STEPS];
    let mut exhausted = false;
    for slot in &mut yielded {
        *slot = if nondet_u8_below(2) == 1 {
            range.next_back()
        } else {
            range.next()
        };
        let Some(value) = slot else {
            exhausted = true;
            continue;
        };
        // The tree holds 0..LAWLESS_SEED_LEN, and every yielded element is
        // written to straight away, so an element that's yielded twice has
        // already been written to.
        soteria::assert(
            **value < LAWLESS_SEED_LEN,
            "range_mut never yields the same element twice",
        );
        // Under Tree Borrows, a `&mut` that's been written through is
        // invalidated by any other access to its element, so this write lets
        // Soteria catch the iterator reading or writing an element it has
        // already handed out.
        **value += 50;
        soteria::assert(!exhausted, "range_mut stays exhausted");
    }
    soteria::assert(exhausted, "range_mut ends");

    // Writing through every reference again, after the iterator has finished,
    // checks that none of them was invalidated by a later step.
    for value in yielded.into_iter().flatten() {
        *value += 50;
    }

    // Drop is slow under Soteria, and `lawful_multilevel_teardown` already
    // covers it.
    core::mem::forget(tree);
}

/// Establishes that `range` with a lawful comparator over a symbolic range, on
/// a tree three levels deep, yields exactly the elements in that range.
#[soteria::test]
fn lawful_symbolic_range() {
    let tree = seeded(SYMBOLIC_RANGE_LEN);
    let start = nondet_u32_below(SYMBOLIC_RANGE_LEN + 1);
    let end = nondet_u32_below(SYMBOLIC_RANGE_LEN + 1);
    let range = tree.range(|value| {
        if *value < start {
            Ordering::Less
        } else if *value >= end {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });

    let mut expected = start;
    for value in range {
        soteria::assert(*value == expected, "range yields the range in order");
        expected += 1;
    }
    soteria::assert(
        expected == start.max(end),
        "range yields every element in the range",
    );

    // Drop is slow under Soteria, and `lawful_multilevel_teardown` already
    // covers it.
    core::mem::forget(tree);
}
