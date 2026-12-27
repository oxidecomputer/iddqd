// This file is derived from the Rust standard library. It comes from
// `library/alloc/src/collections/btree/navigate.rs` in rust-lang/rust, at commit
// 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf (Rust 1.100.1), and has been
// modified by Oxide Computer Company.
//
// The Rust standard library is Copyright (c) The Rust Project Contributors,
// and is licensed under the MIT license or the Apache License, Version 2.0,
// at your option.

// The unsafe blocks in this file that came from std don't have safety comments
// yet. Remove this once they do.
#![expect(clippy::undocumented_unsafe_blocks)]

use super::node::{ForceResult::*, Handle, NodeRef, marker};
use crate::alloc::AllocatorClone;
use core::{cmp::Ordering, hint, ptr};

// `front` and `back` are always both `None` or both `Some`.
//
// Iteration never returns the same element twice. `front` only moves forward
// and `back` only moves backward, and iteration stops once they're on the same
// leaf edge. `range_search` creates `front` at or before `back`, and each gap
// between two neighboring elements has exactly one leaf edge, so the two always
// end up meeting and don't cross each other.
//
// This invariant holds because the fields are private to this module, and only
// these functions build a `LeafRange`:
//
// * `none` and `default` build an empty range.
// * `clone` copies an existing range.
// * `range_search` creates `front` at or before `back`, as described above.
// * `range_search_valmut` uses the two edges that `range_search` returns.
// * `split_off_front_while` cuts a range in two at a leaf edge that iterating
//   from `front` reaches, so the edge is between `front` and `back`.
// * `split_off_back_while` does the same, iterating from `back`.
//
// Unsafe code relies on the invariant, so a new constructor has to maintain it
// as well.
pub(super) struct LeafRange<BorrowType, K, V> {
    front:
        Option<Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge>>,
    back: Option<Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge>>,
}

impl<'a, K: 'a, V: 'a> Clone for LeafRange<marker::Immut<'a>, K, V> {
    fn clone(&self) -> Self {
        LeafRange { front: self.front, back: self.back }
    }
}

impl<B, K, V> Default for LeafRange<B, K, V> {
    fn default() -> Self {
        LeafRange { front: None, back: None }
    }
}

impl<BorrowType, K, V> LeafRange<BorrowType, K, V> {
    pub(super) fn none() -> Self {
        LeafRange { front: None, back: None }
    }

    fn is_empty(&self) -> bool {
        self.front == self.back
    }
}

impl<'a, K: 'a, V: 'a> LeafRange<marker::Immut<'a>, K, V> {
    #[inline]
    pub(super) fn next_checked(&mut self) -> Option<(&'a K, &'a V)> {
        self.perform_next_checked(|kv| kv.into_kv())
    }

    #[inline]
    pub(super) fn next_back_checked(&mut self) -> Option<(&'a K, &'a V)> {
        self.perform_next_back_checked(|kv| kv.into_kv())
    }

    /// Removes the longest prefix for which `pred` returns true for every
    /// element, and returns it as its own range.
    ///
    /// If `pred` panics, `self` is left unchanged.
    pub(super) fn split_off_front_while<F>(&mut self, mut pred: F) -> Self
    where
        F: FnMut(&'a K, &'a V) -> bool,
    {
        let mut cursor = self.clone();
        let mut split = self.front;
        while let Some((k, v)) = cursor.next_checked() {
            if !pred(k, v) {
                break;
            }
            split = cursor.front;
        }

        let prefix = LeafRange { front: self.front, back: split };
        self.front = split;
        prefix
    }

    /// Removes the longest suffix for which `pred` returns true for every
    /// element, and returns it as its own range.
    ///
    /// `pred` is called with elements in reverse order. If `pred` panics, `self`
    /// is left unchanged.
    pub(super) fn split_off_back_while<F>(&mut self, mut pred: F) -> Self
    where
        F: FnMut(&'a K, &'a V) -> bool,
    {
        let mut cursor = self.clone();
        let mut split = self.back;
        while let Some((k, v)) = cursor.next_back_checked() {
            if !pred(k, v) {
                break;
            }
            split = cursor.back;
        }

        let suffix = LeafRange { front: split, back: self.back };
        self.back = split;
        suffix
    }
}

