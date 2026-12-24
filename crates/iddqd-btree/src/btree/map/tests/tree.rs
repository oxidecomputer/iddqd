use super::*;
use crate::{
    BTree, Entry, OccupiedEntries, OccupiedEntriesError, Range, RangeMut,
    btree::remove::REMOVE_KVS_LIMIT,
    testing::crash_test::{CrashTestDummy, Panic},
};
use hegel::{TestCase, generators as gs};
use iddqd_test_base::iter::collect_exact_size;
use std::{
    boxed::Box,
    cell::Cell,
    collections::BTreeSet as NaiveSet,
    iter,
    ops::{Bound, RangeBounds},
    panic::{AssertUnwindSafe, UnwindSafe, catch_unwind},
    string::String,
};

fn insert<T: Ord>(tree: &mut BTree<T>, value: T) -> bool {
    match tree.entry(|stored| stored.cmp(&value)) {
        Entry::Occupied(_) => false,
        Entry::Vacant(entry) => {
            entry.insert(value);
            true
        }
    }
}

fn remove<T: Ord>(tree: &mut BTree<T>, value: &T) -> Option<T> {
    match tree.entry(|stored| stored.cmp(value)) {
        Entry::Occupied(entry) => Some(entry.remove()),
        Entry::Vacant(_) => None,
    }
}

fn check<T: Ord + Debug>(tree: &BTree<T>) {
    tree.map.check_invariants();
    let elements: Vec<&T> = tree.iter().collect();
    for pair in elements.windows(2) {
        assert!(
            pair[0] < pair[1],
            "elements are in strictly ascending order: {:?} < {:?}",
            pair[0],
            pair[1],
        );
    }
}

fn naive_occupied_entries<const N: usize>(
    values: &[u32; N],
    naive: &NaiveSet<u32>,
) -> Result<[u32; N], OccupiedEntriesError> {
    if let Some(search) = values.iter().position(|value| !naive.contains(value))
    {
        return Err(OccupiedEntriesError::NotFound { search });
    }
    for second in 0..N {
        if let Some(first) =
            values[..second].iter().position(|value| *value == values[second])
        {
            return Err(OccupiedEntriesError::Overlapping { first, second });
        }
    }
    Ok(*values)
}

// Tests our value of MIN_INSERTS_HEIGHT_2. Failure may mean you just need to
// adapt that value to match a change in node::CAPACITY or the choices made
// during insertion, otherwise other test cases may fail or be less useful.
#[test]
fn levels() {
    let mut tree = BTree::new();
    check(&tree);
    assert_eq!(tree.map.height(), None);
    assert_eq!(tree.len(), 0);

    insert(&mut tree, 0);
    while tree.map.height() == Some(0) {
        let last = *tree.last().unwrap();
        insert(&mut tree, last + 1);
    }
    check(&tree);
    // Structure, for the usual `B` of 6:
    // - 1 element in internal root node with 2 children
    // - 6 elements in left leaf child
    // - 5 elements in right leaf child
    assert_eq!(tree.map.height(), Some(1));
    assert_eq!(tree.len(), MIN_INSERTS_HEIGHT_1);

    while tree.map.height() == Some(1) {
        let last = *tree.last().unwrap();
        insert(&mut tree, last + 1);
    }
    check(&tree);
    // Structure, for the usual `B` of 6:
    // - 1 element in internal root node with 2 children
    // - 6 elements in left internal child with 7 grandchildren
    // - 42 elements in left child's 7 grandchildren with 6 elements each
    // - 5 elements in right internal child with 6 grandchildren
    // - 30 elements in right child's 5 first grandchildren with 6 elements each
    // - 5 elements in right child's last grandchild
    assert_eq!(tree.map.height(), Some(2));
    assert_eq!(tree.len(), MIN_INSERTS_HEIGHT_2);
}

/// This is std's `test_basic_large`, ported to `BTree`.
///
/// The state machine below covers the same operations, but Miri is too slow to
/// run it.
#[test]
fn basic_large() {
    let mut tree = BTree::new();
    // Miri is too slow
    let size = if cfg!(miri) { MIN_INSERTS_HEIGHT_2 } else { 10000 };
    let size = size + (size % 2); // round up to even number
    assert_eq!(tree.len(), 0);

    for i in 0..size {
        assert!(insert(&mut tree, i));
        assert_eq!(tree.len(), i + 1);
    }
    check(&tree);

    assert_eq!(tree.first(), Some(&0));
    assert_eq!(tree.last(), Some(&(size - 1)));

    for i in 0..size {
        assert_eq!(tree.find(|stored| stored.cmp(&i)), Some(&i));
    }

    for i in size..size * 2 {
        assert_eq!(tree.find(|stored| stored.cmp(&i)), None);
    }

    for i in 0..size {
        assert!(!insert(&mut tree, i));
        assert_eq!(tree.len(), size);
    }

    let cloned = tree.clone();
    check(&cloned);
    let mut into_iter = cloned.into_iter();
    for i in 0..size / 2 {
        assert_eq!(into_iter.next(), Some(i));
        assert_eq!(into_iter.next_back(), Some(size - 1 - i));
    }
    assert_eq!(into_iter.next(), None);

    let mut partly_consumed = tree.clone().into_iter();
    assert_eq!(partly_consumed.next(), Some(0));
    assert_eq!(partly_consumed.next_back(), Some(size - 1));
    drop(partly_consumed);

    for i in 0..size / 2 {
        assert_eq!(remove(&mut tree, &(i * 2)), Some(i * 2));
        assert_eq!(tree.len(), size - i - 1);
    }
    check(&tree);

    for i in 0..size / 2 {
        assert_eq!(tree.find(|stored| stored.cmp(&(2 * i))), None);
        assert_eq!(
            tree.find(|stored| stored.cmp(&(2 * i + 1))),
            Some(&(2 * i + 1))
        );
    }

    for i in 0..size / 2 {
        assert_eq!(remove(&mut tree, &(2 * i)), None);
        assert_eq!(remove(&mut tree, &(2 * i + 1)), Some(2 * i + 1));
        assert_eq!(tree.len(), size / 2 - i - 1);
    }
    check(&tree);
}

