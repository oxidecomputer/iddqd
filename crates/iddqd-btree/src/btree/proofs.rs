//! Unit-level proofs for substeps of insertion, removal, and rebalancing. These
//! proofs run with both standard-sized and small nodes.
//!
//! The idea is that we can analytically extend these smaller-scale proofs into
//! larger-scale proofs of trees of any size.
//!
//! Each step only looks at a few nodes. For example, fixing an underfull node
//! reads:
//!
//! * that node;
//! * one sibling; and,
//! * the shared parent
//!
//! and updates the parent links of the children that move.
//!
//! The proofs check that every element is still in the tree and in order
//! afterwards, walking both ways, and that nothing is leaked.
//!
//! The proofs don't try every combination. For fixes, we vary the lengths of
//! the node and its sibling under a parent with one key. We separately vary the
//! parent's length and the node's position in it, for merging two leaves of
//! fixed lengths. The internal nodes being fixed are always one level above the
//! leaves.
//!
//! The proofs in iddqd's `tests/soteria/btree.rs` are larger-scale integration
//! proofs, though for performance reasons they're only run with small nodes.

use super::{
    borrow::DormantMutRef,
    map::MIN_LEN,
    node::{CAPACITY, ForceResult::*, Handle, NodeRef, Root, marker},
};
use crate::alloc::Global;

type MutNode<'a> = NodeRef<marker::Mut<'a>, (), u32, marker::LeafOrInternal>;

/// The length of the leaves under each internal node that `Level::node_of_len`
/// builds.
///
/// This is less than `MIN_LEN`, so these trees are invalid. Fixing an internal
/// node can move these leaves to a different parent, but it never looks inside
/// them. Valid leaves would make the proofs slower.
const GRANDCHILD_LEN: usize = 1;

/// Fixes a leaf of any underfull length, with a sibling of any length on either
/// side.
///
/// The parent has only one key. Also, varying the parent would take far too
/// long, so `merge_underfull_leaf_at_any_position` covers that separately.
///
/// For example, let's say that nodes hold at most three elements. If the
/// sibling is full, the two can't be merged, so we steal a key from the
/// parent instead, moving a node up from a leaf into the parent.
///
/// ```text
///          [40]                    [30]
///         /    \        -->       /    \
///  [10 20 30]  []            [10 20]  [40]
/// ```
///
/// A steal only replaces one key in the parent, so we don't need another proof
/// that varies the parent for steals.
#[soteria::test]
fn fix_underfull_leaf_of_any_length() {
    FixNode::of_any_length(Level::Leaf).check();
}

/// Like `fix_underfull_leaf_of_any_length`, but for an internal node.
///
/// The merge and steal operations also move children, so their parent links
/// have to be updated.
#[soteria::test]
fn fix_underfull_internal_of_any_length() {
    FixNode::of_any_length(Level::Internal).check();
}

/// Merges an underfull leaf with its sibling, under a parent of any length and
/// at any position in it.
///
/// For example, let's say that nodes hold at most three elements. Merging the
/// empty leaf with its left sibling moves 20 down from the parent:
///
/// ```text
///      [20 40]                  [40]
///     /   |   \      -->       /    \
///  [10]   []   [50]       [10 20]   [50]
/// ```
///
/// The children after the removed edge move over by one, so their parent links
/// have to be updated.
#[soteria::test]
fn merge_underfull_leaf_at_any_position() {
    FixNode::merge_leaf_at_any_position().check();
}

/// Inserts into a root leaf of any length, at any position.
///
/// If the leaf is full, it is split.
#[soteria::test]
fn insert_into_leaf_at_any_position() {
    let len = any_usize_below(CAPACITY + 1);
    let position = any_usize_below(len + 1);

    let mut next = 0;
    let mut root = leaf_of_len(position, &mut next);
    let inserted = next;
    next += 1;
    for _ in position..len {
        // SAFETY: `leaf_of_len` returns a leaf, and pushing elements doesn't
        // change that.
        unsafe { root.borrow_mut().cast_to_leaf_unchecked() }.push((), next);
        next += 1;
    }

    insert_and_check(root, Node::Root, position, inserted, next);
}