impl<'a, K, V> LeafRange<marker::ValMut<'a>, K, V> {
    #[inline]
    pub(super) fn next_checked(&mut self) -> Option<(&'a K, &'a mut V)> {
        self.perform_next_checked(|kv| {
            // SAFETY: `kv` is the handle for the element just after `front`;
            // `perform_next_checked` still needs it to move `front` past that
            // element. `ptr::read` copies the handle so the copy can be turned
            // into a `&mut V`, while the original handle is only used to
            // navigate the tree and never turned into another reference to the
            // same memory.
            //
            // Could we return mutable references to the same memory twice? No,
            // because after this closure returns, `perform_next_checked` sets
            // `front` to the leaf edge after the element. As explained in the
            // comment on `LeafRange`, `back` never points to the element
            // either.
            //
            // What about the lifetime of the mutable borrow? `&mut` can live
            // for `'a` because the tree is borrowed uniquely for `'a`. The only
            // non-empty `ValMut` ranges come from `range_search_valmut`, which
            // takes the root by `&'a mut`.
            unsafe { ptr::read(kv) }.into_kv_valmut()
        })
    }

    #[inline]
    pub(super) fn next_back_checked(&mut self) -> Option<(&'a K, &'a mut V)> {
        self.perform_next_back_checked(|kv| {
            // SAFETY: The same arguments as `next_checked`, with the roles of
            // `front` and `back` swapped.
            unsafe { ptr::read(kv) }.into_kv_valmut()
        })
    }
}

impl<BorrowType: marker::BorrowType, K, V> LeafRange<BorrowType, K, V> {
    /// If possible, extract some result from the following KV and move to the edge beyond it.
    fn perform_next_checked<F, R>(&mut self, f: F) -> Option<R>
    where
        F: Fn(
            &Handle<
                NodeRef<BorrowType, K, V, marker::LeafOrInternal>,
                marker::KV,
            >,
        ) -> R,
    {
        if self.is_empty() {
            None
        } else {
            super::mem::replace(self.front.as_mut().unwrap(), |front| {
                let kv = front.next_kv().ok().unwrap();
                let result = f(&kv);
                (kv.next_leaf_edge(), Some(result))
            })
        }
    }

    /// If possible, extract some result from the preceding KV and move to the edge beyond it.
    fn perform_next_back_checked<F, R>(&mut self, f: F) -> Option<R>
    where
        F: Fn(
            &Handle<
                NodeRef<BorrowType, K, V, marker::LeafOrInternal>,
                marker::KV,
            >,
        ) -> R,
    {
        if self.is_empty() {
            None
        } else {
            super::mem::replace(self.back.as_mut().unwrap(), |back| {
                let kv = back.next_back_kv().ok().unwrap();
                let result = f(&kv);
                (kv.next_back_leaf_edge(), Some(result))
            })
        }
    }
}

enum LazyLeafHandle<BorrowType, K, V> {
    Root(NodeRef<BorrowType, K, V, marker::LeafOrInternal>), // not yet descended
    Edge(Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge>),
}

impl<'a, K: 'a, V: 'a> Clone for LazyLeafHandle<marker::Immut<'a>, K, V> {
    fn clone(&self) -> Self {
        match self {
            LazyLeafHandle::Root(root) => LazyLeafHandle::Root(*root),
            LazyLeafHandle::Edge(edge) => LazyLeafHandle::Edge(*edge),
        }
    }
}

// `front` and `back` are always both `None` or both `Some`.
pub(super) struct LazyLeafRange<BorrowType, K, V> {
    front: Option<LazyLeafHandle<BorrowType, K, V>>,
    back: Option<LazyLeafHandle<BorrowType, K, V>>,
}

impl<B, K, V> Default for LazyLeafRange<B, K, V> {
    fn default() -> Self {
        LazyLeafRange { front: None, back: None }
    }
}

impl<'a, K: 'a, V: 'a> Clone for LazyLeafRange<marker::Immut<'a>, K, V> {
    fn clone(&self) -> Self {
        LazyLeafRange { front: self.front.clone(), back: self.back.clone() }
    }
}

impl<BorrowType, K, V> LazyLeafRange<BorrowType, K, V> {
    pub(super) fn none() -> Self {
        LazyLeafRange { front: None, back: None }
    }
}