/// Tests that:
///
/// * `find`'s comparator is a `FnMut(&'a T)`, not just a `FnMut(&T)` (i.e. that the
///   provided values can be stashed in the environment.)
/// * This passes under Miri.
#[test]
fn find_comparator_refs_outlive_call() {
    let mut tree = BTree::new();
    for value in 0..MIN_INSERTS_HEIGHT_2 {
        insert(&mut tree, value);
    }
    let target = MIN_INSERTS_HEIGHT_2 / 2;
    let mut compared: Vec<&usize> = Vec::new();
    let found = tree.find(|stored| {
        compared.push(stored);
        stored.cmp(&target)
    });
    assert_eq!(found, Some(&target));
    assert_eq!(compared.last(), Some(&&target), "the last comparison matched");
    for stored in compared {
        assert_eq!(
            tree.find(|other| other.cmp(stored)),
            Some(stored),
            "each compared element is in the tree"
        );
    }
}

// Checks that `new`, `len` and `is_empty` stay usable in const contexts.
//
// The tree is in a `static` because a value with a destructor can't be dropped
// in a const block.
static EMPTY: BTree<u32> = BTree::new();
const _: () = {
    const LEN: usize = EMPTY.len();
    assert!(LEN == 0);
    assert!(EMPTY.is_empty());
};

// Checks that a `BTree` is `UnwindSafe` if its elements are `UnwindSafe`,
// similar to `Vec`. (There is a mistake in std's `BTreeMap` where `K` and `V`
// were required to be `RefUnwindSafe`. We don't repeat that mistake here.)
//
// `Cell<u32>` is `UnwindSafe` but not `RefUnwindSafe`, so this fails to compile
// with the bounds std's `BTreeMap` uses.
const _: () = {
    const fn assert_unwind_safe<T: UnwindSafe>() {}
    assert_unwind_safe::<BTree<Cell<u32>>>();
};

// Checks that `OccupiedEntries` is `Send` and `Sync` when its elements are.
const _: () = {
    const fn assert_send<T: Send>() {}
    const fn assert_sync<T: Sync>() {}
    assert_send::<OccupiedEntries<'static, u32, 2>>();
    assert_sync::<OccupiedEntries<'static, u32, 2>>();
};

// Tests (under Miri) that there are no overlapping mutable references (or
// shared + mutable references) to the same memory.
#[test]
fn iter_mut_refs_coexist() {
    let mut tree = BTree::new();
    for value in 0..MIN_INSERTS_HEIGHT_2 {
        insert(&mut tree, value);
    }
    let mut dummy = 0;
    test_all_refs(&mut dummy, tree.iter_mut());
    // The swaps in `test_all_refs` leave the elements in arbitrary sort order,
    // so we only check invariants and not ordering (via `check`).
    tree.map.check_invariants();
}

/// Formatting an `IterMut` must not create a shared reference to memory to
/// which a mutable ref already exists. See
/// https://github.com/rust-lang/rust/issues/167157.
fn write_format_write(held: &mut usize, iter: &dyn Debug) -> String {
    *held += 1000;
    let formatted = format!("{iter:?}");
    *held += 1000;
    formatted
}

#[test]
fn iter_mut_debug_with_outstanding_refs() {
    let mut tree = BTree::new();
    for value in 0..MIN_INSERTS_HEIGHT_2 {
        insert(&mut tree, value);
    }
    let len = tree.len();

    let mut iter = tree.iter_mut();
    let front = iter.next().unwrap();
    assert_eq!(
        write_format_write(front, &iter),
        format!("IterMut {{ len: {}, .. }}", len - 1),
    );
    let back = iter.next_back().unwrap();
    assert_eq!(
        write_format_write(back, &iter),
        format!("IterMut {{ len: {}, .. }}", len - 2),
    );

    let mut expected: Vec<usize> = (0..len).collect();
    expected[0] += 2000;
    expected[len - 1] += 2000;
    assert_eq!(tree.iter().copied().collect::<Vec<_>>(), expected);
    // The first element was changed to 2000, so the elements are out of order.
    // Only the tree's structure can be checked.
    tree.map.check_invariants();
}

#[test]
fn into_iter_debug_mid_iteration() {
    let mut tree = BTree::new();
    for value in 0..MIN_INSERTS_HEIGHT_2 {
        insert(&mut tree, value);
    }
    let len = tree.len();

    let mut iter = tree.into_iter();
    assert_eq!(format!("{iter:?}"), format!("IntoIter {{ len: {len}, .. }}"));
    assert_eq!(iter.next(), Some(0));
    assert_eq!(iter.next_back(), Some(len - 1));
    assert_eq!(
        format!("{iter:?}"),
        format!("IntoIter {{ len: {}, .. }}", len - 2),
    );
    for _ in iter.by_ref() {}
    assert_eq!(format!("{iter:?}"), "IntoIter { len: 0, .. }");
}

