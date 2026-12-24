// This file is derived from the Rust standard library. It comes from
// `library/alloc/src/collections/btree/remove.rs` in rust-lang/rust, at commit
// 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf (Rust 1.100.1), and has been
// modified by Oxide Computer Company.
//
// The Rust standard library is Copyright (c) The Rust Project Contributors,
// and is licensed under the MIT license or the Apache License, Version 2.0,
// at your option.

// The unsafe blocks in this file that came from std don't have safety comments
// yet. Remove this once they do.
#![expect(clippy::undocumented_unsafe_blocks)]

use super::{
    map::MIN_LEN,
    node::{ForceResult::*, Handle, LeftOrRight::*, NodeRef, Root, marker},
};
use crate::alloc::AllocatorClone;
use core::ptr;

impl<'a, K: 'a, V: 'a>
    Handle<NodeRef<marker::Mut<'a>, K, V, marker::LeafOrInternal>, marker::KV>
{
    /// Removes a key-value pair from the tree, and returns that pair, as well as
    /// the leaf edge corresponding to that former pair. It's possible this empties
    /// a root node that is internal, which the caller should pop from the map
    /// holding the tree. The caller should also decrement the map's length.
    pub(super) fn remove_kv_tracking<F: FnOnce(), A: AllocatorClone>(
        self,
        handle_emptied_internal_root: F,
        alloc: A,
    ) -> (
        (K, V),
        Handle<NodeRef<marker::Mut<'a>, K, V, marker::Leaf>, marker::Edge>,
    ) {
        match self.force() {
            Leaf(node) => {
                node.remove_leaf_kv(handle_emptied_internal_root, alloc)
            }
            Internal(node) => {
                node.remove_internal_kv(handle_emptied_internal_root, alloc)
            }
        }
    }
}

impl<'a, K: 'a, V: 'a>
    Handle<NodeRef<marker::Mut<'a>, K, V, marker::Leaf>, marker::KV>
{
    fn remove_leaf_kv<F: FnOnce(), A: AllocatorClone>(
        self,
        handle_emptied_internal_root: F,
        alloc: A,
    ) -> (
        (K, V),
        Handle<NodeRef<marker::Mut<'a>, K, V, marker::Leaf>, marker::Edge>,
    ) {
        let (old_kv, mut pos) = self.remove();
        let len = pos.reborrow().into_node().len();
        if len < MIN_LEN {
            let idx = pos.idx();
            // We have to temporarily forget the child type, because there is no
            // distinct node type for the immediate parents of a leaf.
            let new_pos = match pos.into_node().forget_type().choose_parent_kv()
            {
                Ok(Left(left_parent_kv)) => {
                    debug_assert!(
                        left_parent_kv.right_child_len() == MIN_LEN - 1
                    );
                    if left_parent_kv.can_merge() {
                        left_parent_kv.merge_tracking_child_edge(
                            Right(idx),
                            alloc.clone(),
                        )
                    } else {
                        debug_assert!(
                            left_parent_kv.left_child_len() > MIN_LEN
                        );
                        left_parent_kv.steal_left(idx)
                    }
                }
                Ok(Right(right_parent_kv)) => {
                    debug_assert!(
                        right_parent_kv.left_child_len() == MIN_LEN - 1
                    );
                    if right_parent_kv.can_merge() {
                        right_parent_kv
                            .merge_tracking_child_edge(Left(idx), alloc.clone())
                    } else {
                        debug_assert!(
                            right_parent_kv.right_child_len() > MIN_LEN
                        );
                        right_parent_kv.steal_right(idx)
                    }
                }
                // ignore-tidy-undocumented-unsafe
                Err(pos) => unsafe { Handle::new_edge(pos, idx) },
            };
            // SAFETY: `new_pos` is the leaf we started from or a sibling.
            pos = unsafe { new_pos.cast_to_leaf_unchecked() };

            // Only if we merged, the parent (if any) has shrunk, but skipping
            // the following step otherwise does not pay off in benchmarks.
            //
            // SAFETY: We won't destroy or rearrange the leaf where `pos` is at
            // by handling its parent recursively; at worst we will destroy or
            // rearrange the parent through the grandparent, thus change the
            // link to the parent inside the leaf.
            if let Ok(parent) =
                unsafe { pos.reborrow_mut() }.into_node().ascend()
                && !parent
                    .into_node()
                    .forget_type()
                    .fix_node_and_affected_ancestors(alloc)
            {
                handle_emptied_internal_root();
            }
        }
        (old_kv, pos)
    }
}