impl<'a, K, V> LazyLeafRange<marker::Immut<'a>, K, V> {
    #[inline]
    pub(super) unsafe fn next_unchecked(&mut self) -> (&'a K, &'a V) {
        // SAFETY: Upheld by caller.
        unsafe { self.init_front().unwrap().next_unchecked() }
    }

    #[inline]
    pub(super) unsafe fn next_back_unchecked(&mut self) -> (&'a K, &'a V) {
        // SAFETY: Upheld by caller.
        unsafe { self.init_back().unwrap().next_back_unchecked() }
    }
}

impl<'a, K, V> LazyLeafRange<marker::ValMut<'a>, K, V> {
    #[inline]
    pub(super) unsafe fn next_unchecked(&mut self) -> (&'a K, &'a mut V) {
        // SAFETY: Upheld by caller.
        unsafe { self.init_front().unwrap().next_unchecked() }
    }

    #[inline]
    pub(super) unsafe fn next_back_unchecked(&mut self) -> (&'a K, &'a mut V) {
        // SAFETY: Upheld by caller.
        unsafe { self.init_back().unwrap().next_back_unchecked() }
    }
}

impl<K, V> LazyLeafRange<marker::Dying, K, V> {
    fn take_front(
        &mut self,
    ) -> Option<Handle<NodeRef<marker::Dying, K, V, marker::Leaf>, marker::Edge>>
    {
        match self.front.take()? {
            LazyLeafHandle::Root(root) => Some(root.first_leaf_edge()),
            LazyLeafHandle::Edge(edge) => Some(edge),
        }
    }

    #[inline]
    pub(super) unsafe fn deallocating_next_unchecked<A: AllocatorClone>(
        &mut self,
        alloc: A,
    ) -> Handle<NodeRef<marker::Dying, K, V, marker::LeafOrInternal>, marker::KV>
    {
        debug_assert!(self.front.is_some());
        let front = self.init_front().unwrap();
        // ignore-tidy-undocumented-unsafe
        unsafe { front.deallocating_next_unchecked(alloc) }
    }

    #[inline]
    pub(super) unsafe fn deallocating_next_back_unchecked<A: AllocatorClone>(
        &mut self,
        alloc: A,
    ) -> Handle<NodeRef<marker::Dying, K, V, marker::LeafOrInternal>, marker::KV>
    {
        debug_assert!(self.back.is_some());
        let back = self.init_back().unwrap();
        // ignore-tidy-undocumented-unsafe
        unsafe { back.deallocating_next_back_unchecked(alloc) }
    }

    #[inline]
    pub(super) fn deallocating_end<A: AllocatorClone>(&mut self, alloc: A) {
        if let Some(front) = self.take_front() {
            front.deallocating_end(alloc)
        }
    }
}

impl<BorrowType: marker::BorrowType, K, V> LazyLeafRange<BorrowType, K, V> {
    fn init_front(
        &mut self,
    ) -> Option<
        &mut Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge>,
    > {
        if let Some(LazyLeafHandle::Root(root)) = &self.front {
            // ignore-tidy-undocumented-unsafe
            self.front = Some(LazyLeafHandle::Edge(
                unsafe { ptr::read(root) }.first_leaf_edge(),
            ));
        }
        match &mut self.front {
            None => None,
            Some(LazyLeafHandle::Edge(edge)) => Some(edge),
            // SAFETY: the code above would have replaced it.
            Some(LazyLeafHandle::Root(_)) => unsafe {
                hint::unreachable_unchecked()
            },
        }
    }

    fn init_back(
        &mut self,
    ) -> Option<
        &mut Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge>,
    > {
        if let Some(LazyLeafHandle::Root(root)) = &self.back {
            // ignore-tidy-undocumented-unsafe
            self.back = Some(LazyLeafHandle::Edge(
                unsafe { ptr::read(root) }.last_leaf_edge(),
            ));
        }
        match &mut self.back {
            None => None,
            Some(LazyLeafHandle::Edge(edge)) => Some(edge),
            // SAFETY: the code above would have replaced it.
            Some(LazyLeafHandle::Root(_)) => unsafe {
                hint::unreachable_unchecked()
            },
        }
    }
}

