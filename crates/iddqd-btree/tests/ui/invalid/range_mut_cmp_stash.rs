use iddqd_btree::{BTree, Entry};

fn main() {
    let mut tree: BTree<u32> = BTree::new();
    if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&0)) {
        entry.insert(0);
    }

    let mut stashed = Vec::new();
    let range = tree.range_mut(|stored| {
        stashed.push(stored);
        stored.cmp(&0)
    });
    for value in range {
        *value = 1;
    }

    assert_eq!(stashed[0], &0);
}
