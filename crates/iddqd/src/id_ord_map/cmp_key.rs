use super::IdOrdItem;
use core::{fmt, marker::PhantomData, ops::Deref};

/// An item's key, as provided to the comparator closures of
/// [`IdOrdMap::range_by`] and [`IdOrdMap::range_by_mut`].
///
/// `CmpKey` dereferences to [`T::Key`], so the key's fields and methods are
/// reachable through it. For example, with a `(u32, u32)` key, `key.0` and
/// `key.cmp(&(3, 0))` both reach the tuple. Operators and `match` don't
/// dereference automatically, so write `*key` explicitly for them, for example
/// as `*key < (3, 0)`. To take the key out of the wrapper, use
/// [`CmpKey::into_inner`].
///
/// For what the closure is expected to return, see the documentation for
/// [`IdOrdMap::range_by`].
///
/// # Why this is a wrapper
///
/// For soundness reasons, [`IdOrdMap::range_by_mut`]'s closure has to accept a
/// key of any lifetime. The natural way to write that is as `for<'k>
/// FnMut(T::Key<'k>) -> Ordering`, but with that approach, current versions
/// of Rust would require `T: 'static`. This would mean that
/// [`IdOrdMap::range_by_mut`] wouldn't work for cases where `T` is borrowed.
///
/// `CmpKey` is a layer of indirection to work around this Rust compiler defect.
///
/// [`IdOrdMap::range_by`] doesn't have this problem, but it takes a `CmpKey` as
/// well for consistency.
///
/// # Examples
///
/// ```
/// use iddqd::{IdOrdItem, IdOrdMap, id_upcast};
/// use std::cmp::Ordering;
///
/// #[derive(Debug)]
/// struct Item {
///     id: u32,
/// }
///
/// impl IdOrdItem for Item {
///     type Key<'a> = u32;
///
///     fn key(&self) -> Self::Key<'_> {
///         self.id
///     }
///
///     id_upcast!();
/// }
///
/// let mut map = IdOrdMap::new();
/// for id in [1, 3, 5, 8, 13] {
///     map.insert_unique(Item { id }).unwrap();
/// }
///
/// // For `match`, use `*key`.
/// let range = map.range_by(|key| match *key {
///     ..3 => Ordering::Less,
///     3..8 => Ordering::Equal,
///     8.. => Ordering::Greater,
/// });
/// assert_eq!(range.map(|item| item.id).collect::<Vec<_>>(), [3, 5]);
///
/// // For comparison operators, use `*key`.
/// let range = map.range_by(|key| {
///     if *key < 5 {
///         Ordering::Less
///     } else if *key <= 8 {
///         Ordering::Equal
///     } else {
///         Ordering::Greater
///     }
/// });
/// assert_eq!(range.map(|item| item.id).collect::<Vec<_>>(), [5, 8]);
///
/// // The key's own methods can be called without `*key`.
/// let range = map.range_by(|key| key.cmp(&8));
/// assert_eq!(range.map(|item| item.id).collect::<Vec<_>>(), [8]);
/// ```
///
/// [`IdOrdMap::range_by`]: crate::IdOrdMap::range_by
/// [`IdOrdMap::range_by_mut`]: crate::IdOrdMap::range_by_mut
/// [`T::Key`]: crate::IdOrdItem::Key
pub struct CmpKey<'k, T: IdOrdItem + 'k> {
    key: T::Key<'k>,
    // With `key` as the only field, rustc (as of 1.100.1) rejects a comparator
    // passed to `range_by_mut` as `&mut F` or `Box<dyn FnMut>`, unless `T:
    // 'static`. This second field avoids that.
    marker: PhantomData<fn() -> &'k T>,
}

impl<'k, T: IdOrdItem + 'k> CmpKey<'k, T> {
    #[inline]
    pub(super) fn new(key: T::Key<'k>) -> Self {
        Self { key, marker: PhantomData }
    }

    /// Extracts the key out of the wrapper.
    ///
    /// This is an associated function rather than a method, so that it can't
    /// be confused with a method on the key that is also called `into_inner`.
    /// Call it as `CmpKey::into_inner(key)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use iddqd::{IdOrdItem, IdOrdMap, id_ord_map::CmpKey, id_upcast};
    ///
    /// #[derive(Debug)]
    /// struct Item {
    ///     name: String,
    /// }
    ///
    /// impl IdOrdItem for Item {
    ///     type Key<'a> = &'a str;
    ///
    ///     fn key(&self) -> Self::Key<'_> {
    ///         &self.name
    ///     }
    ///
    ///     id_upcast!();
    /// }
    ///
    /// let mut map = IdOrdMap::new();
    /// for name in ["apple", "banana", "cherry"] {
    ///     map.insert_unique(Item { name: name.to_owned() }).unwrap();
    /// }
    ///
    /// let range = map.range_by(|key| {
    ///     let name: &str = CmpKey::into_inner(key);
    ///     name.cmp("banana")
    /// });
    /// let names: Vec<_> = range.map(|item| item.name.as_str()).collect();
    /// assert_eq!(names, ["banana"]);
    /// ```
    #[inline]
    pub fn into_inner(this: Self) -> T::Key<'k> {
        this.key
    }
}

impl<'k, T: IdOrdItem + 'k> Deref for CmpKey<'k, T> {
    type Target = T::Key<'k>;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.key
    }
}

impl<'k, T: IdOrdItem + 'k> fmt::Debug for CmpKey<'k, T>
where
    T::Key<'k>: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.key.fmt(f)
    }
}