fn full_range<BorrowType: marker::BorrowType, K, V>(
    root1: NodeRef<BorrowType, K, V, marker::LeafOrInternal>,
    root2: NodeRef<BorrowType, K, V, marker::LeafOrInternal>,
) -> LazyLeafRange<BorrowType, K, V> {
    LazyLeafRange {
        front: Some(LazyLeafHandle::Root(root1)),
        back: Some(LazyLeafHandle::Root(root2)),
    }
}

impl<'a, K: 'a, V: 'a>
    NodeRef<marker::Immut<'a>, K, V, marker::LeafOrInternal>
{
    /// Finds the pair of leaf edges delimiting a specific range in a tree.
    ///
    /// The result is meaningful only if the tree is ordered consistently with
    /// `cmp`. In that case, the result is empty exactly when no element is in
    /// the range.
    ///
    /// Whatever `cmp` returns, the result is either empty (`front` and `back`
    /// both `None`), or `front` is strictly before `back`. In the second case,
    /// calls to `next_checked` and `next_back_checked` eventually bring the two
    /// to the same edge, after returning exactly the elements between them.
    pub(super) fn range_search<F>(
        self,
        mut cmp: F,
    ) -> LeafRange<marker::Immut<'a>, K, V>
    where
        F: FnMut(&'a V) -> Ordering,
    {
        match self.search_tree_for_bifurcation(&mut cmp) {
            Err(_) => LeafRange::none(),
            // `search_tree_for_bifurcation` walks down from the root, following
            // the edge the start search picks and the edge the end search
            // picks. It stops at the first node where those are different
            // edges, and returns `Ok` only then. At that node, the start edge
            // is always to the left of the end edge, whatever `cmp` returns,
            // because the end search only scans the elements after the one the
            // start search stopped at.
            //
            // From that node, the front only goes down through the start edge,
            // and the back only goes down through the end edge. In the tree's
            // order, every element under the start edge comes before every
            // element under the end edge, so the front ends up strictly before
            // the back.
            //
            // (A lawless comparator can change which elements end up between
            // the front and the back, but it cannot violate the front < back
            // invariant.)
            Ok((node, lower_edge_idx, upper_edge_idx)) => {
                // SAFETY: `search_tree_for_bifurcation` returns valid edge
                // indexes for `node`.
                let mut lower_edge =
                    unsafe { Handle::new_edge(node, lower_edge_idx) };
                // SAFETY: As above.
                let mut upper_edge =
                    unsafe { Handle::new_edge(node, upper_edge_idx) };
                loop {
                    match (lower_edge.force(), upper_edge.force()) {
                        (Leaf(f), Leaf(b)) => {
                            return LeafRange { front: Some(f), back: Some(b) };
                        }
                        (Internal(f), Internal(b)) => {
                            lower_edge =
                                f.descend().find_lower_bound_edge(&mut cmp);
                            upper_edge =
                                b.descend().find_upper_bound_edge(&mut cmp);
                        }
                        _ => unreachable!("BTreeMap has different depths"),
                    }
                }
            }
        }
    }

    /// Finds the pair of leaf edges delimiting an entire tree.
    pub(super) fn full_range(self) -> LazyLeafRange<marker::Immut<'a>, K, V> {
        full_range(self, self)
    }
}

impl<'a, K: 'a, V: 'a>
    NodeRef<marker::ValMut<'a>, K, V, marker::LeafOrInternal>
{
    /// Splits a unique reference into a pair of leaf edges delimiting the full range of the tree.
    /// The results are non-unique references allowing mutation (of values only), so must be used
    /// with care.
    pub(super) fn full_range(self) -> LazyLeafRange<marker::ValMut<'a>, K, V> {
        // SAFETY: We duplicate the root NodeRef here -- we will never visit the
        // same KV twice, and never end up with overlapping value references.
        let self2 = unsafe { ptr::read(&self) };
        full_range(self, self2)
    }
}

