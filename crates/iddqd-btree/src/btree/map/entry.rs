// This file is derived from the Rust standard library. It comes from
// `library/alloc/src/collections/btree/map/entry.rs` in rust-lang/rust, at commit
// 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf (Rust 1.100.1), and has been
// modified by Oxide Computer Company.
//
// The Rust standard library is Copyright (c) The Rust Project Contributors,
// and is licensed under the MIT license or the Apache License, Version 2.0,
// at your option.

use super::{
    super::{
        borrow::DormantMutRef,
        node::{Handle, NodeRef, SplitResult, marker},
    },
    BTreeMap,
};
use crate::alloc::{AllocatorClone, Global};
use core::{
    fmt::{self, Debug},
    marker::PhantomData,
};

/// A view into a single entry in a map, which may either be vacant or occupied.
///
/// This `enum` is constructed from the [`entry_by`] method on [`BTreeMap`].
///
/// [`entry_by`]: BTreeMap::entry_by
pub(crate) enum Entry<'a, K: 'a, V: 'a, A: AllocatorClone = Global> {
    /// A vacant entry.
    Vacant(VacantEntry<'a, K, V, A>),

    /// An occupied entry.
    Occupied(OccupiedEntry<'a, K, V, A>),
}

/// A view into a vacant entry in a `BTreeMap`.
pub(crate) struct VacantEntry<'a, K, V, A: AllocatorClone = Global> {
    pub(super) key: K,
    /// `None` for a (empty) map without root
    pub(super) handle: Option<
        Handle<NodeRef<marker::Mut<'a>, K, V, marker::Leaf>, marker::Edge>,
    >,
    pub(super) dormant_map: DormantMutRef<'a, BTreeMap<K, V, A>>,

    /// The BTreeMap will outlive this IntoIter so we don't care about drop order for `alloc`.
    pub(super) alloc: A,

    // Be invariant in `K` and `V`
    pub(super) _marker: PhantomData<&'a mut (K, V)>,
}

impl<K: Debug, V, A: AllocatorClone> Debug for VacantEntry<'_, K, V, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("VacantEntry").field(self.key()).finish()
    }
}

/// A view into an occupied entry in a `BTreeMap`.
pub(crate) struct OccupiedEntry<'a, K, V, A: AllocatorClone = Global> {
    pub(super) handle: Handle<
        NodeRef<marker::Mut<'a>, K, V, marker::LeafOrInternal>,
        marker::KV,
    >,
    pub(super) dormant_map: DormantMutRef<'a, BTreeMap<K, V, A>>,

    /// The BTreeMap will outlive this IntoIter so we don't care about drop order for `alloc`.
    pub(super) alloc: A,

    // Be invariant in `K` and `V`
    pub(super) _marker: PhantomData<&'a mut (K, V)>,
}

impl<K: Debug, V: Debug, A: AllocatorClone> Debug
    for OccupiedEntry<'_, K, V, A>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OccupiedEntry")
            .field("key", self.key())
            .field("value", self.get())
            .finish()
    }
}

impl<'a, K, V, A: AllocatorClone> VacantEntry<'a, K, V, A> {
    /// Gets a reference to the key that would be used when inserting a value
    /// through the VacantEntry.
    pub(crate) fn key(&self) -> &K {
        &self.key
    }

    /// Sets the value of the entry with the `VacantEntry`'s key,
    /// and returns a mutable reference to it.
    pub(crate) fn insert(self, value: V) -> &'a mut V {
        self.insert_entry(value).into_mut()
    }

    /// Sets the value of the entry with the `VacantEntry`'s key,
    /// and returns an `OccupiedEntry`.
    pub(crate) fn insert_entry(
        mut self,
        value: V,
    ) -> OccupiedEntry<'a, K, V, A> {
        let handle = match self.handle {
            None => {
                // SAFETY: There is no tree yet so no reference to it exists.
                let map = unsafe { self.dormant_map.reborrow() };
                let root = map.root.insert(
                    NodeRef::new_leaf(self.alloc.clone()).forget_type(),
                );
                // SAFETY: We *just* created the root as a leaf, and we're
                // stacking the new handle on the original borrow lifetime.
                unsafe {
                    let mut leaf = root.borrow_mut().cast_to_leaf_unchecked();
                    leaf.push_with_handle(self.key, value)
                }
            }
            Some(handle) => handle.insert_recursing(
                self.key,
                value,
                self.alloc.clone(),
                // SAFETY: Going through the obligations for `push_root_level`:
                //
                // 1. The insert is into this map's tree, and `insert_recursing`
                //    passes `ins` directly to this closure.
                // 2. The borrow of the map that was used to search for the
                //    insert position has ended. What's left from it are handles,
                //    which point to nodes and not to the map itself.
                |ins| unsafe {
                    push_root_level(
                        &mut self.dormant_map,
                        self.alloc.clone(),
                        ins,
                    )
                },
            ),
        };

        // SAFETY: modifying the length doesn't invalidate handles to existing nodes.
        unsafe { self.dormant_map.reborrow().length += 1 };

        OccupiedEntry {
            handle: handle.forget_node_type(),
            dormant_map: self.dormant_map,
            alloc: self.alloc,
            _marker: PhantomData,
        }
    }
}

