use super::node::{ForceResult::*, Handle, NodeRef, marker};
use SearchBound::*;
use SearchResult::*;
use core::{borrow::Borrow, cmp::Ordering, ops::Bound};

pub(super) enum SearchBound<T> {
    /// An inclusive bound to look for, just like `Bound::Included(T)`.
    Included(T),
    /// An exclusive bound to look for, just like `Bound::Excluded(T)`.
    Excluded(T),
    /// An unconditional inclusive bound, just like `Bound::Unbounded`.
    AllIncluded,
    /// An unconditional exclusive bound.
    AllExcluded,
}

impl<T> SearchBound<T> {
    pub(super) fn from_range(range_bound: Bound<T>) -> Self {
        match range_bound {
            Bound::Included(t) => Included(t),
            Bound::Excluded(t) => Excluded(t),
            Bound::Unbounded => AllIncluded,
        }
    }
}

pub(super) enum SearchResult<BorrowType, K, V, FoundType, GoDownType> {
    Found(Handle<NodeRef<BorrowType, K, V, FoundType>, marker::KV>),
    GoDown(Handle<NodeRef<BorrowType, K, V, GoDownType>, marker::Edge>),
}

pub(super) enum IndexResult {
    KV(usize),
    Edge(usize),
}

impl<BorrowType: marker::BorrowType, K, V>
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

    /// Finds an edge in the node delimiting the lower bound of a range.
    /// Also returns the lower bound to be used for continuing the search in
    /// the matching child node, if `self` is an internal node.
    ///
    /// The result is meaningful only if the tree is ordered by key.
    pub(super) fn find_lower_bound_edge<'r, Q>(
        self,
        bound: SearchBound<&'r Q>,
    ) -> (Handle<Self, marker::Edge>, SearchBound<&'r Q>)
    where
        Q: ?Sized + Ord,
        K: Borrow<Q>,
    {
        let (edge_idx, bound) = self.find_lower_bound_index(bound);
        // ignore-tidy-undocumented-unsafe
        let edge = unsafe { Handle::new_edge(self, edge_idx) };
        (edge, bound)
    }
}

impl<BorrowType, K, V, Type> NodeRef<BorrowType, K, V, Type> {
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
        match self.reborrow().find_index_by(cmp) {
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

    /// Returns either the KV index in the node at which the key (or an equivalent)
    /// exists, or the edge index where the key belongs, starting from a particular index.
    ///
    /// The result is meaningful only if the tree is ordered by key, like the tree
    /// in a `BTreeMap` is.
    ///
    /// # Safety
    /// `start_index` must be a valid edge index for the node.
    unsafe fn find_key_index<Q: ?Sized>(
        &self,
        key: &Q,
        start_index: usize,
    ) -> IndexResult
    where
        Q: Ord,
        K: Borrow<Q>,
    {
        let node = self.reborrow();
        let keys = node.keys();
        debug_assert!(start_index <= keys.len());
        // ignore-tidy-undocumented-unsafe
        for (offset, k) in
            unsafe { keys.get_unchecked(start_index..) }.iter().enumerate()
        {
            match key.cmp(k.borrow()) {
                Ordering::Greater => {}
                Ordering::Equal => {
                    return IndexResult::KV(start_index + offset);
                }
                Ordering::Less => {
                    return IndexResult::Edge(start_index + offset);
                }
            }
        }
        IndexResult::Edge(keys.len())
    }

    /// Finds an edge index in the node delimiting the lower bound of a range.
    /// Also returns the lower bound to be used for continuing the search in
    /// the matching child node, if `self` is an internal node.
    ///
    /// The result is meaningful only if the tree is ordered by key.
    fn find_lower_bound_index<'r, Q>(
        &self,
        bound: SearchBound<&'r Q>,
    ) -> (usize, SearchBound<&'r Q>)
    where
        Q: ?Sized + Ord,
        K: Borrow<Q>,
    {
        match bound {
            // ignore-tidy-undocumented-unsafe
            Included(key) => match unsafe { self.find_key_index(key, 0) } {
                IndexResult::KV(idx) => (idx, AllExcluded),
                IndexResult::Edge(idx) => (idx, bound),
            },
            // ignore-tidy-undocumented-unsafe
            Excluded(key) => match unsafe { self.find_key_index(key, 0) } {
                IndexResult::KV(idx) => (idx + 1, AllIncluded),
                IndexResult::Edge(idx) => (idx, bound),
            },
            AllIncluded => (0, AllIncluded),
            AllExcluded => (self.len(), AllExcluded),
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
            self = match self.find_index_by(&mut cmp) {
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
    /// selects, or the edge index where that element belongs.
    ///
    /// The result is meaningful only if the tree is ordered consistently with
    /// `cmp`.
    fn find_index_by<F>(&self, cmp: &mut F) -> IndexResult
    where
        F: FnMut(&'a V) -> Ordering,
    {
        let vals = self.vals();
        for (idx, val) in vals.iter().enumerate() {
            match cmp(val) {
                Ordering::Less => {}
                Ordering::Equal => return IndexResult::KV(idx),
                Ordering::Greater => return IndexResult::Edge(idx),
            }
        }
        IndexResult::Edge(vals.len())
    }
}