impl<K, V> NodeRef<marker::Owned, K, V, marker::LeafOrInternal> {
    /// Finds the pair of leaf edges delimiting a range, like the `Immut`
    /// `range_search`, and returns them as a `ValMut` range for `range_mut`.
    ///
    /// Note that `cmp` is higher-ranked so it can't hold on to the references
    /// it's given (this prevents overlapping shared and mutable borrows of the
    /// same memory).
    pub(super) fn range_search_valmut<'a, F>(
        &'a mut self,
        cmp: F,
    ) -> LeafRange<marker::ValMut<'a>, K, V>
    where
        F: FnMut(&V) -> Ordering,
    {
        let LeafRange { front, back } = self.reborrow().range_search(cmp);
        // Both handles below are turned into `ValMut`, and each of them can
        // hand out `&mut V`. As explained on `LeafRange`, iterating never
        // returns the same element twice, whatever leaf edges the ends start
        // at. The postcondition on the `Immut` `range_search` makes the ends
        // meet, so iteration stops cleanly and yields exactly the elements in
        // the range.
        //
        // SAFETY: For both `front` and `back`, enumerating the obligations
        // described on `into_valmut`.
        //
        // 1. `self` is `&'a mut`, so the tree is borrowed uniquely for `'a`.
        // 2. The `Immut` borrow from `reborrow` has ended. `range_search` has
        //    returned, and `cmp` is higher-ranked, so none of the `&V`s it was
        //    given are still alive. The only things left from that borrow are
        //    `front` and `back`, which are both converted here.
        // 3. The return type, `LeafRange<marker::ValMut<'a>, ..>`, ties both
        //    handles to `'a`.
        // 4. `front` and `back` end up in one `LeafRange`, and as explained on
        //    `LeafRange`, iterating never returns the same element twice.
        let front = front.map(|front| unsafe { front.into_valmut() });
        // SAFETY: See above.
        let back = back.map(|back| unsafe { back.into_valmut() });
        LeafRange { front, back }
    }
}

impl<K, V> NodeRef<marker::Dying, K, V, marker::LeafOrInternal> {
    /// Splits a unique reference into a pair of leaf edges delimiting the full range of the tree.
    /// The results are non-unique references allowing massively destructive mutation, so must be
    /// used with the utmost care.
    pub(super) fn full_range(self) -> LazyLeafRange<marker::Dying, K, V> {
        // SAFETY: We duplicate the root NodeRef here -- we will never access
        // it in a way that overlaps references obtained from the root.
        let self2 = unsafe { ptr::read(&self) };
        full_range(self, self2)
    }
}

impl<BorrowType: marker::BorrowType, K, V>
    Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge>
{
    /// Given a leaf edge handle, returns [`Result::Ok`] with a handle to the neighboring KV
    /// on the right side, which is either in the same leaf node or in an ancestor node.
    /// If the leaf edge is the last one in the tree, returns [`Result::Err`] with the root node.
    pub(super) fn next_kv(
        self,
    ) -> Result<
        Handle<NodeRef<BorrowType, K, V, marker::LeafOrInternal>, marker::KV>,
        NodeRef<BorrowType, K, V, marker::LeafOrInternal>,
    > {
        let mut edge = self.forget_node_type();
        loop {
            edge = match edge.right_kv() {
                Ok(kv) => return Ok(kv),
                Err(last_edge) => {
                    let parent_edge = last_edge.into_node().ascend()?;
                    parent_edge.forget_node_type()
                }
            }
        }
    }

    /// Given a leaf edge handle, returns [`Result::Ok`] with a handle to the neighboring KV
    /// on the left side, which is either in the same leaf node or in an ancestor node.
    /// If the leaf edge is the first one in the tree, returns [`Result::Err`] with the root node.
    pub(super) fn next_back_kv(
        self,
    ) -> Result<
        Handle<NodeRef<BorrowType, K, V, marker::LeafOrInternal>, marker::KV>,
        NodeRef<BorrowType, K, V, marker::LeafOrInternal>,
    > {
        let mut edge = self.forget_node_type();
        loop {
            edge = match edge.left_kv() {
                Ok(kv) => return Ok(kv),
                Err(last_edge) => {
                    let parent_edge = last_edge.into_node().ascend()?;
                    parent_edge.forget_node_type()
                }
            }
        }
    }
}

