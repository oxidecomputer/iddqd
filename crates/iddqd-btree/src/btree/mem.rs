// This file is derived from the Rust standard library. It comes from
// `library/alloc/src/collections/btree/mem.rs` in rust-lang/rust, at commit
// 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf (Rust 1.100.1), and has been
// modified by Oxide Computer Company.
//
// The Rust standard library is Copyright (c) The Rust Project Contributors,
// and is licensed under the MIT license or the Apache License, Version 2.0,
// at your option.

use core::{mem, ptr};

/// This replaces the value behind the `v` unique reference by calling the
/// relevant function.
///
/// If a panic occurs in the `change` closure, the entire process will be aborted.
#[inline]
pub(super) fn take_mut<T>(v: &mut T, change: impl FnOnce(T) -> T) {
    replace(v, |value| (change(value), ()))
}

/// This replaces the value behind the `v` unique reference by calling the
/// relevant function, and returns a result obtained along the way.
///
/// If a panic occurs in the `change` closure, the entire process will be aborted.
#[inline]
pub(super) fn replace<T, R>(v: &mut T, change: impl FnOnce(T) -> (T, R)) -> R {
    struct PanicGuard;
    impl Drop for PanicGuard {
        fn drop(&mut self) {
            crate::abort::abort()
        }
    }
    let guard = PanicGuard;
    // SAFETY: v is valid for reads and we write a new value before returning.
    let value = unsafe { ptr::read(v) };
    let (new_value, ret) = change(value);
    // SAFETY: new_value is T and v is valid for writes.
    unsafe {
        ptr::write(v, new_value);
    }
    mem::forget(guard);
    ret
}
