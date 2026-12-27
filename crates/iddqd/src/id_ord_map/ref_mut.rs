use super::IdOrdItem;
use crate::support::{
    btree_table::{HASH_STATE, MapBTreeTable},
    map_hash::MapHash,
};
use core::{
    fmt,
    ops::{Deref, DerefMut},
};

/// A mutable reference to an [`IdOrdMap`] entry.
///
/// This is a wrapper around a `&mut T` that panics when dropped, if the
/// borrowed value's key has changed since the value was first mutated through
/// the wrapper.
///
/// # Change detection
///
/// It is illegal to change the keys of a borrowed `&mut T`. `RefMut` attempts
/// to enforce this invariant, and as part of that, [`IdOrdItem::Key`] requires
/// that the key type implement [`Hash`].
///
/// `RefMut` stores the `Hash` output of the key when the value is first
/// borrowed mutably, and recomputes the hash when it is dropped or when
/// [`Self::into_ref`] is called. If the value is only read, then the key isn't
/// hashed. This means that `RefMut` doesn't notice if a key is changed through
/// interior mutability, unless the value is also borrowed mutably first.
///
/// If a key changes, there's a small but non-negligible chance that its hash
/// value stays the same[^collision-chance]. In that case, the map will no
/// longer function correctly and might panic on access. This will not introduce
/// memory safety issues, however.
///
/// It is also possible to deliberately write pathological `Hash`
/// implementations that collide more often. (Don't do this.)
///
/// Also, `RefMut`'s hash detection will not function if [`mem::forget`] is
/// called on it. If a key is changed and `mem::forget` is then called on the
/// `RefMut`, the [`IdOrdMap`] will no longer function correctly and might panic
/// on access. This will not introduce memory safety issues, however.
///
/// The issues here are similar to using interior mutability (e.g. `RefCell` or
/// `Mutex`) to mutate keys in a regular `HashMap`.
///
/// [`mem::forget`]: std::mem::forget
///
/// [^collision-chance]: The output of `Hash` is a [`u64`], so the probability
/// of an individual hash colliding by chance is 1/2⁶⁴. Due to the [birthday
/// problem], the probability of a collision by chance reaches 10⁻⁶ within
/// around 6 × 10⁶ elements.
///
/// [`Hash`]: core::hash::Hash
/// [`IdOrdMap`]: crate::IdOrdMap
/// [birthday problem]: https://en.wikipedia.org/wiki/Birthday_problem#Probability_table
pub struct RefMut<'a, T: IdOrdItem> {
    inner: Option<RefMutInner<'a, T>>,
}

impl<'a, T: IdOrdItem> RefMut<'a, T> {
    #[inline]
    pub(super) fn new(borrowed: &'a mut T) -> Self {
        Self { inner: Some(RefMutInner { hash: None, borrowed }) }
    }

    /// Converts this `RefMut` into a `&'a T`.
    pub fn into_ref(mut self) -> &'a T {
        let inner = self.inner.take().unwrap();
        inner.into_ref()
    }

    /// Borrows self into a shorter-lived `RefMut`.
    ///
    /// This `RefMut` will also check hash equality on drop, if the value has been
    /// mutated through it or through `self`.
    pub fn reborrow<'b>(&'b mut self) -> RefMut<'b, T> {
        let inner = self.inner.as_mut().unwrap();
        RefMut {
            inner: Some(RefMutInner {
                hash: inner.hash.clone(),
                borrowed: &mut *inner.borrowed,
            }),
        }
    }
}

impl<'a, T: IdOrdItem> Drop for RefMut<'a, T> {
    #[inline]
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            inner.into_ref();
        }
    }
}

impl<'a, T: IdOrdItem> Deref for RefMut<'a, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.inner.as_ref().unwrap().borrowed
    }
}

impl<'a, T: IdOrdItem> DerefMut for RefMut<'a, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let inner = self.inner.as_mut().unwrap();
        // Use `T::key(..)` rather than `.key()` to force the key trait function
        // to be called for `T` rather than `&mut T`.
        inner.hash.get_or_insert_with(|| {
            MapBTreeTable::compute_hash(T::key(inner.borrowed))
        });
        inner.borrowed
    }
}

impl<'a, T: IdOrdItem + fmt::Debug> fmt::Debug for RefMut<'a, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.inner {
            Some(ref inner) => inner.fmt(f),
            None => {
                f.debug_struct("RefMut").field("borrowed", &"missing").finish()
            }
        }
    }
}

struct RefMutInner<'a, T: IdOrdItem> {
    // The key's hash before any changes, or `None` if the value hasn't been
    // borrowed mutably yet.
    hash: Option<MapHash>,
    borrowed: &'a mut T,
}

impl<'a, T: IdOrdItem> RefMutInner<'a, T> {
    #[inline]
    fn into_ref(self) -> &'a T {
        let borrowed: &'a T = self.borrowed;
        if let Some(hash) = self.hash
            && !hash.is_same_hash(&HASH_STATE, borrowed.key())
        {
            panic!("key changed during RefMut borrow");
        }

        borrowed
    }
}

impl<T: IdOrdItem + fmt::Debug> fmt::Debug for RefMutInner<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.borrowed.fmt(f)
    }
}
