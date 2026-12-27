use iddqd::{
    BiHashItem, IdHashItem, IdOrdItem, TriHashItem, bi_hash_map, bi_upcast,
    id_hash_map, id_ord_map, id_upcast, tri_hash_map, tri_upcast,
};

/// An item that implements neither `Clone` nor `Default`.
struct Item {
    id: u32,
}

impl IdHashItem for Item {
    type Key<'a> = u32;

    fn key(&self) -> Self::Key<'_> {
        self.id
    }

    id_upcast!();
}

impl IdOrdItem for Item {
    type Key<'a> = u32;

    fn key(&self) -> Self::Key<'_> {
        self.id
    }

    id_upcast!();
}

impl BiHashItem for Item {
    type K1<'a> = u32;
    type K2<'a> = u32;

    fn key1(&self) -> Self::K1<'_> {
        self.id
    }

    fn key2(&self) -> Self::K2<'_> {
        self.id
    }

    bi_upcast!();
}

impl TriHashItem for Item {
    type K1<'a> = u32;
    type K2<'a> = u32;
    type K3<'a> = u32;

    fn key1(&self) -> Self::K1<'_> {
        self.id
    }

    fn key2(&self) -> Self::K2<'_> {
        self.id
    }

    fn key3(&self) -> Self::K3<'_> {
        self.id
    }

    tri_upcast!();
}

fn assert_clone<T: Clone>() {}
fn assert_default<T: Default>() {}

#[test]
fn shared_iterators_do_not_add_bounds_on_items() {
    assert_clone::<id_hash_map::Iter<'_, Item>>();
    assert_clone::<bi_hash_map::Iter<'_, Item>>();
    assert_clone::<tri_hash_map::Iter<'_, Item>>();
    assert_clone::<id_ord_map::Iter<'_, Item>>();
    assert_clone::<id_ord_map::Range<'_, Item>>();
    assert_clone::<id_ord_map::ChunkBy<'_, Item, fn(&Item, &Item) -> bool>>();
    assert_clone::<id_ord_map::ChunkByKey<'_, Item, fn(&Item) -> u32>>();

    assert_default::<id_hash_map::Iter<'_, Item>>();
    assert_default::<bi_hash_map::Iter<'_, Item>>();
    assert_default::<tri_hash_map::Iter<'_, Item>>();
}
