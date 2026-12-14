// The `range_mut` form of `id_ord_remove_query_stash`. `range_mut` takes its
// bounds as owned keys, so a `Comparable` type that stashes the keys it is
// compared with can't be used as a bound.

use core::cell::Cell;
use core::cmp::Ordering;
use iddqd::{Comparable, Equivalent, IdOrdItem, IdOrdMap, id_upcast};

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

struct Stash<'a> {
    probe: &'static str,
    seen: Cell<Option<&'a str>>,
}

impl<'a> Equivalent<&'a str> for Stash<'a> {
    fn equivalent(&self, key: &&'a str) -> bool {
        *key == self.probe
    }
}

impl<'a> Comparable<&'a str> for Stash<'a> {
    fn compare(&self, key: &&'a str) -> Ordering {
        self.seen.set(Some(*key));
        self.probe.cmp(*key)
    }
}

fn main() {
    let mut map = IdOrdMap::<Item>::new();
    map.insert_unique(Item { id: "foo".to_string() }).unwrap();

    let stash = Stash { probe: "foo", seen: Cell::new(None) };
    for mut item in map.range_mut(&stash..) {
        item.id.push('!');
    }

    let leaked: &str = stash.seen.get().unwrap();
    println!("{leaked}");
}
