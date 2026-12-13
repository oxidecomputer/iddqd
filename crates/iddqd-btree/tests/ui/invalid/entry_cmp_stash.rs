use iddqd_btree::{BTree, Entry};

fn main() {
    let mut tree: BTree<u32> = BTree::new();
    if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&0)) {
        entry.insert(0);
    }

    let mut stashed = Vec::new();
    let entry = tree.entry(|stored| {
        stashed.push(stored);
        stored.cmp(&0)
    });
    if let Entry::Occupied(mut entry) = entry {
        *entry.get_mut() = 1;
    }

    assert_eq!(stashed[0], &0);
}