/// A range in the middle of `height_2_tree`'s values.
///
/// [`cmp_middle_third`] does a comparison by this range.
const MIDDLE_THIRD: core::ops::Range<usize> =
    MIN_INSERTS_HEIGHT_2 / 3..2 * MIN_INSERTS_HEIGHT_2 / 3;

fn cmp_middle_third(value: &usize) -> Ordering {
    if *value < MIDDLE_THIRD.start {
        Ordering::Less
    } else if *value < MIDDLE_THIRD.end {
        Ordering::Equal
    } else {
        Ordering::Greater
    }
}

fn height_2_tree() -> BTree<usize> {
    let mut tree = BTree::new();
    for value in 0..MIN_INSERTS_HEIGHT_2 {
        insert(&mut tree, value);
    }
    assert_eq!(tree.map.height(), Some(2));
    tree
}

/// Test that the following range traversals agree:
///
/// * The range is walked forward.
/// * The range is walked backward via `rev()`.
/// * The range is walked with `next` and `next_back` alternating.
fn range_traversals<T: Debug + PartialEq>(range: Range<'_, T>) -> Vec<&T> {
    let forward: Vec<&T> = range.clone().collect();
    let backward: Vec<&T> = {
        let mut items: Vec<&T> = range.clone().rev().collect();
        items.reverse();
        items
    };
    assert_eq!(forward, backward, "forward and backward traversals agree");

    let mut range = range;
    let mut front = Vec::new();
    let mut back = Vec::new();
    while let Some(item) = range.next() {
        front.push(item);
        let Some(item) = range.next_back() else { break };
        back.push(item);
    }
    assert!(range.next().is_none() && range.next_back().is_none());
    front.extend(back.into_iter().rev());
    assert_eq!(forward, front, "interleaved traversal agrees");
    forward
}

/// Takes every element of `range`, from the front when `from_front(step)` is
/// true and from the back otherwise, and returns all of the references at once,
/// in ascending order. Panics if any element is returned twice.
///
/// This function writes to each reference as soon as it is returned. This
/// allows Tree Borrows to detect mutable aliasing violations.
fn range_mut_refs<'a, T, F>(
    mut range: RangeMut<'a, T>,
    mut from_front: F,
) -> Vec<&'a mut T>
where
    T: Copy,
    F: FnMut(usize) -> bool,
{
    let mut front = Vec::new();
    let mut back = Vec::new();
    for step in 0.. {
        let item = if from_front(step) {
            range.next().map(|item| front.push(write_same(item)))
        } else {
            range.next_back().map(|item| back.push(write_same(item)))
        };
        if item.is_none() {
            break;
        }
    }
    assert!(range.next().is_none() && range.next_back().is_none());
    front.extend(back.into_iter().rev());

    let mut addresses: Vec<*const T> =
        front.iter().map(|item| ptr::from_ref::<T>(item)).collect();
    addresses.sort_unstable();
    addresses.dedup();
    assert_eq!(addresses.len(), front.len(), "no element is returned twice");
    front
}

fn write_same<T: Copy>(item: &mut T) -> &mut T {
    let mut value = *item;
    mem::swap(item, &mut value);
    item
}

const CYCLE: [Ordering; 3] =
    [Ordering::Less, Ordering::Greater, Ordering::Equal];

fn cycling_cmp(offset: usize) -> impl FnMut(&usize) -> Ordering {
    let mut calls = offset;
    move |_| {
        let ord = CYCLE[calls % CYCLE.len()];
        calls += 1;
        ord
    }
}

// Like std's `test_range_finding_ill_order_in_range_ord`, this is
// consistent for its first call and reversed after that.
fn flipping_cmp() -> impl FnMut(&usize) -> Ordering {
    let mut calls = 0;
    move |value| {
        let ord = cmp_middle_third(value);
        calls += 1;
        if calls > 1 { ord.reverse() } else { ord }
    }
}

#[test]
fn range_comparator_refs_outlive_call() {
    let tree = height_2_tree();
    let mut compared: Vec<&usize> = Vec::new();
    let range = tree.range(|stored| {
        compared.push(stored);
        cmp_middle_third(stored)
    });
    assert_eq!(range.count(), MIDDLE_THIRD.len());
    assert!(!compared.is_empty());
    for stored in compared {
        assert_eq!(
            tree.find(|other| other.cmp(stored)),
            Some(stored),
            "each compared element is in the tree"
        );
    }
}

#[test]
fn range_lawless_cmp() {
    let tree = height_2_tree();

    let ranges = (0..CYCLE.len())
        .map(|offset| tree.range(cycling_cmp(offset)))
        .chain(iter::once(tree.range(flipping_cmp())));
    for range in ranges {
        let items = range_traversals(range);
        for pair in items.windows(2) {
            assert!(pair[0] < pair[1], "items are strictly ascending");
        }
    }
    check(&tree);
}

