// This file is derived from the Rust standard library. It comes from
// `library/alloc/src/collections/btree/search.rs` in rust-lang/rust, at commit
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
use SearchResult::*;
use core::cmp::Ordering;

pub(super) enum SearchResult<BorrowType, K, V, FoundType, GoDownType> {
    Found(Handle<NodeRef<BorrowType, K, V, FoundType>, marker::KV>),
    GoDown(Handle<NodeRef<BorrowType, K, V, GoDownType>, marker::Edge>),
}

pub(super) enum IndexResult {
    KV(usize),
    Edge(usize),
}

impl<BorrowType: marker::ImmutReborrow, K, V>
    NodeRef<BorrowType, K, V, marker::LeafOrInternal>
{
    /// Looks up the element that `cmp` selects in a (sub)tree headed by the
    /// node, recursively. Returns a `Found` with the handle of the matching KV,
    /// if any. Otherwise, returns a `GoDown` with the handle of the leaf edge
    /// where the element belongs.
    ///
    /// `cmp` should return an order code that indicates whether its argument is
    /// `Less`, `Equal` or `Greater` the desired target. The result is meaningful
    /// only if the tree is ordered consistently with `cmp`.
    pub(super) fn search_tree_by<F>(
        mut self,
        mut cmp: F,
    ) -> SearchResult<BorrowType, K, V, marker::LeafOrInternal, marker::Leaf>
    where
        F: FnMut(&V) -> Ordering,
    {
        loop {
            self = match self.search_node_by(&mut cmp) {
                Found(handle) => return Found(handle),
                GoDown(handle) => match handle.force() {
                    Leaf(leaf) => return GoDown(leaf),
                    Internal(internal) => internal.descend(),
                },
            }
        }
    }
}

impl<BorrowType: marker::ImmutReborrow, K, V, Type>
    NodeRef<BorrowType, K, V, Type>
{
    /// Looks up the element that `cmp` selects in the node without recursion.
    ///
    /// Returns a `Found` with the handle of the matching KV, if any. Otherwise,
    /// returns a `GoDown` with the handle of the edge where the element might
    /// be found (if the node is internal) or where the element can be inserted.
    fn search_node_by<F>(
        self,
        cmp: &mut F,
    ) -> SearchResult<BorrowType, K, V, Type, Type>
    where
        F: FnMut(&V) -> Ordering,
    {
        // The search runs on a reborrow of this node. The node's length can't
        // change between the search and the handles built below, because `cmp`
        // is only given shared references to the node's values.
        match self.reborrow().find_index_by(cmp, 0) {
            // SAFETY: `find_index_by` only returns `KV(idx)` for an index into
            // the node's values, so `idx < self.len()`.
            IndexResult::KV(idx) => Found(unsafe { Handle::new_kv(self, idx) }),
            // SAFETY: `find_index_by` returns `Edge(idx)` with `idx` either an
            // index into the node's values, or the number of values, so `idx <=
            // self.len()`.
            IndexResult::Edge(idx) => {
                GoDown(unsafe { Handle::new_edge(self, idx) })
            }
        }
    }
}

