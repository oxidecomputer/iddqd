// This file is derived from the Rust standard library. It comes from
// `library/alloc/src/collections/btree/borrow/tests.rs` in rust-lang/rust, at commit
// 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf (Rust 1.100.1), and has been
// modified by Oxide Computer Company.
//
// The Rust standard library is Copyright (c) The Rust Project Contributors,
// and is licensed under the MIT license or the Apache License, Version 2.0,
// at your option.

// The unsafe blocks in this file that came from std don't have safety comments
// yet. Remove this once they do.
#![expect(clippy::undocumented_unsafe_blocks)]

use super::DormantMutRef;

#[test]
fn test_borrow() {
    let mut data = 1;
    let mut stack = vec![];
    let mut rr = &mut data;
    for factor in [2, 3, 7].iter() {
        let (r, dormant_r) = DormantMutRef::new(rr);
        rr = r;
        assert_eq!(*rr, 1);
        stack.push((factor, dormant_r));
    }
    while let Some((factor, dormant_r)) = stack.pop() {
        let r = unsafe { dormant_r.awaken() };
        *r *= factor;
    }
    assert_eq!(data, 42);
}