#[test]
fn range_boundaries() {
    let mut emptied = BTree::new();
    insert(&mut emptied, 0);
    remove(&mut emptied, &0);
    let mut leaf = BTree::new();
    for value in 0..node::CAPACITY {
        insert(&mut leaf, value);
    }
    let trees = [
        (BTree::new(), None),
        (emptied, Some(0)),
        (leaf, Some(0)),
        (height_2_tree(), Some(2)),
    ];

    for (tree, height) in &trees {
        assert_eq!(tree.map.height(), *height);
        let mut cases: Vec<Box<dyn Fn(&usize) -> Ordering>> = vec![
            Box::new(|_| Ordering::Less),
            Box::new(|_| Ordering::Equal),
            Box::new(|_| Ordering::Greater),
        ];
        // Every node has a last element, so for some `k` the lower search ends
        // at a node's last KV and the upper search starts at the node's length.
        for k in 0..tree.len() {
            cases.push(Box::new(move |value| value.cmp(&k)));
            // Miri is too slow to run these for every `k`, so under Miri they
            // only run for every 8th `k`. That still gives us sufficient
            // coverage for a descent below the split that lands in the middle
            // of a node, and `find_upper_bound_index` stepping over several
            // `Equal` elements in an internal node from a nonzero
            // `start_index`.
            if cfg!(miri) && k % 8 != 0 {
                continue;
            }
            cases.push(Box::new(move |value| {
                if *value < k { Ordering::Less } else { Ordering::Equal }
            }));
            cases.push(Box::new(move |value| {
                if *value <= k { Ordering::Equal } else { Ordering::Greater }
            }));
        }

        for cmp in &cases {
            let expected: Vec<&usize> =
                tree.iter().filter(|value| cmp(value).is_eq()).collect();
            assert_eq!(range_traversals(tree.range(cmp)), expected);
        }
    }
}

#[test]
fn range_mut_refs_coexist() {
    let mut emptied = BTree::new();
    insert(&mut emptied, 0);
    remove(&mut emptied, &0);
    let mut leaf = BTree::new();
    for value in 0..node::CAPACITY {
        insert(&mut leaf, value);
    }
    let trees = [
        (BTree::new(), None),
        (emptied, Some(0)),
        (leaf, Some(0)),
        (height_2_tree(), Some(2)),
    ];

    for (mut tree, height) in trees {
        assert_eq!(tree.map.height(), height);
        let original: Vec<usize> = tree.iter().copied().collect();
        let len = tree.len();
        let mut cases: Vec<
            Box<dyn Fn() -> Box<dyn FnMut(&usize) -> Ordering>>,
        > = vec![
            Box::new(|| Box::new(|_| Ordering::Less)),
            Box::new(|| Box::new(|_| Ordering::Equal)),
            Box::new(|| Box::new(|_| Ordering::Greater)),
            Box::new(|| Box::new(cmp_middle_third)),
            Box::new(|| Box::new(flipping_cmp())),
        ];
        for offset in 0..CYCLE.len() {
            cases.push(Box::new(move || Box::new(cycling_cmp(offset))));
        }
        // Under Miri, only a few of these run, to keep the runtime reasonable.
        // In the height-2 tree, 13 is in an internal node at height 1 and 48 is
        // in the root, so their ranges start and end at an internal element. 0
        // and `len - 1` are in leaves.
        let ks: Vec<usize> = if cfg!(miri) {
            let mut ks = vec![0, 13, 48, len.saturating_sub(1)];
            ks.retain(|k| *k < len);
            ks.dedup();
            ks
        } else {
            (0..len).collect()
        };
        for k in ks {
            cases.push(Box::new(move || Box::new(move |value| value.cmp(&k))));
        }

        for make_cmp in &cases {
            let expected: Vec<usize> =
                tree.range(make_cmp()).copied().collect();
            // Alternate between the front and the back, then take everything
            // from the front, then everything from the back.
            let patterns: [&dyn Fn(usize) -> bool; 3] =
                [&|step| step % 2 == 0, &|_| true, &|_| false];
            for from_front in patterns {
                let mut refs =
                    range_mut_refs(tree.range_mut(make_cmp()), from_front);
                for item in &mut refs {
                    **item += 1000;
                }
                let values: Vec<usize> =
                    refs.iter().map(|item| **item - 1000).collect();
                assert_eq!(values, expected);
                for item in refs {
                    *item -= 1000;
                }
                check(&tree);
                assert_eq!(tree.iter().copied().collect::<Vec<_>>(), original);
            }
        }
    }
}

#[test]
fn range_mut_debug_with_outstanding_refs() {
    let mut tree = height_2_tree();
    let mut range = tree.range_mut(cmp_middle_third);
    let front = range.next().unwrap();
    assert_eq!(write_format_write(front, &range), "RangeMut { .. }");
    let back = range.next_back().unwrap();
    assert_eq!(write_format_write(back, &range), "RangeMut { .. }");
    assert_eq!(*front, MIDDLE_THIRD.start + 2000);
    assert_eq!(*back, MIDDLE_THIRD.end - 1 + 2000);
}

#[test]
fn occupied_entries_zero() {
    let mut tree = BTree::new();
    for value in 0..3 {
        insert(&mut tree, value);
    }
    let removed = tree
        .occupied_entries::<0, _>(|_, _| unreachable!())
        .map(|e| e.remove());
    assert_eq!(removed, Ok([]));
    assert_eq!(tree.len(), 3);

    let mut empty: BTree<usize> = BTree::new();
    let removed = empty
        .occupied_entries::<0, _>(|_, _| unreachable!())
        .map(|e| e.remove());
    assert_eq!(removed, Ok([]));
}

const MAX_VALUE: u32 = 300;

fn draw_random_value(tc: &TestCase) -> u32 {
    tc.draw(gs::integers::<u32>().max_value(MAX_VALUE))
}

/// Draws a value to look up.
///
/// This is:
///
/// * An element of `naive`, half the time.
/// * A random value the other half.
fn draw_lookup_value(tc: &TestCase, naive: &NaiveSet<u32>) -> u32 {
    if !naive.is_empty() && tc.draw(gs::booleans()) {
        let idx = tc.draw(gs::integers::<usize>().max_value(naive.len() - 1));
        *naive.iter().nth(idx).expect("idx is less than naive.len()")
    } else {
        draw_random_value(tc)
    }
}