impl<'a, K: 'a, V: 'a>
    NodeRef<marker::Immut<'a>, K, V, marker::LeafOrInternal>
{
    /// Looks up the element that `cmp` selects in a (sub)tree headed by the
    /// node, similar to `search_tree_by`.
    ///
    /// The difference is that `cmp` is passed references that live as long as
    /// the borrow of the tree, so it can hold on to them. That is only possible
    /// for an immutable borrow, which is why `search_tree_by` can't do the same
    /// for every borrow type.
    pub(super) fn search_tree_by_immut<F>(
        mut self,
        mut cmp: F,
    ) -> SearchResult<
        marker::Immut<'a>,
        K,
        V,
        marker::LeafOrInternal,
        marker::Leaf,
    >
    where
        F: FnMut(&'a V) -> Ordering,
    {
        loop {
            self = match self.find_index_by(&mut cmp, 0) {
                // SAFETY: `find_index_by` only returns `KV(idx)` for an index into
                // the node's values, so `idx < self.len()`.
                IndexResult::KV(idx) => {
                    return Found(unsafe { Handle::new_kv(self, idx) });
                }
                IndexResult::Edge(idx) => {
                    // SAFETY: `find_index_by` returns `Edge(idx)` with `idx` either an
                    // index into the node's values, or the number of values, so `idx <=
                    // self.len()`.
                    let edge = unsafe { Handle::new_edge(self, idx) };
                    match edge.force() {
                        Leaf(leaf) => return GoDown(leaf),
                        Internal(internal) => internal.descend(),
                    }
                }
            }
        }
    }

    /// Descends to the nearest node where the edge matching the lower bound of
    /// the range is different from the edge matching the upper bound, i.e., the
    /// nearest node that has at least one element contained in the range.
    ///
    /// If found, returns an `Ok` with that node and the strictly ascending pair
    /// of edge indices in the node delimiting the range.
    ///
    /// If not found, returns an `Err` with the leaf edge matching the entire
    /// range.
    ///
    /// The result is meaningful only if the tree is ordered consistently with
    /// `cmp`.
    ///
    /// Regardless of whether `cmp` is well-defined, an `Ok((node, lower,
    /// upper))` has `lower < upper <= node.len()`.
    pub(super) fn search_tree_for_bifurcation<F>(
        mut self,
        cmp: &mut F,
    ) -> Result<
        (Self, usize, usize),
        Handle<NodeRef<marker::Immut<'a>, K, V, marker::Leaf>, marker::Edge>,
    >
    where
        F: FnMut(&'a V) -> Ordering,
    {
        // std carries a `SearchBound` for each side into the child nodes, and
        // stops comparing once a bound matches a key exactly. A closure is
        // intended to match many elements, so neither search stops comparing
        // early.
        loop {
            let (lower_edge_idx, upper_edge_idx) =
                match self.find_lower_bound_index(cmp) {
                    IndexResult::KV(idx) => {
                        // The lower search has already compared the element at
                        // `idx`, and it's in the range, so the upper search
                        // starts after it.
                        let upper_edge_idx =
                            self.find_upper_bound_index(cmp, idx + 1);
                        (idx, upper_edge_idx)
                    }
                    // If `idx < len`, the element at `idx` is above the range,
                    // and so is everything after it, so the range ends at the
                    // same edge. `Edge(len)` means that every element in the
                    // node is below the range.
                    IndexResult::Edge(idx) => (idx, idx),
                };

            // If this check ever let the start edge be after the end edge,
            // iteration would walk off the end of the tree and abort.
            if lower_edge_idx < upper_edge_idx {
                return Ok((self, lower_edge_idx, upper_edge_idx));
            }
            debug_assert_eq!(lower_edge_idx, upper_edge_idx);

            // SAFETY: `find_lower_bound_index` guarantees that `lower_edge_idx
            // <= self.len()`, whether it came from a `KV` or an `Edge`.
            let common_edge = unsafe { Handle::new_edge(self, lower_edge_idx) };
            match common_edge.force() {
                Leaf(common_edge) => return Err(common_edge),
                Internal(common_edge) => self = common_edge.descend(),
            }
        }
    }

    /// Finds an edge in the node delimiting the lower bound of a range.
    ///
    /// The result is meaningful only if the tree is ordered consistently with
    /// `cmp`.
    pub(super) fn find_lower_bound_edge<F>(
        self,
        cmp: &mut F,
    ) -> Handle<Self, marker::Edge>
    where
        F: FnMut(&'a V) -> Ordering,
    {
        let (IndexResult::KV(edge_idx) | IndexResult::Edge(edge_idx)) =
            self.find_lower_bound_index(cmp);
        // SAFETY: `find_lower_bound_index` guarantees that `edge_idx <=
        // self.len()`, whether it came from a `KV` or an `Edge`.
        unsafe { Handle::new_edge(self, edge_idx) }
    }

    /// Finds an edge in the node delimiting the upper bound of a range.
    ///
    /// The result is meaningful only if the tree is ordered consistently with
    /// `cmp`.
    pub(super) fn find_upper_bound_edge<F>(
        self,
        cmp: &mut F,
    ) -> Handle<Self, marker::Edge>
    where
        F: FnMut(&'a V) -> Ordering,
    {
        let edge_idx = self.find_upper_bound_index(cmp, 0);
        // SAFETY: `find_upper_bound_index` guarantees that `edge_idx <=
        // self.len()`.
        unsafe { Handle::new_edge(self, edge_idx) }
    }
}

impl<'a, K: 'a, V: 'a, Type> NodeRef<marker::Immut<'a>, K, V, Type> {
    /// Returns either the KV index in the node of the element that `cmp`
    /// selects, or the edge index where that element belongs, starting from a
    /// particular index.
    ///
    /// The result is meaningful only if the tree is ordered consistently with
    /// `cmp`.
    ///
    /// Callers rely on the returned index always being >= `start_index`. In
    /// the return value:
    ///
    /// * If it is `IndexResult::KV(idx)`, `start_index <= idx < len`.
    /// * If it is `Edge(idx)`, `start_index <= idx <= len`.
    fn find_index_by<F>(&self, cmp: &mut F, start_index: usize) -> IndexResult
    where
        F: FnMut(&'a V) -> Ordering,
    {
        let vals = self.vals();
        // std uses `get_unchecked` for this. We use a checked slice instead to
        // avoid memory safety depending on `start_index` being in bounds.
        // (There doesn't appear to be a measurable performance difference.)
        for (offset, val) in vals[start_index..].iter().enumerate() {
            match cmp(val) {
                Ordering::Less => {}
                Ordering::Equal => {
                    return IndexResult::KV(start_index + offset);
                }
                Ordering::Greater => {
                    return IndexResult::Edge(start_index + offset);
                }
            }
        }
        IndexResult::Edge(vals.len())
    }

    /// Finds an edge index in the node delimiting the lower bound of a range.
    ///
    /// The result is meaningful only if the tree is ordered consistently with
    /// `cmp`.
    ///
    /// Regardless of whether `cmp` is well-defined:
    ///
    /// * If the return value is `KV(idx)`, then `idx < len`.
    /// * If the return value is `Edge(idx)`, then `idx <= len`.
    fn find_lower_bound_index<F>(&self, cmp: &mut F) -> IndexResult
    where
        F: FnMut(&'a V) -> Ordering,
    {
        // The range starts at the first element for which `cmp` doesn't return
        // `Less` -- this is exactly where `find_index_by` stops. `KV` means
        // that element is in the range, and `Edge` means it's past the end of
        // the range, or that there's no such element.
        self.find_index_by(cmp, 0)
    }

    /// Returns the edge index of the first element at or after `start_index`
    /// for which `cmp` returns `Greater`, or `len` if there is none.
    ///
    /// Regardless of whether `cmp` is well-defined, the return value is akin to
    /// `IndexResult::Edge(idx)`, i.e., `start_index <= idx <= len`.
    fn find_upper_bound_index<F>(
        &self,
        cmp: &mut F,
        mut start_index: usize,
    ) -> usize
    where
        F: FnMut(&'a V) -> Ordering,
    {
        // The range ends before the first element from `start_index` onwards
        // for which `cmp` returns `Greater`. (Unlike std, this doesn't stop at
        // an `Equal`, because a closure is expected to return `Equal` for many
        // elements, and the range has to cover all of them.)
        loop {
            match self.find_index_by(cmp, start_index) {
                IndexResult::KV(idx) => start_index = idx + 1,
                IndexResult::Edge(idx) => return idx,
            }
        }
    }
}
