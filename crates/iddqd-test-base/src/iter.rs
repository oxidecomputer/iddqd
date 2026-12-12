use std::iter::FusedIterator;

/// Drains an iterator into a `Vec`, checking the [`ExactSizeIterator`] and
/// [`FusedIterator`] contracts at every step along the way.
///
/// This checks that:
///
/// * Before each call to `next`, `len` and `size_hint` must both report exactly
///   the number of items still to come.
/// * After the iterator is exhausted it must keep returning `None` and
///   reporting a length of zero.
pub fn collect_exact_size<I: ExactSizeIterator + FusedIterator>(
    mut iter: I,
    expected_len: usize,
    what: &str,
) -> Vec<I::Item> {
    let mut out = Vec::with_capacity(expected_len);
    let mut remaining = expected_len;
    loop {
        assert_eq!(
            iter.len(),
            remaining,
            "{what}: len() with {} of {expected_len} items yielded",
            out.len(),
        );
        assert_eq!(
            iter.size_hint(),
            (remaining, Some(remaining)),
            "{what}: size_hint() with {} of {expected_len} items yielded",
            out.len(),
        );
        match iter.next() {
            Some(item) => {
                assert!(
                    remaining > 0,
                    "{what}: yielded more than {expected_len} items",
                );
                out.push(item);
                remaining -= 1;
            }
            None => break,
        }
    }
    assert_eq!(
        remaining,
        0,
        "{what}: ended after {} of {expected_len} items",
        out.len(),
    );

    // FusedIterator: once exhausted, stays exhausted.
    for _ in 0..3 {
        assert!(iter.next().is_none(), "{what}: resumed after returning None");
        assert_eq!(iter.len(), 0, "{what}: len() after exhaustion");
        assert_eq!(
            iter.size_hint(),
            (0, Some(0)),
            "{what}: size_hint() after exhaustion",
        );
    }

    out
}
