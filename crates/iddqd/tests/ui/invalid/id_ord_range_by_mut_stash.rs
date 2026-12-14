use iddqd::{IdOrdItem, IdOrdMap, id_ord_map::CmpKey, id_upcast};

#[derive(Debug)]
struct Item {
    id: String,
}

impl IdOrdItem for Item {
    type Key<'a> = &'a str;

    fn key(&self) -> Self::Key<'_> {
        &self.id
    }

    id_upcast!();
}

fn main() {
    let mut map = IdOrdMap::<Item>::new();
    map.insert_unique(Item { id: "foo".to_string() }).unwrap();

    let mut copied: Vec<&str> = Vec::new();
    for mut item in map.range_by_mut(|key| {
        copied.push(*key);
        key.cmp(&"foo")
    }) {
        item.id.push('!');
    }
    println!("{copied:?}");

    let mut unwrapped: Vec<&str> = Vec::new();
    for mut item in map.range_by_mut(|key| {
        let key = CmpKey::into_inner(key);
        unwrapped.push(key);
        key.cmp("foo")
    }) {
        item.id.push('!');
    }
    println!("{unwrapped:?}");
}