impl<K, V> Handle<NodeRef<marker::Dying, K, V, marker::Leaf>, marker::Edge> {
    /// Given a leaf edge handle into a dying tree, returns the next leaf edge
    /// on the right side, and the key-value pair in between, if they exist.
    ///
    /// If the given edge is the last one in a leaf, this method deallocates
    /// the leaf, as well as any ancestor nodes whose last edge was reached.
    /// This implies that if no more key-value pair follows, the entire tree
    /// will have been deallocated and there is nothing left to return.
    ///
    /// # Safety
    /// - The given edge must not have been previously returned by counterpart
    ///   `deallocating_next_back`.
    /// - The returned KV handle is only valid to access the key and value,
    ///   and only valid until the next call to a `deallocating_` method.
    unsafe fn deallocating_next<A: AllocatorClone>(
        self,
        alloc: A,
    ) -> Option<(
        Self,
        Handle<
            NodeRef<marker::Dying, K, V, marker::LeafOrInternal>,
            marker::KV,
        >,
    )> {
        let mut edge = self.forget_node_type();
        loop {
            edge = match edge.right_kv() {
                // ignore-tidy-undocumented-unsafe
                Ok(kv) => {
                    return Some((
                        unsafe { ptr::read(&kv) }.next_leaf_edge(),
                        kv,
                    ));
                }
                Err(last_edge) => {
                    // ignore-tidy-undocumented-unsafe
                    {
                        let parent_edge = unsafe {
                            last_edge
                                .into_node()
                                .deallocate_and_ascend(alloc.clone())
                        }?;
                        parent_edge.forget_node_type()
                    }
                }
            }
        }
    }

    /// Given a leaf edge handle into a dying tree, returns the next leaf edge
    /// on the left side, and the key-value pair in between, if they exist.
    ///
    /// If the given edge is the first one in a leaf, this method deallocates
    /// the leaf, as well as any ancestor nodes whose first edge was reached.
    /// This implies that if no more key-value pair follows, the entire tree
    /// will have been deallocated and there is nothing left to return.
    ///
    /// # Safety
    /// - The given edge must not have been previously returned by counterpart
    ///   `deallocating_next`.
    /// - The returned KV handle is only valid to access the key and value,
    ///   and only valid until the next call to a `deallocating_` method.
    unsafe fn deallocating_next_back<A: AllocatorClone>(
        self,
        alloc: A,
    ) -> Option<(
        Self,
        Handle<
            NodeRef<marker::Dying, K, V, marker::LeafOrInternal>,
            marker::KV,
        >,
    )> {
        let mut edge = self.forget_node_type();
        loop {
            edge = match edge.left_kv() {
                // ignore-tidy-undocumented-unsafe
                Ok(kv) => {
                    return Some((
                        unsafe { ptr::read(&kv) }.next_back_leaf_edge(),
                        kv,
                    ));
                }
                Err(last_edge) => {
                    // ignore-tidy-undocumented-unsafe
                    {
                        let parent_edge = unsafe {
                            last_edge
                                .into_node()
                                .deallocate_and_ascend(alloc.clone())
                        }?;
                        parent_edge.forget_node_type()
                    }
                }
            }
        }
    }

    /// Deallocates a pile of nodes from the leaf up to the root.
    /// This is the only way to deallocate the remainder of a tree after
    /// `deallocating_next` and `deallocating_next_back` have been nibbling at
    /// both sides of the tree, and have hit the same edge. As it is intended
    /// only to be called when all keys and values have been returned,
    /// no cleanup is done on any of the keys or values.
    fn deallocating_end<A: AllocatorClone>(self, alloc: A) {
        let mut edge = self.forget_node_type();
        while let Some(parent_edge) =
            // ignore-tidy-undocumented-unsafe
            unsafe {
                edge.into_node().deallocate_and_ascend(alloc.clone())
            }
        {
            edge = parent_edge.forget_node_type();
        }
    }
}

impl<'a, K, V>
    Handle<NodeRef<marker::Immut<'a>, K, V, marker::Leaf>, marker::Edge>
{
    /// Moves the leaf edge handle to the next leaf edge and returns references to the
    /// key and value in between.
    ///
    /// # Safety
    /// There must be another KV in the direction travelled.
    unsafe fn next_unchecked(&mut self) -> (&'a K, &'a V) {
        super::mem::replace(self, |leaf_edge| {
            let kv = leaf_edge.next_kv().ok().unwrap();
            (kv.next_leaf_edge(), kv.into_kv())
        })
    }

    /// Moves the leaf edge handle to the previous leaf edge and returns references to the
    /// key and value in between.
    ///
    /// # Safety
    /// There must be another KV in the direction travelled.
    unsafe fn next_back_unchecked(&mut self) -> (&'a K, &'a V) {
        super::mem::replace(self, |leaf_edge| {
            let kv = leaf_edge.next_back_kv().ok().unwrap();
            (kv.next_back_leaf_edge(), kv.into_kv())
        })
    }
}