/// Inserts into a full leaf, under a parent of any length and at any position
/// in it.
///
/// This causes the leaf to be split. If the parent is full, that is split too,
/// and the tree gains a level.
///
/// For example, let's say that nodes hold at most three elements. Inserting 10
/// at the start of the full leaf results in:
///
/// ```text
///          [50]                      [20 50]
///         /    \          -->       /   |   \
///  [20 30 40]  [60]              [10] [30 40] [60]
/// ```
///
/// The new element always goes at the start of the leaf.
/// `insert_into_leaf_at_any_position` covers the other positions.
#[soteria::test]
fn insert_split_leaf_at_any_position() {
    let parent_len = 1 + any_usize_below(CAPACITY);
    let full = any_usize_below(parent_len + 1);

    let mut next = 0;
    let mut inserted = 0;
    let mut root = parent_of(parent_len, &mut next, |index, next| {
        if index == full {
            inserted = *next;
            *next += 1;
            leaf_of_len(CAPACITY, next)
        } else {
            leaf_of_len(MIN_LEN, next)
        }
    });

    insert_and_check(root, Node::ChildOfRoot(full), 0, inserted, next);
}

/// Removes from a leaf that is at its minimum length, so that a fixup is
/// forced. This covers every position in the leaf, with a sibling of any valid
/// length on either side.
///
/// In our setup, the parent has only one key. The parent's side of a merge or a
/// steal is the same code that the `fix_` and `merge_` proofs run.
#[soteria::test]
fn remove_from_leaf_at_any_position() {
    let leaf = any_usize_below(2);
    let sibling_len = MIN_LEN + any_usize_below(CAPACITY + 1 - MIN_LEN);
    let position = any_usize_below(MIN_LEN);

    let mut next = 0;
    let mut root = parent_of(1, &mut next, |index, next| {
        leaf_of_len(if index == leaf { MIN_LEN } else { sibling_len }, next)
    });

    remove_and_check(root, Node::ChildOfRoot(leaf), position, next);
}

/// Removes the last key of an internal node.
///
/// The last element of the leaf to its left takes its place. Taking that
/// element can leave the leaf underfull, and while fixing the leaf we can move
/// the element that we're removing. So this shows that the removal still finds
/// the element.
///
/// The node has one or two keys, so that the leaf is fixed with its right
/// sibling in one case and its left sibling in the other. Both leaves have any
/// valid length.
#[soteria::test]
fn remove_from_internal() {
    let parent_len = 1 + any_usize_below(2);
    let removed = parent_len - 1;
    let sibling = if removed > 0 { removed - 1 } else { 1 };
    let before_len = MIN_LEN + any_usize_below(CAPACITY + 1 - MIN_LEN);
    let sibling_len = MIN_LEN + any_usize_below(CAPACITY + 1 - MIN_LEN);

    let mut next = 0;
    let mut root = parent_of(parent_len, &mut next, |index, next| {
        let len = if index == removed {
            before_len
        } else if index == sibling {
            sibling_len
        } else {
            MIN_LEN
        };
        leaf_of_len(len, next)
    });

    remove_and_check(root, Node::Root, removed, next);
}

/// Removes a key from a root leaf of any length, at any position.
///
/// A root leaf doesn't have any siblings, and it is allowed to become empty.
#[soteria::test]
fn remove_from_root_leaf_at_any_position() {
    let len = 1 + any_usize_below(CAPACITY);
    let position = any_usize_below(len);

    let mut next = 0;
    let root = leaf_of_len(len, &mut next);
    remove_and_check(root, Node::Root, position, next);
}

#[derive(Clone, Copy)]
enum Level {
    Leaf,
    /// An internal node whose children are leaves.
    Internal,
}

impl Level {
    /// Builds a node at this level with `len` elements, along with its children
    /// if it has any.
    ///
    /// Values are taken from `next` in ascending order.
    fn node_of_len(self, len: usize, next: &mut u32) -> Root<(), u32> {
        match self {
            Self::Leaf => leaf_of_len(len, next),
            Self::Internal => {
                let mut root = leaf_of_len(GRANDCHILD_LEN, next);
                let mut internal = root.push_internal_level(Global);
                for _ in 0..len {
                    let separator = *next;
                    *next += 1;
                    internal.push(
                        (),
                        separator,
                        leaf_of_len(GRANDCHILD_LEN, next),
                    );
                }
                root
            }
        }
    }
}

/// One case of fixing an underfull node.
///
/// The root has `parent_len` keys, and its child at edge `underfull` has
/// `underfull_len` elements. That child's sibling has `sibling_len` elements.
/// It is the left sibling, except when `underfull` is 0.
///
/// For example, with `parent_len: 2`, `underfull: 1`, `underfull_len: 0` and
/// `sibling_len: 1`, the tree looks like:
///
/// ```text
///         [20 40]
///        /   |   \
///     [10]   []   [50]
///  sibling   underfull
/// ```
struct FixNode {
    level: Level,
    parent_len: usize,
    underfull: usize,
    underfull_len: usize,
    sibling_len: usize,
}

