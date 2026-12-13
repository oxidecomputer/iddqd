use super::*;
use crate::{BTree, Entry};
use hegel::{TestCase, generators as gs};
use iddqd_test_base::iter::collect_exact_size;
use std::collections::BTreeSet as NaiveSet;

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
    assert!(EMPTY.len() == 0);
    assert!(EMPTY.is_empty());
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

struct BTreeMachine {
    tree: BTree<u32>,
    naive: NaiveSet<u32>,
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
        fn find(&mut self, tc: TestCase) {
            let value = draw_random_value(&tc);
            self.armed_op(&tc, "find", PanicSafety::Atomic, |tree| {
                let _ = tree.find(panicky_by(&value));
            });
        }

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