impl<'a, K, V, A: AllocatorClone> OccupiedEntry<'a, K, V, A> {
    /// Gets a reference to the key in the entry.
    #[must_use]
    pub(crate) fn key(&self) -> &K {
        self.handle.reborrow().into_kv().0
    }

    /// Gets a reference to the value in the entry.
    #[must_use]
    pub(crate) fn get(&self) -> &V {
        self.handle.reborrow().into_kv().1
    }

    /// Gets a mutable reference to the value in the entry.
    ///
    /// If you need a reference to the `OccupiedEntry` that may outlive the
    /// destruction of the `Entry` value, see [`into_mut`].
    ///
    /// [`into_mut`]: OccupiedEntry::into_mut
    pub(crate) fn get_mut(&mut self) -> &mut V {
        self.handle.kv_mut().1
    }

    /// Converts the entry into a mutable reference to its value.
    ///
    /// If you need multiple references to the `OccupiedEntry`, see [`get_mut`].
    ///
    /// [`get_mut`]: OccupiedEntry::get_mut
    #[must_use = "`self` will be dropped if the result is not used"]
    pub(crate) fn into_mut(self) -> &'a mut V {
        self.handle.into_val_mut()
    }

    /// Takes the value of the entry out of the map, and returns it.
    pub(crate) fn remove(self) -> V {
        self.remove_kv().1
    }

    // Body of `remove_entry`, probably separate because the name reflects the returned pair.
    pub(super) fn remove_kv(self) -> (K, V) {
        let mut emptied_internal_root = false;
        let (old_kv, _) = self.handle.remove_kv_tracking(
            || emptied_internal_root = true,
            self.alloc.clone(),
        );
        // SAFETY: we consumed the intermediate root borrow, `self.handle`.
        let map = unsafe { self.dormant_map.awaken() };
        map.length -= 1;
        if emptied_internal_root {
            let root = map.root.as_mut().unwrap();
            root.pop_internal_level(self.alloc);
        }
        old_kv
    }
}

/// Adds a new root above the old one, after an insert has split the old root in
/// two.
///
/// For example, let's say that nodes hold at most three elements, and that 40
/// was inserted into a tree with the single node `[10 20 30]`. That node is
/// full, so the insert splits it. Before this function is called, `ins` is:
///
/// ```text
/// ins.left    ins.kv    ins.right
/// [10 20]       30        [40]
/// ```
///
/// The map's root is still `ins.left`, so 30 and 40 aren't in the tree yet.
/// After this function returns, the tree is:
///
/// ```text
///         [30]
///        /    \
///   [10 20]  [40]
/// ```
///
/// # Safety
///
/// 1. `ins` must be the split that `insert_recursing` passed to `split_root`,
///    for an insert into the tree of the map behind `dormant_map`. This means
///    that `ins.left` is the map's root, and `ins.right` belongs directly to
///    the right of it.
/// 2. No reference to the map itself that was derived from `dormant_map`'s
///    original borrow may still be in use. Handles to the map's nodes are okay.
unsafe fn push_root_level<K, V, A: AllocatorClone>(
    dormant_map: &mut DormantMutRef<'_, BTreeMap<K, V, A>>,
    alloc: A,
    ins: SplitResult<'_, K, V, marker::LeafOrInternal>,
) {
    // `ins.left` is a handle to the old root, and the lines below reach the
    // same node through the map. This `drop` moves `ins.left` out so that it
    // can't be used alongside that second handle. We retain it for clarity even
    // though clippy flags it as a no-op.
    #[expect(clippy::drop_non_drop)]
    drop(ins.left);
    // SAFETY: The caller guarantees that no reference to the map itself is
    // still in use (obligation 2). Pushing a new root node doesn't invalidate
    // handles to existing nodes.
    let map = unsafe { dormant_map.reborrow() };
    let root = map.root.as_mut().unwrap(); // same as ins.left
    root.push_internal_level(alloc).push(ins.kv.0, ins.kv.1, ins.right)
}