impl<'a, K, V>
    Handle<NodeRef<marker::ValMut<'a>, K, V, marker::Leaf>, marker::Edge>
{
    /// Moves the leaf edge handle to the next leaf edge and returns references to the
    /// key and value in between.
    ///
    /// # Safety
    /// There must be another KV in the direction travelled.
    unsafe fn next_unchecked(&mut self) -> (&'a K, &'a mut V) {
        let kv = super::mem::replace(self, |leaf_edge| {
            let kv = leaf_edge.next_kv().ok().unwrap();
            // ignore-tidy-undocumented-unsafe
            (unsafe { ptr::read(&kv) }.next_leaf_edge(), kv)
        });
        // Doing this last is faster, according to benchmarks.
        kv.into_kv_valmut()
    }

    /// Moves the leaf edge handle to the previous leaf and returns references to the
    /// key and value in between.
    ///
    /// # Safety
    /// There must be another KV in the direction travelled.
    unsafe fn next_back_unchecked(&mut self) -> (&'a K, &'a mut V) {
        let kv = super::mem::replace(self, |leaf_edge| {
            let kv = leaf_edge.next_back_kv().ok().unwrap();
            // ignore-tidy-undocumented-unsafe
            (unsafe { ptr::read(&kv) }.next_back_leaf_edge(), kv)
        });
        // Doing this last is faster, according to benchmarks.
        kv.into_kv_valmut()
    }
}

impl<K, V> Handle<NodeRef<marker::Dying, K, V, marker::Leaf>, marker::Edge> {
    /// Moves the leaf edge handle to the next leaf edge and returns the key and value
    /// in between, deallocating any node left behind while leaving the corresponding
    /// edge in its parent node dangling.
    ///
    /// # Safety
    /// - There must be another KV in the direction travelled.
    /// - That KV was not previously returned by counterpart
    ///   `deallocating_next_back_unchecked` on any copy of the handles
    ///   being used to traverse the tree.
    ///
    /// The only safe way to proceed with the updated handle is to compare it, drop it,
    /// or call this method or counterpart `deallocating_next_back_unchecked` again.
    unsafe fn deallocating_next_unchecked<A: AllocatorClone>(
        &mut self,
        alloc: A,
    ) -> Handle<NodeRef<marker::Dying, K, V, marker::LeafOrInternal>, marker::KV>
    {
        // ignore-tidy-undocumented-unsafe
        super::mem::replace(self, |leaf_edge| unsafe {
            leaf_edge.deallocating_next(alloc).unwrap()
        })
    }

    /// Moves the leaf edge handle to the previous leaf edge and returns the key and value
    /// in between, deallocating any node left behind while leaving the corresponding
    /// edge in its parent node dangling.
    ///
    /// # Safety
    /// - There must be another KV in the direction travelled.
    /// - That leaf edge was not previously returned by counterpart
    ///   `deallocating_next_unchecked` on any copy of the handles
    ///   being used to traverse the tree.
    ///
    /// The only safe way to proceed with the updated handle is to compare it, drop it,
    /// or call this method or counterpart `deallocating_next_unchecked` again.
    unsafe fn deallocating_next_back_unchecked<A: AllocatorClone>(
        &mut self,
        alloc: A,
    ) -> Handle<NodeRef<marker::Dying, K, V, marker::LeafOrInternal>, marker::KV>
    {
        // ignore-tidy-undocumented-unsafe
        super::mem::replace(self, |leaf_edge| unsafe {
            leaf_edge.deallocating_next_back(alloc).unwrap()
        })
    }
}