impl<'a, K: 'a, V: 'a>
    Handle<NodeRef<marker::Mut<'a>, K, V, marker::Internal>, marker::KV>
{
    fn remove_internal_kv<F: FnOnce(), A: AllocatorClone>(
        self,
        handle_emptied_internal_root: F,
        alloc: A,
    ) -> (
        (K, V),
        Handle<NodeRef<marker::Mut<'a>, K, V, marker::Leaf>, marker::Edge>,
    ) {
        // Remove an adjacent KV from its leaf and then put it back in place of
        // the element we were asked to remove. Prefer the left adjacent KV,
        // for the reasons listed in `choose_parent_kv`.
        let left_leaf_kv =
            self.left_edge().descend().last_leaf_edge().left_kv();
        // ignore-tidy-undocumented-unsafe
        let left_leaf_kv = unsafe { left_leaf_kv.ok().unwrap_unchecked() };
        let (left_kv, left_hole) =
            left_leaf_kv.remove_leaf_kv(handle_emptied_internal_root, alloc);

        // The internal node may have been stolen from or merged. Go back right
        // to find where the original KV ended up.
        // ignore-tidy-undocumented-unsafe
        let mut internal =
            unsafe { left_hole.next_kv().ok().unwrap_unchecked() };
        let old_kv = internal.replace_kv(left_kv.0, left_kv.1);
        let pos = internal.next_leaf_edge();
        (old_kv, pos)
    }
}

/// The maximum number of elements which can be removed in the first pass of
/// [`remove_kvs`].
///
/// This is computed such that the first pass always finds an element that isn't
/// being removed to swap each element being removed with.
///
/// For each element being removed that is in an internal node, the first pass
/// looks for the nearest element before it that isn't being removed, by walking
/// backward through the tree in order. If every element before it is being
/// removed, the first pass walks forward instead. It swaps the two elements,
/// and if the element being removed is still in an internal node, it walks
/// again from the new position, in the same direction.
///
/// What happens if we attempt to remove more than `PASS_1_MAX` elements? We can
/// get stuck in infinite loops. For example, with `B` = 2 (so `MIN_LEN` is 1),
/// consider removing 2, 3, 5 and 6 from this tree:
///
/// ```text
///         [3  6]
///        /   |   \
///     [2]   [5]   [7]
/// ```
///
/// First, 3 is swapped with 7, the nearest element after it that isn't being
/// removed. This moves 3 into a leaf:
///
/// ```text
///         [7  6]
///        /   |   \
///     [2]   [5]   [3]
/// ```
///
/// Next, 6 is swapped with 7, the nearest element before it that isn't being
/// removed:
///
/// ```text
///         [6  7]
///        /   |   \
///     [2]   [5]   [3]
/// ```
///
/// 6 is still in an internal node. Every element before it is being removed, so
/// the walk switches to going forward, and 6 is swapped with 7 again:
///
/// ```text
///         [7  6]
///        /   |   \
///     [2]   [5]   [3]
/// ```
///
/// And this would loop forever. (We mark this case as unreachable so it will
/// panic instead, but this proof assumes that we don't do that.)
///
/// To see why removing up to and including `3 * MIN_LEN` elements will never
/// cause such an infinite loop, we show that if an infinite loop occurs, the
/// number of elements being removed must be at least `3 * MIN_LEN + 1`.
///
/// Suppose that we get into an infinite loop for some element:
///
/// * During the backward walk, we reach the start of the tree with the element
///   at position `Y`.
///
/// * During the forward walk, we reach the end of the tree with the element
///   at position `X`.
///
/// Observe immediately that:
///
/// * Both `X` and `Y` are in internal (non-leaf) nodes. (If they were leaf
///   nodes, our search would have been successful.)
/// * Every element before `Y` and every element after `X` is being removed.
///   (If they weren't being removed, we'd have swapped them and continued the
///   walk.)
///
/// There are two cases:
///
/// * If `X` is the same as `Y`, every element in the tree is being removed.
///   [`remove_kvs`] requires the tree to contain more than `N` elements, so this
///   can't happen.
///
/// * Otherwise, `X` is after `Y`. We count the number of elements being
///   removed.
///
///   1. Once the backward walk reaches the start of the tree, pass 1 only walks
///      forward, so the element only moves forward from `Y`. In the example,
///      `Y` is `root[0]`, and `X` is `root[1]`.
///
///   2. Every element in a leaf between `Y` and `X` is being removed. Each
///      forward move goes from the element's position to the nearest element
///      after it that isn't being removed, so every element in between is
///      being removed. The element that isn't being removed is never in a
///      leaf, because if it were, the swap would move the element being
///      removed into that leaf, and pass 1 would stop. So between `Y` and `X`,
///      the only elements that aren't being removed are in internal nodes.
///
///   3. An element in an internal (non-leaf) node is immediately after the last
///      leaf of the subtree to its left, and immediately before the first leaf of
///      the subtree to its right. Since `Y` and `X` are in internal nodes, there
///      are three leaves whose elements we know the position of:
///
///      * Every element of the leaf just before `Y` comes before `Y`. In the
///        example, this is `[2]`.
///      * Every element of the leaf just after `Y` comes between `Y` and `X`.
///        This leaf ends before `X`, because `X` is in an internal node after
///        `Y`. In the example, this is `[5]`.
///      * Every element of the leaf just after `X` comes after `X`. In the
///        example, this is `[3]`.
///
///   4. Every element in these three leaves is being removed. For the first
///      and the last leaf, that's because every element before `Y` and after
///      `X` is being removed. For the middle leaf, it's because of step 2.
///
///   5. Pass 1 only swaps elements, so every leaf still contains at least
///      `MIN_LEN` elements. The three leaves therefore contain at least
///      `3 * MIN_LEN` elements being removed. Including the element itself, at
///      least `3 * MIN_LEN + 1` elements are being removed.
///
/// So when at most `3 * MIN_LEN` elements are being removed, the first pass
/// never gets stuck in an infinite loop. This limit is safe, but it might not
/// be the smallest one (i.e., removing `3 * MIN_LEN + 1` elements doesn't always
/// get stuck like this).
///
/// Is this limit fundamental? Not at all — it is an artifact of our
/// implementation, not a fundamental property of B-trees that you can't remove
/// more than these many elements at the same time. For example, we could remove
/// elements in rounds, such that we detect such infinite loops, not remove such
/// elements for now, then come back and do an iteration. But that seems
/// unnecessarily complicated, and for real-world nodes (B = 6) the controlling
/// limit is `PASS_3_MAX` anyway.
const PASS_1_MAX: usize = 3 * MIN_LEN;

