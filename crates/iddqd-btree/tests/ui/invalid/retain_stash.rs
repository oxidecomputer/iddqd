use iddqd_btree::{BTree, Entry};

fn main() {
    let mut tree: BTree<u32> = BTree::new();
    if let Entry::Vacant(entry) = tree.entry(|stored| stored.cmp(&0)) {
        entry.insert(0);
    }

    let mut stashed = Vec::new();
    tree.retain(|value| {
        stashed.push(value);
        false
    });

    *stashed[0] = 1;
}