impl<BorrowType: marker::BorrowType, K, V>
    NodeRef<BorrowType, K, V, marker::LeafOrInternal>
{
    /// Returns the leftmost leaf edge in or underneath a node - in other words, the edge
    /// you need first when navigating forward (or last when navigating backward).
    #[inline]
    pub(super) fn first_leaf_edge(
        self,
    ) -> Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge> {
        let mut node = self;
        loop {
            match node.force() {
                Leaf(leaf) => return leaf.first_edge(),
                Internal(internal) => node = internal.first_edge().descend(),
            }
        }
    }

    /// Returns the rightmost leaf edge in or underneath a node - in other words, the edge
    /// you need last when navigating forward (or first when navigating backward).
    #[inline]
    pub(super) fn last_leaf_edge(
        self,
    ) -> Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge> {
        let mut node = self;
        loop {
            match node.force() {
                Leaf(leaf) => return leaf.last_edge(),
                Internal(internal) => node = internal.last_edge().descend(),
            }
        }
    }
}

impl<BorrowType: marker::BorrowType, K, V>
    Handle<NodeRef<BorrowType, K, V, marker::LeafOrInternal>, marker::KV>
{
    /// Returns the leaf edge closest to a KV for forward navigation.
    pub(super) fn next_leaf_edge(
        self,
    ) -> Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge> {
        match self.force() {
            Leaf(leaf_kv) => leaf_kv.right_edge(),
            Internal(internal_kv) => {
                let next_internal_edge = internal_kv.right_edge();
                next_internal_edge.descend().first_leaf_edge()
            }
        }
    }

    /// Returns the leaf edge closest to a KV for backward navigation.
    pub(super) fn next_back_leaf_edge(
        self,
    ) -> Handle<NodeRef<BorrowType, K, V, marker::Leaf>, marker::Edge> {
        match self.force() {
            Leaf(leaf_kv) => leaf_kv.left_edge(),
            Internal(internal_kv) => {
                let next_internal_edge = internal_kv.left_edge();
                next_internal_edge.descend().last_leaf_edge()
            }
        }
    }
}

#[cfg(test)]
pub(super) enum Position<BorrowType, K, V> {
    Leaf(NodeRef<BorrowType, K, V, marker::Leaf>),
    Internal(NodeRef<BorrowType, K, V, marker::Internal>),
    InternalKV,
}

#[cfg(test)]
impl<'a, K: 'a, V: 'a>
    NodeRef<marker::Immut<'a>, K, V, marker::LeafOrInternal>
{
    /// Visits leaf nodes and internal KVs in order of ascending keys, and also
    /// visits internal nodes as a whole in a depth first order, meaning that
    /// internal nodes precede their individual KVs and their child nodes.
    pub(super) fn visit_nodes_in_order<F>(self, mut visit: F)
    where
        F: FnMut(Position<marker::Immut<'a>, K, V>),
    {
        match self.force() {
            Leaf(leaf) => visit(Position::Leaf(leaf)),
            Internal(internal) => {
                visit(Position::Internal(internal));
                let mut edge = internal.first_edge();
                loop {
                    edge = match edge.descend().force() {
                        Leaf(leaf) => {
                            visit(Position::Leaf(leaf));
                            match edge.next_kv() {
                                Ok(kv) => {
                                    visit(Position::InternalKV);
                                    kv.right_edge()
                                }
                                Err(_) => return,
                            }
                        }
                        Internal(internal) => {
                            visit(Position::Internal(internal));
                            internal.first_edge()
                        }
                    }
                }
            }
        }
    }

    /// Calculates the number of elements in a (sub)tree.
    pub(super) fn calc_length(self) -> usize {
        let mut result = 0;
        self.visit_nodes_in_order(|pos| match pos {
            Position::Leaf(node) => result += node.len(),
            Position::Internal(node) => result += node.len(),
            Position::InternalKV => (),
        });
        result
    }
}

#[cfg(test)]
impl<BorrowType: marker::BorrowType, K, V>
    Handle<NodeRef<BorrowType, K, V, marker::Internal>, marker::Edge>
{
    /// Given an internal edge handle, returns [`Result::Ok`] with a handle to the neighboring KV
    /// on the right side, which is either in the same internal node or in an ancestor node.
    /// If the internal edge is the last one in the tree, returns [`Result::Err`] with the root node.
    fn next_kv(
        self,
    ) -> Result<
        Handle<NodeRef<BorrowType, K, V, marker::Internal>, marker::KV>,
        NodeRef<BorrowType, K, V, marker::Internal>,
    > {
        let mut edge = self;
        loop {
            edge = match edge.right_kv() {
                Ok(internal_kv) => return Ok(internal_kv),
                Err(last_edge) => last_edge.into_node().ascend()?,
            }
        }
    }
}