/// The maximum number of elements which can be removed in the third pass of
/// [`remove_kvs`].
///
/// This is computed such that after merging, a leaf is never underfull. The
/// existing rebalancing code relies on this invariant being upheld.
///
/// When two leaves are merged, the merged leaf contains:
///
/// * Elements still remaining in the first leaf, which started with at least
///   `MIN_LEN` elements.
/// * Elements still remaining in the second leaf, which also started with at
///   least `MIN_LEN` elements.
/// * One element from their parent.
///
/// In the worst case, all `N` elements are removed from this pair of leaves. It
/// is impossible to remove more elements from a leaf than it contains, so the
/// number of elements remaining across the two leaves is at least `max(2 *
/// MIN_LEN - N, 0)`. Therefore, the merged leaf contains at least `max(2 *
/// MIN_LEN - N, 0) + 1` elements.
///
/// The invariant that we need to uphold is that the merged leaf contains at
/// least `MIN_LEN` elements, or in other words that the following inequality is
/// true:
///
/// ```text
/// max(2 * MIN_LEN - N, 0) + 1 >= MIN_LEN
/// ```
///
/// * If `MIN_LEN` is 1, this is always true (intuitively, the element from the
///   parent is enough on its own), so there is no limit.
/// * Otherwise, rearranging the terms in the inequality, we get
///   `N <= MIN_LEN + 1`.
///
/// With the usual `B` of 6, `MIN_LEN` is 5, so `PASS_3_MAX` is 6.
///
/// Is this limit fundamental? Just like [`PASS_1_MAX`], not at all -- it is an
/// artifact of our implementation, not a fundamental property of B-trees. Just
/// like with pass 1, we could do this in multiple rounds. But that doesn't
/// really seem necessary -- `iddqd` isn't going to remove more than 3 elements
/// at once. (We could change this in the future if we really need to.)
const PASS_3_MAX: usize = if MIN_LEN == 1 { usize::MAX } else { MIN_LEN + 1 };