fn draw_bound(tc: &TestCase, naive: &NaiveSet<u32>) -> Bound<u32> {
    match tc.draw(gs::integers::<u8>().max_value(2)) {
        0 => Bound::Unbounded,
        1 => Bound::Included(draw_lookup_value(tc, naive)),
        _ => Bound::Excluded(draw_lookup_value(tc, naive)),
    }
}

fn bounds_cmp(
    start: Bound<u32>,
    end: Bound<u32>,
) -> impl Fn(&u32) -> Ordering + Copy {
    move |value| {
        let below_start = match start {
            Bound::Included(start) => *value < start,
            Bound::Excluded(start) => *value <= start,
            Bound::Unbounded => false,
        };
        let above_end = match end {
            Bound::Included(end) => *value > end,
            Bound::Excluded(end) => *value >= end,
            Bound::Unbounded => false,
        };
        if below_start {
            Ordering::Less
        } else if above_end {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

/// Draws a run of consecutive values, in ascending or descending order.
fn draw_fill_batch(tc: &TestCase) -> Vec<u32> {
    let start = draw_random_value(tc);
    let end =
        tc.draw(gs::integers::<u32>().min_value(start).max_value(MAX_VALUE));
    let descending = tc.draw(gs::booleans());
    if descending {
        (start..=end).rev().collect()
    } else {
        (start..=end).collect()
    }
}

/// Draws `N` values to look up simultaneously.
///
/// The distribution is such that:
///
/// * We often return neighboring values, which tend to be
///   e.g. an internal element and the leaf elements around it,
///   or elements of the same leaf.
/// * There are sometimes duplicate values to test that code path.
fn draw_lookup_values<const N: usize>(
    tc: &TestCase,
    naive: &NaiveSet<u32>,
) -> [u32; N] {
    let mut values = [0; N];
    for i in 0..N {
        let related = match i.checked_sub(1) {
            Some(previous) if tc.draw(gs::booleans()) => {
                let previous = values[previous];
                match tc.draw(gs::integers::<u8>().max_value(2)) {
                    0 => naive.range(..previous).next_back().copied(),
                    1 => naive.range(previous + 1..).next().copied(),
                    _ => Some(previous),
                }
            }
            Some(_) | None => None,
        };
        values[i] = match related {
            Some(value) => value,
            None => draw_lookup_value(tc, naive),
        };
    }
    values
}

struct BTreeMachine {
    tree: BTree<u32>,
    naive: NaiveSet<u32>,
}

impl BTreeMachine {
    fn occupied_entries<const N: usize>(&mut self, tc: &TestCase) {
        let values = draw_lookup_values::<N>(tc, &self.naive);
        let naive_res = naive_occupied_entries(&values, &self.naive);
        if naive_res.is_ok() {
            for value in &values {
                self.naive.remove(value);
            }
        }
        let tree_res = self
            .tree
            .occupied_entries(|i, stored| stored.cmp(&values[i]))
            .map(|entries| entries.remove());

        assert_eq!(tree_res, naive_res);
        check(&self.tree);
    }
}

#[hegel::state_machine]
impl BTreeMachine {
    #[rule]
    fn entry_insert(&mut self, tc: TestCase) {
        let value = draw_random_value(&tc);
        let tree_res = insert(&mut self.tree, value);
        let naive_res = self.naive.insert(value);

        assert_eq!(
            tree_res, naive_res,
            "tree and naive set should agree on VacantEntry::insert"
        );
        check(&self.tree);
    }

    #[rule]
    fn entry_remove(&mut self, tc: TestCase) {
        let value = draw_lookup_value(&tc, &self.naive);
        let tree_res = remove(&mut self.tree, &value);
        let naive_res = self.naive.take(&value);

        assert_eq!(
            tree_res, naive_res,
            "tree and naive set should agree on OccupiedEntry::remove"
        );
        check(&self.tree);
    }

    #[rule]
    fn find(&mut self, tc: TestCase) {
        let value = draw_lookup_value(&tc, &self.naive);
        let tree_res = self.tree.find(|stored| stored.cmp(&value));
        let naive_res = self.naive.get(&value);

        assert_eq!(tree_res, naive_res);
    }

    #[rule]
    fn range(&mut self, tc: TestCase) {
        let start = draw_bound(&tc, &self.naive);
        let end = draw_bound(&tc, &self.naive);
        let cmp = bounds_cmp(start, end);

        let range = self.tree.range(cmp);
        let expected: Vec<&u32> = self
            .naive
            .iter()
            .filter(|value| (start, end).contains(value))
            .collect();
        assert_eq!(range.clone().last(), expected.last().copied());
        assert_eq!(format!("{range:?}"), format!("{expected:?}"));
        assert_eq!(range_traversals(range), expected);
    }

    #[rule]
    fn range_mut(&mut self, tc: TestCase) {
        let start = draw_bound(&tc, &self.naive);
        let end = draw_bound(&tc, &self.naive);
        let cmp = bounds_cmp(start, end);
        let expected: Vec<u32> = self
            .naive
            .iter()
            .filter(|value| (start, end).contains(value))
            .copied()
            .collect();

        assert_eq!(
            self.tree.range_mut(cmp).last().copied(),
            expected.last().copied(),
        );
        let patterns: [&dyn Fn(usize) -> bool; 3] =
            [&|_| true, &|_| false, &|step| step % 2 == 0];
        for from_front in patterns {
            let refs = range_mut_refs(self.tree.range_mut(cmp), from_front);
            let values: Vec<u32> = refs.iter().map(|value| **value).collect();
            assert_eq!(values, expected);
        }

        // Adding the same amount to every element of a range with an
        // `Unbounded` end keeps the set in order. If the range does have an
        // end, though, we can't do any offsetting.
        let offset = match end {
            Bound::Unbounded => tc.draw(gs::integers::<u32>().max_value(1000)),
            Bound::Included(_) | Bound::Excluded(_) => 0,
        };
        let refs =
            range_mut_refs(self.tree.range_mut(cmp), |step| step % 2 == 0);
        for value in refs {
            *value += offset;
        }
        self.naive = self
            .naive
            .iter()
            .map(|value| {
                if (start, end).contains(value) {
                    value + offset
                } else {
                    *value
                }
            })
            .collect();
        check(&self.tree);
    }

    #[rule]
    fn range_bucket(&mut self, tc: TestCase) {
        let width = tc.draw(gs::integers::<u32>().min_value(2).max_value(40));
        let bucket = draw_lookup_value(&tc, &self.naive) / width;

        let range = self.tree.range(|value| (value / width).cmp(&bucket));
        let expected: Vec<&u32> = self
            .naive
            .iter()
            .filter(|value| *value / width == bucket)
            .collect();
        assert_eq!(range_traversals(range), expected);
    }

    #[rule]
    fn first(&mut self, _: TestCase) {
        let tree_res = self.tree.first();
        let naive_res = self.naive.first();

        assert_eq!(tree_res, naive_res);
    }

    #[rule]
    fn last(&mut self, _: TestCase) {
        let tree_res = self.tree.last();
        let naive_res = self.naive.last();

        assert_eq!(tree_res, naive_res);
    }

    #[rule]
    fn occupied_entries_1(&mut self, tc: TestCase) {
        self.occupied_entries::<1>(&tc);
    }

    #[rule]
    fn occupied_entries_2(&mut self, tc: TestCase) {
        self.occupied_entries::<2>(&tc);
    }

    #[rule]
    fn occupied_entries_3(&mut self, tc: TestCase) {
        self.occupied_entries::<3>(&tc);
    }

    #[rule]
    fn occupied_entries_max(&mut self, tc: TestCase) {
        self.occupied_entries::<{ REMOVE_KVS_LIMIT }>(&tc);
    }

    #[rule]
    fn retain_modulo(&mut self, tc: TestCase) {
        let a = tc.draw(gs::integers::<u32>().max_value(2));
        let b = tc.draw(gs::integers::<u32>().min_value(1).max_value(3));
        let equals = tc.draw(gs::booleans());
        let modulo = a + b;
        let remainder = a;
        let keep = |value: &u32| {
            let matches = value % modulo == remainder;
            if equals { matches } else { !matches }
        };
        // `retain` hands out `&mut` to each element -- test changing the
        // elements. Adding the same amount to each of them keeps them in order.
        let offset = tc.draw(gs::integers::<u32>().max_value(3));
        let mut visited = Vec::new();
        self.tree.retain(|value| {
            visited.push(*value);
            let kept = keep(value);
            if kept {
                *value += offset;
            }
            kept
        });
        assert_eq!(
            visited,
            self.naive.iter().copied().collect::<Vec<_>>(),
            "retain should visit every element in ascending order"
        );
        self.naive = self
            .naive
            .iter()
            .filter(|value| keep(value))
            .map(|value| value + offset)
            .collect();
        check(&self.tree);
    }

    /// Adding the same amount to every element keeps them in order.
    ///
    /// This stands in for iddqd's index remapping, which also rewrites every
    /// element through `iter_mut` without changing their order.
    #[rule]
    fn shift_all(&mut self, tc: TestCase) {
        let offset = tc.draw(gs::integers::<u32>().max_value(1000));
        let forward = tc.draw(gs::booleans());
        if forward {
            self.tree.iter_mut().for_each(|value| *value += offset);
        } else {
            self.tree.iter_mut().rev().for_each(|value| *value += offset);
        }
        self.naive = self.naive.iter().map(|value| value + offset).collect();
        check(&self.tree);
    }

    // Fill up the tree to ensure later operations use a taller tree.
    #[rule]
    fn fill(&mut self, tc: TestCase) {
        for value in draw_fill_batch(&tc) {
            let tree_res = insert(&mut self.tree, value);
            let naive_res = self.naive.insert(value);
            assert_eq!(tree_res, naive_res);
        }
        check(&self.tree);
    }

    #[rule]
    fn clear(&mut self, _: TestCase) {
        self.tree.clear();
        self.naive.clear();
        check(&self.tree);
    }

    #[invariant(always_run)]
    fn iter_matches(&mut self, _: TestCase) {
        assert_eq!(self.tree.len(), self.naive.len());
        assert_eq!(self.tree.is_empty(), self.naive.is_empty());
        let naive_items: Vec<u32> = self.naive.iter().copied().collect();
        let naive_items_rev: Vec<u32> =
            naive_items.iter().rev().copied().collect();
        let expected_len = naive_items.len();

        let iter: Vec<u32> =
            collect_exact_size(self.tree.iter(), expected_len, ".iter()")
                .into_iter()
                .copied()
                .collect();
        assert_eq!(iter, naive_items, ".iter() items match naive ones");
        assert_eq!(
            self.tree.iter().rev().copied().collect::<Vec<_>>(),
            naive_items_rev,
            ".iter().rev() items match naive ones"
        );

        let iter_mut: Vec<u32> = collect_exact_size(
            self.tree.iter_mut(),
            expected_len,
            ".iter_mut()",
        )
        .into_iter()
        .map(|value| *value)
        .collect();
        assert_eq!(iter_mut, naive_items, ".iter_mut() items match naive ones");

        let into_iter = collect_exact_size(
            self.tree.clone().into_iter(),
            expected_len,
            ".into_iter()",
        );
        assert_eq!(
            into_iter, naive_items,
            ".into_iter() items match naive ones"
        );
        assert_eq!(
            self.tree.clone().into_iter().rev().collect::<Vec<_>>(),
            naive_items_rev,
            ".into_iter().rev() items match naive ones"
        );
    }
}

#[hegel::test(test_cases = 512)]
fn proptest_ops(tc: TestCase) {
    let machine = BTreeMachine { tree: BTree::new(), naive: NaiveSet::new() };
    hegel::stateful::machine(machine).run(tc);
}

#[test]
fn retain_pred_panic_leak() {
    let a = CrashTestDummy::new(0);
    let b = CrashTestDummy::new(1);
    let c = CrashTestDummy::new(2);
    let mut tree = BTree::new();
    insert(&mut tree, a.spawn(Panic::Never));
    insert(&mut tree, b.spawn(Panic::InQuery));
    insert(&mut tree, c.spawn(Panic::InQuery));

    catch_unwind(AssertUnwindSafe(|| tree.retain(|dummy| dummy.query(false))))
        .unwrap_err();

    assert_eq!(a.queried(), 1);
    assert_eq!(b.queried(), 1);
    assert_eq!(c.queried(), 0);
    assert_eq!(a.dropped(), 1);
    assert_eq!(b.dropped(), 0);
    assert_eq!(c.dropped(), 0);
    assert_eq!(tree.len(), 2);
    assert_eq!(tree.first().unwrap().id(), 1);
    assert_eq!(tree.last().unwrap().id(), 2);
    check(&tree);
}

#[test]
fn retain_drop_panic_leak() {
    let a = CrashTestDummy::new(0);
    let b = CrashTestDummy::new(1);
    let c = CrashTestDummy::new(2);
    let mut tree = BTree::new();
    insert(&mut tree, a.spawn(Panic::Never));
    insert(&mut tree, b.spawn(Panic::InDrop));
    insert(&mut tree, c.spawn(Panic::Never));

    catch_unwind(move || tree.retain(|dummy| dummy.query(false))).unwrap_err();

    assert_eq!(a.queried(), 1);
    assert_eq!(b.queried(), 1);
    assert_eq!(c.queried(), 0);
    assert_eq!(a.dropped(), 1);
    assert_eq!(b.dropped(), 1);
    assert_eq!(c.dropped(), 1);
}

#[test]
fn clear_drop_panic_leak() {
    let a = CrashTestDummy::new(0);
    let b = CrashTestDummy::new(1);
    let c = CrashTestDummy::new(2);
    let mut tree = BTree::new();
    insert(&mut tree, a.spawn(Panic::Never));
    insert(&mut tree, b.spawn(Panic::InDrop));
    insert(&mut tree, c.spawn(Panic::Never));

    catch_unwind(AssertUnwindSafe(|| tree.clear())).unwrap_err();
    assert_eq!(a.dropped(), 1);
    assert_eq!(b.dropped(), 1);
    assert_eq!(c.dropped(), 1);
    assert_eq!(tree.len(), 0);

    drop(tree);
    assert_eq!(a.dropped(), 1);
    assert_eq!(b.dropped(), 1);
    assert_eq!(c.dropped(), 1);
}

fn clone_panic_leak(size: usize) {
    for i in 0..size {
        let dummies: Vec<_> = (0..size).map(CrashTestDummy::new).collect();
        let mut tree = BTree::new();
        for dummy in &dummies {
            let panic =
                if dummy.id == i { Panic::InClone } else { Panic::Never };
            insert(&mut tree, dummy.spawn(panic));
        }

        catch_unwind(|| tree.clone()).unwrap_err();
        for d in &dummies {
            assert_eq!(d.cloned(), usize::from(d.id <= i), "id={}/{}", d.id, i);
            assert_eq!(d.dropped(), usize::from(d.id < i), "id={}/{}", d.id, i);
        }
        assert_eq!(tree.len(), size);

        drop(tree);
        for d in &dummies {
            assert_eq!(d.cloned(), usize::from(d.id <= i), "id={}/{}", d.id, i);
            assert_eq!(
                d.dropped(),
                if d.id < i { 2 } else { 1 },
                "id={}/{}",
                d.id,
                i
            );
        }
    }
}

#[test]
fn clone_panic_leak_height_0() {
    clone_panic_leak(3)
}

#[test]
fn clone_panic_leak_height_1() {
    clone_panic_leak(MIN_INSERTS_HEIGHT_1)
}

#[test]
fn into_iter_drop_leak_height_0() {
    let dummies: Vec<_> = (0..5).map(CrashTestDummy::new).collect();
    let mut tree = BTree::new();
    for dummy in &dummies {
        let panic = if dummy.id == 3 { Panic::InDrop } else { Panic::Never };
        insert(&mut tree, dummy.spawn(panic));
    }

    catch_unwind(move || drop(tree.into_iter())).unwrap_err();

    for dummy in &dummies {
        assert_eq!(dummy.dropped(), 1);
    }
}

#[test]
fn into_iter_drop_leak_height_1() {
    let size = MIN_INSERTS_HEIGHT_1;
    for panic_point in [0, 1, size - 2, size - 1] {
        let dummies: Vec<_> = (0..size).map(CrashTestDummy::new).collect();
        let mut tree = BTree::new();
        for dummy in &dummies {
            let panic = if dummy.id == panic_point {
                Panic::InDrop
            } else {
                Panic::Never
            };
            insert(&mut tree, dummy.spawn(panic));
        }
        catch_unwind(move || drop(tree.into_iter())).unwrap_err();
        for dummy in &dummies {
            assert_eq!(dummy.dropped(), 1);
        }
    }
}

mod proptest_panic_safety {
    use super::*;
    use iddqd_test_base::panic_safety::{
        PanicSafety, Pending, draw_armed, observe_panicky_call,
    };

    /// The largest countdown to arm an operation with.
    ///
    /// `retain` makes the most user calls of any operation, one per element,
    /// and the tree holds at most `MAX_VALUE + 1` elements. This leaves some
    /// headroom above that.
    const MAX_ARMED: u32 = MAX_VALUE + 1 + 18;

    fn panicky_by(target: &u32) -> impl FnMut(&u32) -> Ordering + '_ {
        move |stored| {
            observe_panicky_call("cmp");
            stored.cmp(target)
        }
    }

    struct PanicMachine {
        tree: BTree<u32>,
        step: usize,
        pending: Option<Pending<u32>>,
    }

    impl PanicMachine {
        fn occupied_entries<const N: usize>(&mut self, tc: &TestCase) {
            let naive: NaiveSet<u32> = self.tree.iter().copied().collect();
            let values = draw_lookup_values::<N>(tc, &naive);
            self.armed_op(
                tc,
                "occupied_entries",
                PanicSafety::Atomic,
                |tree| {
                    let entries = tree.occupied_entries::<N, _>(|i, stored| {
                        observe_panicky_call("cmp");
                        stored.cmp(&values[i])
                    });
                    if let Ok(entries) = entries {
                        entries.remove();
                    }
                },
            );
        }

        fn armed_op<F: FnOnce(&mut BTree<u32>)>(
            &mut self,
            tc: &TestCase,
            label: &'static str,
            panic_safety: PanicSafety,
            op: F,
        ) {
            // hegel runs the `#[invariant(always_run)]` (which consumes
            // `pending`) after every successful rule, so `pending` must be
            // `None` here -- if not, a prior op's post-op checks were silently
            // skipped.
            assert!(
                self.pending.is_none(),
                "previous op's post-op invariant did not run before this op",
            );
            let armed = draw_armed(tc, MAX_ARMED);
            let pre_state: Vec<u32> = self.tree.iter().copied().collect();
            // `self.pending` is set at the end of this function, after all
            // fallible draws.
            self.pending = Some(Pending::run_armed(
                "btree",
                label,
                panic_safety,
                armed,
                pre_state,
                || op(&mut self.tree),
            ));
        }
    }

    #[hegel::state_machine]
    impl PanicMachine {
        #[rule]
        fn entry_insert(&mut self, tc: TestCase) {
            let value = draw_random_value(&tc);
            self.armed_op(&tc, "entry_insert", PanicSafety::Atomic, |tree| {
                let entry = tree.entry(panicky_by(&value));
                if let Entry::Vacant(entry) = entry {
                    entry.insert(value);
                }
            });
        }

        #[rule]
        fn entry_remove(&mut self, tc: TestCase) {
            let value = draw_random_value(&tc);
            self.armed_op(&tc, "entry_remove", PanicSafety::Atomic, |tree| {
                let entry = tree.entry(panicky_by(&value));
                if let Entry::Occupied(entry) = entry {
                    entry.remove();
                }
            });
        }

        #[rule]
        fn occupied_entries_2(&mut self, tc: TestCase) {
            self.occupied_entries::<2>(&tc);
        }

        #[rule]
        fn occupied_entries_3(&mut self, tc: TestCase) {
            self.occupied_entries::<3>(&tc);
        }

        #[rule]
        fn occupied_entries_max(&mut self, tc: TestCase) {
            self.occupied_entries::<{ REMOVE_KVS_LIMIT }>(&tc);
        }

        #[rule]
        fn retain_modulo(&mut self, tc: TestCase) {
            let rem = tc.draw(gs::integers::<u32>().max_value(2));
            let modulo =
                tc.draw(gs::integers::<u32>().min_value(1).max_value(3));
            let keep = tc.draw(gs::booleans());
            self.armed_op(
                &tc,
                "retain_modulo",
                // `retain_modulo` loops over per-step atomic operations.
                PanicSafety::StepAtomic,
                |tree| {
                    tree.retain(|value| {
                        observe_panicky_call("retain");
                        let matches = *value % modulo == rem;
                        if keep { matches } else { !matches }
                    });
                },
            );
        }

        #[rule]
        fn fill(&mut self, tc: TestCase) {
            for value in draw_fill_batch(&tc) {
                insert(&mut self.tree, value);
            }
        }

        #[invariant(always_run)]
        fn check_post_op(&mut self, _: TestCase) {
            check(&self.tree);
            let Some(p) = self.pending.take() else {
                return;
            };
            let step = self.step;

            let post_state: Vec<u32> = self.tree.iter().copied().collect();
            p.assert_post_op_invariants(step, &post_state, |value| {
                self.tree.find(|stored| stored.cmp(value)).is_some()
            });
            self.step += 1;
        }
    }

    #[hegel::test(test_cases = 512)]
    fn proptest_panic_ops(tc: TestCase) {
        let machine =
            PanicMachine { tree: BTree::new(), step: 0, pending: None };
        hegel::stateful::machine(machine).run(tc);
    }
}