impl FixNode {
    /// Returns a node of any underfull length and a sibling of any length, on
    /// either side of a parent's only key.
    fn of_any_length(level: Level) -> Self {
        let underfull = any_usize_below(2);
        let underfull_len = any_usize_below(MIN_LEN);
        // The sibling can be underfull too, because `fix_node_through_parent`
        // doesn't require it to have at least `MIN_LEN` elements.
        let sibling_len = any_usize_below(CAPACITY + 1);
        Self { level, parent_len: 1, underfull, underfull_len, sibling_len }
    }

    /// Returns a leaf with one element fewer than `MIN_LEN`, at any position
    /// under a parent of any length. Its sibling has `MIN_LEN` elements, so the
    /// two can be merged.
    fn merge_leaf_at_any_position() -> Self {
        let parent_len = 1 + any_usize_below(CAPACITY);
        let underfull = any_usize_below(parent_len + 1);
        Self {
            level: Level::Leaf,
            parent_len,
            underfull,
            underfull_len: MIN_LEN - 1,
            sibling_len: MIN_LEN,
        }
    }

    /// Performs the following actions:
    ///
    /// * Build the tree.
    /// * Fix the node.
    /// * Check that the tree still holds every element in order.
    /// * Free the tree, so that the leak check catches a merge that didn't
    ///   free the node it emptied.
    fn check(&self) {
        let sibling = if self.underfull > 0 { self.underfull - 1 } else { 1 };
        let child_len = |index: usize| {
            if index == self.underfull {
                self.underfull_len
            } else if index == sibling {
                self.sibling_len
            } else {
                MIN_LEN
            }
        };

        let mut next = 0;
        let mut root = parent_of(self.parent_len, &mut next, |index, next| {
            self.level.node_of_len(child_len(index), next)
        });
        let total = next;

        let node = Node::ChildOfRoot(self.underfull).find(&mut root);
        if !node.fix_node_and_affected_ancestors(Global) {
            root.pop_internal_level(Global);
        }

        assert_contents(&root, total, None);
        deallocate(root, total);
    }
}

/// The root of a tree, or one of the root's children.
#[derive(Clone, Copy)]
enum Node {
    Root,
    /// The child at this edge of an internal root.
    ChildOfRoot(usize),
}

impl Node {
    fn find(self, root: &mut Root<(), u32>) -> MutNode<'_> {
        match self {
            Self::Root => root.borrow_mut(),
            Self::ChildOfRoot(index) => {
                let internal = match root.borrow_mut().force() {
                    Leaf(_) => unreachable!("a root with children is internal"),
                    Internal(internal) => internal,
                };
                assert!(
                    index <= internal.len(),
                    "the root has a child at this edge"
                );
                // SAFETY: `new_edge` requires that `index` is at most
                // `internal.len()` -- this is checked by the assertion above.
                unsafe { Handle::new_edge(internal, index) }.descend()
            }
        }
    }
}

/// Inserts `inserted` at edge `position` of the leaf `node`, then checks that:
///
/// * The tree holds the values below `total` in order.
/// * The returned handle points to `inserted`.
fn insert_and_check(
    mut root: Root<(), u32>,
    node: Node,
    position: usize,
    inserted: u32,
    total: u32,
) {
    let (root_ref, mut dormant_root) = DormantMutRef::new(&mut root);
    let leaf = match node.find(root_ref).force() {
        Leaf(leaf) => leaf,
        Internal(_) => unreachable!("insertion starts at a leaf"),
    };
    assert!(position <= leaf.len(), "the leaf has an edge at this position");
    // SAFETY: `new_edge` requires that `position` is at most `leaf.len()` --
    // this is checked by the assertion above.
    let edge = unsafe { Handle::new_edge(leaf, position) };
    let handle = edge.insert_recursing((), inserted, Global, |split| {
        // SAFETY: `reborrow` requires that no reference to `root` that came
        // from `root_ref` is used again. `find` turned `root_ref` into node
        // handles, which point at the nodes rather than at `root`, so it's fine
        // that some are still in use. Adding a level above the old root keeps
        // them valid.
        let root = unsafe { dormant_root.reborrow() };
        root.push_internal_level(Global).push(
            split.kv.0,
            split.kv.1,
            split.right,
        );
    });
    soteria::assert(
        *handle.into_val_mut() == inserted,
        "the returned handle points to the new element",
    );

    assert_contents(&root, total, None);
    deallocate(root, total);
}