/// The maximum number of elements that `remove_kvs` can remove in one call.
/// This is the minimum of `PASS_1_MAX` and `PASS_3_MAX`.
///
/// With the usual `B` of 6, this is the value from `PASS_3_MAX`, or 6.
///
/// With small nodes, `MIN_LEN` is 1, so this is the value from `PASS_1_MAX`, or
/// 3.
pub(super) const REMOVE_KVS_LIMIT: usize =
    if PASS_1_MAX < PASS_3_MAX { PASS_1_MAX } else { PASS_3_MAX };

/// Removes and returns `N` distinct key-value pairs from the same tree.
///
/// This doesn't compare keys or call user code in general, though it does free
/// nodes which calls the global allocator.
///
/// # How it works
///
/// This algorithm works in three passes. It's easiest to explain this with an
/// example. Let's say that `B` is 2 (each node contains between 1 and 3
/// elements, inclusive) for this tree:
///
/// ```text
///               [4  6*  8]
///              /   |   |   \
///       [1 2 3]  [5*]  [7]  [9 10]
/// ```
///
/// And let's say that we'd like to remove 5 and 6.
///
/// ## Pass 1: Move the elements to remove into leaf nodes
///
/// If an element is in an internal node, we have to move it into a leaf node by
/// swapping it with the nearest key-value pair before this one (or if there
/// aren't any, after it) that aren't also about to be removed. We have to
/// repeat this process until the element is in a leaf node.
///
/// In the above example, 5 is already a leaf node. But 6 is not, so we swap it
/// with the nearest node before it that is not going to be removed. In this
/// case, that is 4. So we get:
///
/// ```text
///                [6*  4  8]
///              /   |   |   \
///       [1 2 3]  [5*]  [7]  [9 10]
/// ```
///
/// (Note that at this point the tree is out of order. This is temporary! The
/// elements that are _not_ intended to be removed are still in the correct
/// order.)
///
/// 6 is still not at a leaf node, so we swap it again, this time with 3:
///
/// ```text
///                [3  4  8]
///              /   |   |   \
///       [1 2 6*]  [5*]  [7]  [9 10]
/// ```
///
/// All nodes to be removed are now at leaf positions.
///
/// ## Pass 2: Remove elements from leaf nodes
///
/// This pass is pretty straightforward: remove the elements from their leaf
/// nodes. After that is done, the tree is now:
///
/// ```text
///                [3  4  8]
///              /   |   |   \
///         [1 2]   [ ]  [7]  [9 10]
/// ```
///
/// The nodes are back in order (which is good) but we now have a different tree
/// invariant violated: the node that used to contain 5 is empty, and each node
/// must contain at least `MIN_LEN` (here, 1) elements.
///
/// ## Pass 3: Fix the tree
///
/// This pass restores the `MIN_LEN` invariant by merging nodes as needed. This
/// reuses std's code to merge leaves after one element is removed, so we do not
/// go into great detail here. The final result is:
///
/// ```text
///               [4  8]
///              /   |   \
///       [1 2 3]   [7]   [9 10]
/// ```
///
///
/// # Safety
///
/// 1. `to_remove` must point to distinct key-value pairs in the same tree.
/// 2. No reference into the tree obtained some other way, including the search
///    that produces `to_remove`, is used during this call.
/// 3. The tree must have more than `N` elements. (The caller should handle the
///    case where the entire tree is removed separately.)
/// 4. `root` must be the root of the tree that `to_remove` points into.
pub(super) unsafe fn remove_kvs<K, V, A: AllocatorClone, const N: usize>(
    mut to_remove: [Handle<
        NodeRef<marker::DormantMut, K, V, marker::LeafOrInternal>,
        marker::KV,
    >; N],
    root: &mut Root<K, V>,
    alloc: A,
) -> [(K, V); N] {
    const {
        assert!(
            N <= REMOVE_KVS_LIMIT,
            "too many entries for remove_kvs with this node size"
        )
    };

    // Pass 1: move the elements to remove into leaf nodes.
    for i in 0..N {
        let mut direction = Direction::Backward;
        loop {
            // SAFETY: `Handle::awaken_in`'s obligations, for `to_remove[i]`:
            //
            // 1. `to_remove[i]` points into the tree that `root` owns. The
            //    caller guarantees this for the handles it passes in (points
            //    1 and 4), and a handle replaced below is always replaced with
            //    `kept`, which is in the same tree.
            // 2. The node is still allocated, because pass 1 only swaps elements
            //    and doesn't free any node.
            // 3. The caller guarantees that no reference into the tree obtained
            //    some other way is used during this call (point 2).
            // 4. The index is in bounds. Swapping elements doesn't change any
            //    node's length, and `kept` is a handle to an element that the
            //    walk just found.
            let removing = unsafe { to_remove[i].awaken_in(root) };
            let removing = match removing.force() {
                Leaf(_) => break,
                Internal(internal_kv) => internal_kv,
            };
            let Some(kept) = nearest_kept(removing, direction, &to_remove)
            else {
                match direction {
                    Direction::Backward => {
                        direction = Direction::Forward;
                        continue;
                    }
                    // See `PASS_1_MAX` for why this is unreachable, given
                    // the `const` assert above.
                    Direction::Forward => unreachable!(
                        "pass 1 can't get into an infinite loop if at most \
                         PASS_1_MAX elements are being removed"
                    ),
                }
            };
            let kept = kept.into_dormant_mut();
            // SAFETY: Going through `swap_kvs_in`'s obligations, for
            // `to_remove[i]` and `kept`:
            //
            // 1. Both point into the tree that `root` owns: `to_remove[i]` as for
            //    the `awaken_in` call above, and `kept` because the walk found
            //    it in that tree.
            // 2. Both nodes are still allocated, because pass 1 doesn't free any
            //    nodes.
            // 3. Both indexes are in bounds: `to_remove[i]`'s as for the
            //    `awaken_in` call above, and `kept`'s because it's a handle to
            //    an element that the walk just found.
            // 4. The caller guarantees that no reference into the tree obtained
            //    some other way is used during this call (point 2). The walk's
            //    `Immut` handles borrow `root`, so the borrow checker makes
            //    sure they're gone before `swap_kvs_in` borrows it mutably.
            unsafe { to_remove[i].swap_kvs_in(&kept, root) };
            to_remove[i] = kept;
        }
    }

    // Pass 2: remove the elements from the tree.
    let mut removed: [Option<(K, V)>; N] = [const { None }; N];
    // This is the list of leaves to check in pass 3.
    let mut leaves_to_check: [Option<
        NodeRef<marker::DormantMut, K, V, marker::Leaf>,
    >; N] = [const { None }; N];
    for i in 0..N {
        // Remove the element and put it in `removed`.
        //
        // SAFETY: Going through `Handle::awaken_mut_in`'s obligations, for
        // `to_remove[i]`:
        //
        // 1. `to_remove[i]` points into the tree that `root` owns, as in pass
        //    1. That pass only swapped elements, so the handles still point
        //    into the same tree.
        // 2. The node is still allocated. Neither pass 1 nor the removals in
        //    pass 2 free any nodes.
        // 3. The caller guarantees that no reference into the tree obtained
        //    some other way is used during this call (point 2).
        // 4. The index is in bounds. Pass 1 didn't change any node's length.
        //    Each earlier removal in pass 2 shortened one leaf by one element,
        //    and the fixup below moved every later handle in that leaf past the
        //    removed element down by one. The handles point to different
        //    elements (point 1, and `kept` is not one of `to_remove` by
        //    definition), so no later handle points to a removed element.
        let removing = unsafe { to_remove[i].awaken_mut_in(root) };
        let removing = match removing.force() {
            Leaf(leaf_kv) => leaf_kv,
            Internal(_) => {
                unreachable!("pass 1 moved every element to remove to a leaf")
            }
        };
        let removed_idx = removing.idx();
        let (kv, hole) = removing.remove();
        removed[i] = Some(kv);
        // The leaf is made dormant immediately so that nothing woken from
        // `to_remove[i]` is in use when the loop below reads a later handle's
        // node. (With debug assertions on, `Handle::new_kv` reads the node's
        // length.)
        let leaf = hole.into_node().dormant();

        // Shift subsequent elements in the same node to the left by 1.
        // This loop only looks at the later handles' node addresses and
        // indexes, and doesn't wake them.
        for later in &mut to_remove[i + 1..] {
            let later_idx = later.idx();
            if later.is_in_node(&leaf) && later_idx > removed_idx {
                // SAFETY: A dormant handle doesn't have a destructor, so
                // copying it is fine, and the copy replaces the original.
                // `later_idx` was in bounds before the removal and is greater
                // than `removed_idx`, so `later_idx - 1` is in bounds now.
                *later = unsafe {
                    Handle::new_kv(ptr::read(later).into_node(), later_idx - 1)
                };
            }
        }

        // Add to leaves_to_check if it's not already present. N is small so a
        // linear scan is fine.
        if !leaves_to_check[..i]
            .iter()
            .flatten()
            .any(|earlier| earlier.is_same_node(&leaf))
        {
            leaves_to_check[i] = Some(leaf);
        }
    }

    // Pass 3: fix the leaves to restore the `MIN_LEN` invariant.
    //
    // Fixing a leaf can only touch one or more of the following:
    //
    // 1. The leaf itself.
    // 2. The sibling it is merged with or elements are stolen from.
    // 3. The internal nodes above 1 and 2.
    //
    // Fixing a leaf can cause at most one leaf to be freed: the right-hand leaf
    // of a merge. So before making each fix, the loop below checks whether the
    // fix will merge away a later leaf in `leaves_to_check`. If so, it removes
    // that leaf from the list. (If the leaf being fixed is itself the
    // right-hand leaf of a merge, it has already been taken out of the list.)
    for i in 0..N {
        let Some(leaf) = leaves_to_check[i].take() else { continue };
        // SAFETY: Going through `NodeRef::awaken_mut_in`'s obligations.
        //
        // 1. `leaf` is a leaf of the tree that `root` owns. Pass 2 recorded it
        //    when it removed an element from it, and fixes only rearrange this
        //    tree.
        // 2. The leaf is still allocated. A fix frees at most the right-hand
        //    leaf of a merge, and if that does happen, the loop removes that leaf
        //    from `leaves_to_check` before the fix, as explained above. Popping
        //    the root frees an internal node, not a leaf.
        // 3. The caller guarantees that no reference into the tree obtained some
        //    other way is used during this call (point 2).
        let leaf_mut = unsafe { leaf.awaken_mut_in(root) };
        if leaf_mut.reborrow().ascend().is_err() {
            // A root leaf is allowed to be underfull or empty.
            continue;
        }
        if leaf_mut.len() < MIN_LEN
            && let Ok(Left(context) | Right(context)) =
                leaf_mut.forget_type().choose_parent_kv()
            && context.can_merge()
        {
            for later in &mut leaves_to_check[i + 1..] {
                if later
                    .as_ref()
                    .is_some_and(|later| context.is_right_child(later))
                {
                    // This leaf is about to be merged into `leaf` and
                    // freed. Remove it from `leaves_to_check` as explained
                    // above.
                    //
                    // We do not need to iterate merges until a fixpoint
                    // because the merged leaf has at least `MIN_LEN`
                    // elements. See the documentation for `PASS_3_MAX`.
                    *later = None;
                }
            }
        }
        // SAFETY: `NodeRef::awaken_mut_in`'s obligations, for `leaf`:
        //
        // 1-3. As above. Choosing a sibling with `choose_parent_kv` doesn't
        //      change the tree.
        let leaf_mut = unsafe { leaf.awaken_mut_in(root) };
        if !leaf_mut
            .forget_type()
            .fix_node_and_affected_ancestors(alloc.clone())
        {
            root.pop_internal_level(alloc.clone());
        }
    }

    removed.map(|kv| kv.expect("pass 2 removed every element to remove"))
}

