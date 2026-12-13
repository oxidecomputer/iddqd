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
}
