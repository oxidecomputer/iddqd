use iddqd_btree::BTree;
use std::panic::UnwindSafe;

fn assert_unwind_safe<T: UnwindSafe>() {}

fn main() {
    assert_unwind_safe::<BTree<&mut u32>>();
}