#[derive(Clone, Copy)]
enum Direction {
    Backward,
    Forward,
}

/// Walks in order from a key-value pair in an internal node, not including
/// itself, and returns the first key-value pair that isn't one of `to_remove`.
///
/// Returns `None` if the walk reaches the end of the tree.
fn nearest_kept<'r, K: 'r, V: 'r, const N: usize>(
    from: Handle<
        NodeRef<marker::Immut<'r>, K, V, marker::Internal>,
        marker::KV,
    >,
    direction: Direction,
    to_remove: &[Handle<
        NodeRef<marker::DormantMut, K, V, marker::LeafOrInternal>,
        marker::KV,
    >; N],
) -> Option<
    Handle<
        NodeRef<marker::Immut<'r>, K, V, marker::LeafOrInternal>,
        marker::KV,
    >,
> {
    let mut edge = match direction {
        Direction::Backward => from.left_edge().descend().last_leaf_edge(),
        Direction::Forward => from.right_edge().descend().first_leaf_edge(),
    };
    loop {
        let kv = match direction {
            Direction::Backward => edge.next_back_kv(),
            Direction::Forward => edge.next_kv(),
        }
        .ok()?;
        if !to_remove.iter().any(|handle| handle.is_same_kv(&kv)) {
            return Some(kv);
        }
        edge = match direction {
            Direction::Backward => kv.next_back_leaf_edge(),
            Direction::Forward => kv.next_leaf_edge(),
        };
    }
}