/// Removes the element at `position` of `node`, then checks that:
///
/// * The other values below `total` are still there in order.
/// * The returned edge is where the removed element was.
fn remove_and_check(
    mut root: Root<(), u32>,
    node: Node,
    position: usize,
    total: u32,
) {
    let (root_ref, mut dormant_root) = DormantMutRef::new(&mut root);
    let node = node.find(root_ref);
    assert!(position < node.len(), "the node has an element at this position");
    // SAFETY: `new_kv` requires that `position` is less than `node.len()` --
    // this is checked by the assertion above.
    let kv = unsafe { Handle::new_kv(node, position) };
    let expected = *kv.reborrow().into_kv().1;
    let ((_, removed), edge) = kv.remove_kv_tracking(
        || {
            // SAFETY: `reborrow` requires that no reference to `root` that came
            // from `root_ref` is used again. `find` turned `root_ref` into node
            // handles, which point at the nodes rather than at `root`. When
            // this runs, the only handle still in use is to a leaf. That leaf
            // is the empty root's only child, and popping the root keeps
            // handles to it valid.
            unsafe { dormant_root.reborrow() }.pop_internal_level(Global);
        },
        Global,
    );
    soteria::assert(removed == expected, "the right element was removed");
    match edge.next_kv() {
        Ok(after) => soteria::assert(
            *after.reborrow().into_kv().1 == removed + 1,
            "the returned edge is just before the next element",
        ),
        Err(_) => soteria::assert(
            removed + 1 == total,
            "the returned edge is last only if the last element was removed",
        ),
    }

    assert_contents(&root, total, Some(removed));
    deallocate(root, total - 1);
}

/// Builds a tree whose root has `parent_len` keys.
///
/// `child(index, next)` builds the child at each edge.
///
/// Values are taken from `next` in ascending order, by `child` as well as for
/// the root's keys.
fn parent_of(
    parent_len: usize,
    next: &mut u32,
    mut child: impl FnMut(usize, &mut u32) -> Root<(), u32>,
) -> Root<(), u32> {
    let mut root = child(0, next);
    let mut internal = root.push_internal_level(Global);
    for index in 1..=parent_len {
        let separator = *next;
        *next += 1;
        internal.push((), separator, child(index, next));
    }
    root
}

/// Returns any value below `n`, on a separate path for each value. That way the
/// returned number is concrete.
///
/// Soteria is far slower when a length or index is symbolic.
fn any_usize_below(n: usize) -> usize {
    let symbolic: usize = soteria::nondet_bytes();
    for concrete in 0..n {
        if symbolic == concrete {
            return concrete;
        }
    }
    soteria::assume(false);
    unreachable!("the assumption above ends this path")
}

/// Builds a leaf with `len` elements, taking ascending values from `next`.
fn leaf_of_len(len: usize, next: &mut u32) -> Root<(), u32> {
    let mut leaf = Root::new(Global);
    for _ in 0..len {
        // SAFETY: `Root::new` returns a leaf, and pushing elements doesn't
        // change that.
        unsafe { leaf.borrow_mut().cast_to_leaf_unchecked() }.push((), *next);
        *next += 1;
    }
    leaf
}

/// Checks that the tree contains exactly the values in `0..total`, in order,
/// except for `missing`.
fn assert_contents(root: &Root<(), u32>, total: u32, missing: Option<u32>) {
    let mut expected = 0;
    let mut edge = root.reborrow().first_leaf_edge();
    while let Ok(kv) = edge.next_kv() {
        if missing == Some(expected) {
            expected += 1;
        }
        soteria::assert(
            *kv.into_kv().1 == expected,
            "elements are in order, walking forward",
        );
        expected += 1;
        edge = kv.next_leaf_edge();
    }
    if missing == Some(expected) {
        expected += 1;
    }
    soteria::assert(expected == total, "no element was lost");

    // Walk backward as well, since that follows the parent links from the other
    // side.
    let mut edge = root.reborrow().last_leaf_edge();
    while let Ok(kv) = edge.next_back_kv() {
        expected -= 1;
        if missing == Some(expected) {
            expected -= 1;
        }
        soteria::assert(
            *kv.into_kv().1 == expected,
            "elements are in order, walking backward",
        );
        edge = kv.next_back_leaf_edge();
    }
    let first = if missing == Some(0) { 1 } else { 0 };
    soteria::assert(
        expected == first,
        "the backward walk reached every element",
    );
}

/// Frees every node of a tree that holds `total` elements.
fn deallocate(root: Root<(), u32>, total: u32) {
    let mut range = root.into_dying().full_range();
    for _ in 0..total {
        // SAFETY: `deallocating_next_unchecked` requires that there's another
        // element ahead, which hasn't been returned from the back. Every caller
        // has just checked with `assert_contents` that the tree holds `total`
        // elements. We call this `total` times on a new range, and only from
        // the front.
        unsafe { range.deallocating_next_unchecked(Global) };
    }
    range.deallocating_end(Global);
}
