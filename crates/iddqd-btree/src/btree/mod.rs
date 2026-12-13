// This file is derived from the Rust standard library. It comes from
// `library/alloc/src/collections/btree/mod.rs` in rust-lang/rust, at commit
// 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf (Rust 1.100.1), and has been
// modified by Oxide Computer Company.
//
// The Rust standard library is Copyright (c) The Rust Project Contributors,
// and is licensed under the MIT license or the Apache License, Version 2.0,
// at your option.

mod borrow;
mod fix;
pub(super) mod map;
mod mem;
mod navigate;
mod node;
#[cfg(soteria)]
mod proofs;
mod remove;
mod search;
