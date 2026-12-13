//! Benchmarks for iddqd.
//!
//! # Workloads
//!
//! * `get/...` — point lookup on a filled map. Swept across a wide
//!   size range because the routine is cheap enough per iteration to
//!   probe cache/scaling effects.
//! * `get_random/...` — point lookup on a filled map with random keys.
//!   Measures the typical cost of a lookup. Also compares `BTree` without
//!   `ItemSet`, and a sorted `Vec` as a control.
//! * `bulk_insert/...` — insert `N` records into a fresh map.
//! * `churn/...` — pre-fill, then remove + reinsert the same key at
//!   steady state.
//! * `iter/...` — full iteration over a populated map.
//! * `shrink_to_fit/...` — pre-fill, scatter ~50% holes, compact.
//! * `ref_mut/id_ord_map` — `IdOrdMap`'s mutable-reference guard
//!   overhead.
//! * `iter_mut/...` — full mutable iteration over a populated map, touching
//!   each item. For `IdOrdMap` this creates and drops one `RefMut` per item.
//! * `entry_or_insert/...` — pre-fill, then `entry(key).or_insert(...)` for
//!   keys that are already present, i.e. the cost of an entry-API lookup.
//! * `and_modify/...` — pre-fill, then `entry(key).and_modify(...)` at steady
//!   state. For `IdOrdMap` this exercises the entry API's key-change check.
//! * `insert_entry/...` — pre-fill, then remove + reinsert the same key via
//!   `entry(key).insert_entry(...)` at steady state.
//! * `retain/...` — pre-fill, then retain every other item. For `IdOrdMap`
//!   this exercises the per-item key-change check on the `retain` path.
//!
//! # Large records
//!
//! `get_large/...`, `bulk_insert_large/...` and `iter_large/...` are variants
//! of `get`, `bulk_insert`, and `iter` that store a 1 KiB inline payload per
//! record (`RecordLarge*U32`) and sweep up to 1 M items. These expose costs
//! that are invisible at the small-record sizes: chiefly the per-element
//! memcpy when the backing storage reallocs.

use criterion::{
    BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main,
};
use iddqd::{DefaultHashBuilder, IdHashMap, IdOrdMap};
use iddqd_benches::{
    RecordBorrowedU32, RecordLargeBorrowedU32, RecordLargeOwnedU32,
    RecordOwnedU32,
};
use iddqd_btree::{BTree, Entry};
use iddqd_test_utils::test_item::{TestItem, TestKey1};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    hint::black_box,
};

/// Size sweep for `get` benches. The routine is fast enough per
/// iteration to cover several orders of magnitude.
const GET_SIZES: &[usize] =
    &[1, 10, 100, 1_000, 10_000, 50_000, 100_000, 500_000, 1_000_000];

/// Size sweep for the remaining workloads. Each iteration does a full
/// insert / churn / iter / shrink pass, so the range is kept narrow.
/// Chosen to span cache-resident, L2/L3, and main-memory regimes.
const SIZES: &[usize] = &[100, 10_000, 100_000];

/// Size sweep for the `*_large` benchmarks, which have a ~1 KiB inline payload
/// per record. The larger batch sizes are enough to blow past L3 cache on every
/// consumer-class CPU, and exercise the realloc-and-memcpy cost that resizing
/// the backing storage incurs on a populated map.
const LARGE_SIZES: &[usize] = &[1_000, 10_000, 100_000, 1_000_000];

/// Number of remove + reinsert pairs per churn iteration.
const CHURN_OPS: usize = 1_000;

// ---------- get -------------------------------------------------------------

/// Builds a map of size `N` via `build`, then measures `get` on the map across
/// all iterations.
fn bench_get<M, B, G>(
    c: &mut Criterion,
    name: &str,
    sizes: &[usize],
    build: B,
    get: G,
) where
    B: Fn(usize) -> M,
    G: Fn(&M),
{
    let mut group = c.benchmark_group(name);
    for &size in sizes {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                // Share the same map across all iterations. This is fine since
                // `get` doesn't mutate it.
                let map = build(size);
                b.iter(|| get(black_box(&map)));
            },
        );
    }
    group.finish();
}

fn get_std_hash_map(c: &mut Criterion) {
    bench_get(
        c,
        "get/std_hash_map",
        GET_SIZES,
        |n| {
            let mut m = HashMap::with_hasher(DefaultHashBuilder::default());
            for i in 0..n as u32 {
                m.insert(i, RecordOwnedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_std_btree_map(c: &mut Criterion) {
    bench_get(
        c,
        "get/std_btree_map",
        GET_SIZES,
        |n| {
            let mut m = BTreeMap::new();
            for i in 0..n as u32 {
                m.insert(i, RecordOwnedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_id_hash_map_owned(c: &mut Criterion) {
    bench_get(
        c,
        "get/id_hash_map/owned",
        GET_SIZES,
        |n| {
            let mut m = IdHashMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordOwnedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_id_hash_map_borrowed(c: &mut Criterion) {
    bench_get(
        c,
        "get/id_hash_map/borrowed",
        GET_SIZES,
        |n| {
            let mut m = IdHashMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordBorrowedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_id_ord_map_owned(c: &mut Criterion) {
    bench_get(
        c,
        "get/id_ord_map/owned",
        GET_SIZES,
        |n| {
            let mut m = IdOrdMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordOwnedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_id_ord_map_borrowed(c: &mut Criterion) {
    bench_get(
        c,
        "get/id_ord_map/borrowed",
        GET_SIZES,
        |n| {
            let mut m = IdOrdMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordBorrowedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

// ---------- get_large -------------------------------------------------------

fn get_large_std_hash_map(c: &mut Criterion) {
    bench_get(
        c,
        "get_large/std_hash_map",
        LARGE_SIZES,
        |n| {
            let mut m = HashMap::with_hasher(DefaultHashBuilder::default());
            for i in 0..n as u32 {
                m.insert(i, RecordLargeOwnedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_large_std_btree_map(c: &mut Criterion) {
    bench_get(
        c,
        "get_large/std_btree_map",
        LARGE_SIZES,
        |n| {
            let mut m = BTreeMap::new();
            for i in 0..n as u32 {
                m.insert(i, RecordLargeOwnedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_large_id_hash_map_owned(c: &mut Criterion) {
    bench_get(
        c,
        "get_large/id_hash_map/owned",
        LARGE_SIZES,
        |n| {
            let mut m = IdHashMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordLargeOwnedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_large_id_hash_map_borrowed(c: &mut Criterion) {
    bench_get(
        c,
        "get_large/id_hash_map/borrowed",
        LARGE_SIZES,
        |n| {
            let mut m = IdHashMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordLargeBorrowedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_large_id_ord_map_owned(c: &mut Criterion) {
    bench_get(
        c,
        "get_large/id_ord_map/owned",
        LARGE_SIZES,
        |n| {
            let mut m = IdOrdMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordLargeOwnedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

fn get_large_id_ord_map_borrowed(c: &mut Criterion) {
    bench_get(
        c,
        "get_large/id_ord_map/borrowed",
        LARGE_SIZES,
        |n| {
            let mut m = IdOrdMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordLargeBorrowedU32::new(i));
            }
            m
        },
        |m| {
            m.get(&0);
        },
    );
}

// ---------- get_random ------------------------------------------------------

/// Size sweep for the `get_random` benches.
const GET_RANDOM_SIZES: &[usize] =
    &[1, 10, 100, 1_000, 10_000, 100_000, 1_000_000];

/// Size sweep for the linear scan in `get_random`, which is too slow to be
/// worth measuring on large inputs.
const GET_RANDOM_LINEAR_SIZES: &[usize] = &[1, 10, 100, 1_000];

/// The number of keys that a `get_random` bench cycles through.
///
/// This is a power of two so that the cycle is a mask, and large enough that
/// the processor's branch predictor can't learn the sequence of lookups.
const GET_RANDOM_KEYS: usize = 4096;

/// Returns `GET_RANDOM_KEYS` keys that are all present in a map holding
/// `0..size`, in a fixed pseudorandom order.
fn random_keys(size: usize) -> Vec<u32> {
    // This is a 64-bit linear congruential generator with Knuth's MMIX
    // constants. It keeps the keys the same from run to run without a
    // dependency on a random number crate.
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    (0..GET_RANDOM_KEYS)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((state >> 33) % size as u64) as u32
        })
        .collect()
}

/// Builds a collection of size `N` via `build`, then measures one `get` per
/// iteration, each for a different key that is present.
///
/// The `get` callback is supposed to return whether the key was found. The
/// result is passed to `black_box` so that the lookup can't be optimized away.
///
/// Unlike `bench_get`, which always looks up key 0, this measures a typical
/// lookup.
fn bench_get_random<M, B, G>(
    c: &mut Criterion,
    name: &str,
    sizes: &[usize],
    build: B,
    get: G,
) where
    B: Fn(usize) -> M,
    G: Fn(&M, u32) -> bool,
{
    let mut group = c.benchmark_group(name);
    for &size in sizes {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let map = build(size);
                let keys = random_keys(size);
                let mut next = 0;
                b.iter(|| {
                    let key = keys[next];
                    next = (next + 1) % GET_RANDOM_KEYS;
                    black_box(get(black_box(&map), key))
                });
            },
        );
    }
    group.finish();
}

fn get_random_std_btree_set(c: &mut Criterion) {
    bench_get_random(
        c,
        "get_random/std_btree_set",
        GET_RANDOM_SIZES,
        |n| (0..n as u32).collect::<BTreeSet<u32>>(),
        |set, key| set.contains(&key),
    );
}

fn get_random_btree(c: &mut Criterion) {
    bench_get_random(
        c,
        "get_random/btree",
        GET_RANDOM_SIZES,
        |n| {
            let mut tree = BTree::new();
            for i in 0..n as u32 {
                match tree.entry(|stored: &u32| stored.cmp(&i)) {
                    Entry::Occupied(_) => {
                        panic!("each key is inserted once")
                    }
                    Entry::Vacant(entry) => {
                        entry.insert(i);
                    }
                }
            }
            tree
        },
        |tree, key| tree.find(|stored| stored.cmp(&key)).is_some(),
    );
}

fn get_random_sorted_vec_binary(c: &mut Criterion) {
    bench_get_random(
        c,
        "get_random/sorted_vec_binary",
        GET_RANDOM_SIZES,
        |n| (0..n as u32).collect::<Vec<u32>>(),
        |vec, key| vec.binary_search(&key).is_ok(),
    );
}

fn get_random_sorted_vec_linear(c: &mut Criterion) {
    bench_get_random(
        c,
        "get_random/sorted_vec_linear",
        GET_RANDOM_LINEAR_SIZES,
        |n| (0..n as u32).collect::<Vec<u32>>(),
        |vec, key| {
            // The scan stops at the first element that isn't less than the key,
            // matching searches within a B-tree node.
            vec.iter().find(|&&stored| stored >= key) == Some(&key)
        },
    );
}

fn get_random_std_btree_map(c: &mut Criterion) {
    bench_get_random(
        c,
        "get_random/std_btree_map",
        GET_RANDOM_SIZES,
        |n| {
            let mut m = BTreeMap::new();
            for i in 0..n as u32 {
                m.insert(i, RecordOwnedU32::new(i));
            }
            m
        },
        |m, key| m.get(&key).is_some(),
    );
}

fn get_random_id_ord_map(c: &mut Criterion) {
    bench_get_random(
        c,
        "get_random/id_ord_map",
        GET_RANDOM_SIZES,
        |n| {
            let mut m = IdOrdMap::new();
            for i in 0..n as u32 {
                m.insert_overwrite(RecordOwnedU32::new(i));
            }
            m
        },
        |m, key| m.get(&key).is_some(),
    );
}

// ---------- bulk_insert -----------------------------------------------------

fn bulk_insert_std_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("bulk_insert/std_hash_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || (),
                    |_| {
                        let mut map =
                            HashMap::with_hasher(DefaultHashBuilder::default());
                        for i in 0..size as u32 {
                            map.insert(i, RecordOwnedU32::new(i));
                        }
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn bulk_insert_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("bulk_insert/std_btree_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || (),
                    |_| {
                        let mut map = BTreeMap::new();
                        for i in 0..size as u32 {
                            map.insert(i, RecordOwnedU32::new(i));
                        }
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn bulk_insert_id_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("bulk_insert/id_hash_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || (),
                    |_| {
                        let mut map = IdHashMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                        }
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn bulk_insert_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("bulk_insert/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || (),
                    |_| {
                        let mut map = IdOrdMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                        }
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

// ---------- bulk_insert_large -----------------------------------------------

fn bulk_insert_large_std_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("bulk_insert_large/std_hash_map");
    for &size in LARGE_SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || (),
                    |_| {
                        let mut map =
                            HashMap::with_hasher(DefaultHashBuilder::default());
                        for i in 0..size as u32 {
                            map.insert(i, RecordLargeOwnedU32::new(i));
                        }
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn bulk_insert_large_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("bulk_insert_large/std_btree_map");
    for &size in LARGE_SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || (),
                    |_| {
                        let mut map = BTreeMap::new();
                        for i in 0..size as u32 {
                            map.insert(i, RecordLargeOwnedU32::new(i));
                        }
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn bulk_insert_large_id_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("bulk_insert_large/id_hash_map");
    for &size in LARGE_SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || (),
                    |_| {
                        let mut map = IdHashMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordLargeOwnedU32::new(i))
                                .unwrap();
                        }
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn bulk_insert_large_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("bulk_insert_large/id_ord_map");
    for &size in LARGE_SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || (),
                    |_| {
                        let mut map = IdOrdMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordLargeOwnedU32::new(i))
                                .unwrap();
                        }
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

// ---------- churn -----------------------------------------------------------

/// Churn workload: pre-fill with `size` records, then run `CHURN_OPS`
/// iterations where each iteration removes a key and inserts the same
/// record back.
fn churn_std_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("churn/std_hash_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched_ref(
                    || {
                        let mut map =
                            HashMap::with_hasher(DefaultHashBuilder::default());
                        for i in 0..size as u32 {
                            map.insert(i, RecordOwnedU32::new(i));
                        }
                        map
                    },
                    |map| {
                        let size = size as u32;
                        for step in 0..CHURN_OPS as u32 {
                            let key = step % size;
                            let v = map.remove(&key).unwrap();
                            map.insert(key, v);
                        }
                    },
                    // We use 8 batches. The benchmark alters internal state so
                    // that reusing one input for two long drifts away from the
                    // initial state. The number here is an attempt to find a
                    // balance between this concern and expensive setup.
                    BatchSize::NumBatches(8),
                );
            },
        );
    }
    group.finish();
}

fn churn_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("churn/std_btree_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched_ref(
                    || {
                        let mut map = BTreeMap::new();
                        for i in 0..size as u32 {
                            map.insert(i, RecordOwnedU32::new(i));
                        }
                        map
                    },
                    |map| {
                        let size = size as u32;
                        for step in 0..CHURN_OPS as u32 {
                            let key = step % size;
                            let v = map.remove(&key).unwrap();
                            map.insert(key, v);
                        }
                    },
                    // We use 8 batches. The benchmark alters internal state so
                    // that reusing one input for two long drifts away from the
                    // initial state. The number here is an attempt to find a
                    // balance between this concern and expensive setup.
                    BatchSize::NumBatches(8),
                );
            },
        );
    }
    group.finish();
}

fn churn_id_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("churn/id_hash_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched_ref(
                    || {
                        let mut map = IdHashMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                        }
                        map
                    },
                    |map| {
                        let size = size as u32;
                        for step in 0..CHURN_OPS as u32 {
                            let key = step % size;
                            let v = map.remove(key).unwrap();
                            map.insert_unique(v).unwrap();
                        }
                    },
                    // We use 8 batches. The benchmark alters internal state so
                    // that reusing one input for two long drifts away from the
                    // initial state. The number here is an attempt to find a
                    // balance between this concern and expensive setup.
                    BatchSize::NumBatches(8),
                );
            },
        );
    }
    group.finish();
}

fn churn_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("churn/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched_ref(
                    || {
                        let mut map = IdOrdMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                        }
                        map
                    },
                    |map| {
                        let size = size as u32;
                        for step in 0..CHURN_OPS as u32 {
                            let key = step % size;
                            let v = map.remove(key).unwrap();
                            map.insert_unique(v).unwrap();
                        }
                    },
                    // We use 8 batches. The benchmark alters internal state so
                    // that reusing one input for two long drifts away from the
                    // initial state. The number here is an attempt to find a
                    // balance between this concern and expensive setup.
                    BatchSize::NumBatches(8),
                );
            },
        );
    }
    group.finish();
}

// ---------- iter ------------------------------------------------------------

fn iter_std_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter/std_hash_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map =
                    HashMap::with_hasher(DefaultHashBuilder::default());
                for i in 0..size as u32 {
                    map.insert(i, RecordOwnedU32::new(i));
                }
                b.iter(|| {
                    let mut sum: u64 = 0;
                    for r in map.values() {
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

fn iter_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter/std_btree_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = BTreeMap::new();
                for i in 0..size as u32 {
                    map.insert(i, RecordOwnedU32::new(i));
                }
                b.iter(|| {
                    let mut sum: u64 = 0;
                    for r in map.values() {
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

fn iter_id_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter/id_hash_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = IdHashMap::new();
                for i in 0..size as u32 {
                    map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                }
                b.iter(|| {
                    let mut sum: u64 = 0;
                    for r in &map {
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

fn iter_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = IdOrdMap::new();
                for i in 0..size as u32 {
                    map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                }
                b.iter(|| {
                    let mut sum: u64 = 0;
                    for r in &map {
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

// ---------- iter_large ------------------------------------------------------

fn iter_large_std_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter_large/std_hash_map");
    for &size in LARGE_SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map =
                    HashMap::with_hasher(DefaultHashBuilder::default());
                for i in 0..size as u32 {
                    map.insert(i, RecordLargeOwnedU32::new(i));
                }
                b.iter(|| {
                    let mut sum: u64 = 0;
                    for r in map.values() {
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

fn iter_large_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter_large/std_btree_map");
    for &size in LARGE_SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = BTreeMap::new();
                for i in 0..size as u32 {
                    map.insert(i, RecordLargeOwnedU32::new(i));
                }
                b.iter(|| {
                    let mut sum: u64 = 0;
                    for r in map.values() {
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

fn iter_large_id_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter_large/id_hash_map");
    for &size in LARGE_SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = IdHashMap::new();
                for i in 0..size as u32 {
                    map.insert_unique(RecordLargeOwnedU32::new(i)).unwrap();
                }
                b.iter(|| {
                    let mut sum: u64 = 0;
                    for r in &map {
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

fn iter_large_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter_large/id_ord_map");
    for &size in LARGE_SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = IdOrdMap::new();
                for i in 0..size as u32 {
                    map.insert_unique(RecordLargeOwnedU32::new(i)).unwrap();
                }
                b.iter(|| {
                    let mut sum: u64 = 0;
                    for r in &map {
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

// ---------- shrink_to_fit ---------------------------------------------------

/// Pre-fill with `size` records, remove every other key to scatter
/// ~50% holes, then shrink.
///
/// `BTreeMap` has no `shrink_to_fit`, so only `HashMap` is included
/// among the std comparators.
fn shrink_to_fit_std_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("shrink_to_fit/std_hash_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || {
                        let mut map =
                            HashMap::with_hasher(DefaultHashBuilder::default());
                        for i in 0..size as u32 {
                            map.insert(i, RecordOwnedU32::new(i));
                        }
                        for i in (0..size as u32).step_by(2) {
                            map.remove(&i).unwrap();
                        }
                        map
                    },
                    |mut map| {
                        map.shrink_to_fit();
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn shrink_to_fit_id_hash_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("shrink_to_fit/id_hash_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || {
                        let mut map = IdHashMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                        }
                        for i in (0..size as u32).step_by(2) {
                            map.remove(i).unwrap();
                        }
                        map
                    },
                    |mut map| {
                        map.shrink_to_fit();
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn shrink_to_fit_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("shrink_to_fit/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || {
                        let mut map = IdOrdMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                        }
                        for i in (0..size as u32).step_by(2) {
                            map.remove(i).unwrap();
                        }
                        map
                    },
                    |mut map| {
                        map.shrink_to_fit();
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration. (This is similar to iter_with_large_drop,
                    // except the latter will drop returned values in batches.)
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

// ---------- ref_mut ---------------------------------------------------------

/// Benchmarks the overhead of `IdOrdMap::get_mut`'s `RefMut` guard.
fn ref_mut_id_ord_map(c: &mut Criterion) {
    c.bench_function("ref_mut/id_ord_map", |b| {
        // Share the same map across all iterations. The benchmark doesn't alter
        // the map in a way that affects `ref_mut`.
        let mut map = IdOrdMap::new();
        map.insert_overwrite(TestItem::new(1, 'a', "foo", "bar"));
        b.iter(|| {
            let mut item =
                black_box(&mut map).get_mut(TestKey1::new(&1)).unwrap();
            item.key2 = 'b';
            drop(item);
        });
    });
}

// ---------- iter_mut --------------------------------------------------------

fn iter_mut_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter_mut/std_btree_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = BTreeMap::new();
                for i in 0..size as u32 {
                    map.insert(i, RecordOwnedU32::new(i));
                }
                b.iter(|| {
                    for r in map.values_mut() {
                        r.data.clear();
                    }
                });
            },
        );
    }
    group.finish();
}

fn iter_mut_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("iter_mut/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = IdOrdMap::new();
                for i in 0..size as u32 {
                    map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                }
                b.iter(|| {
                    for mut r in map.iter_mut() {
                        r.data.clear();
                    }
                });
            },
        );
    }
    group.finish();
}

// ---------- entry_or_insert -------------------------------------------------

/// Pre-fill with `size` records, then run `CHURN_OPS` `or_insert` calls
/// against existing keys, so that no insertion happens.
fn entry_or_insert_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("entry_or_insert/std_btree_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = BTreeMap::new();
                for i in 0..size as u32 {
                    map.insert(i, RecordOwnedU32::new(i));
                }
                b.iter(|| {
                    let size = size as u32;
                    let mut sum: u64 = 0;
                    for step in 0..CHURN_OPS as u32 {
                        let key = step % size;
                        let r = map
                            .entry(key)
                            .or_insert_with(|| RecordOwnedU32::new(key));
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

fn entry_or_insert_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("entry_or_insert/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = IdOrdMap::new();
                for i in 0..size as u32 {
                    map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                }
                b.iter(|| {
                    let size = size as u32;
                    let mut sum: u64 = 0;
                    for step in 0..CHURN_OPS as u32 {
                        let key = step % size;
                        let r = map
                            .entry(key)
                            .or_insert_with_ref(|| RecordOwnedU32::new(key));
                        sum = sum.wrapping_add(r.index as u64);
                    }
                    sum
                });
            },
        );
    }
    group.finish();
}

// ---------- and_modify ------------------------------------------------------

/// Pre-fill with `size` records, then run `CHURN_OPS` `and_modify` calls
/// against existing keys.
fn and_modify_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("and_modify/std_btree_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = BTreeMap::new();
                for i in 0..size as u32 {
                    map.insert(i, RecordOwnedU32::new(i));
                }
                b.iter(|| {
                    let size = size as u32;
                    for step in 0..CHURN_OPS as u32 {
                        let key = step % size;
                        map.entry(key).and_modify(|r| r.data.clear());
                    }
                });
            },
        );
    }
    group.finish();
}

fn and_modify_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("and_modify/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                let mut map = IdOrdMap::new();
                for i in 0..size as u32 {
                    map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                }
                b.iter(|| {
                    let size = size as u32;
                    for step in 0..CHURN_OPS as u32 {
                        let key = step % size;
                        map.entry(key).and_modify(|mut r| r.data.clear());
                    }
                });
            },
        );
    }
    group.finish();
}

// ---------- insert_entry ----------------------------------------------------

/// Pre-fill with `size` records, then remove + reinsert `CHURN_OPS` keys
/// through the vacant-entry API.
///
/// This uses `VacantEntry::insert` rather than `insert_entry`, which was
/// stabilized in Rust 1.92 and so is newer than our MSRV. In std, `insert`
/// is `insert_entry(value).into_mut()`, so the tree work is identical.
fn insert_entry_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("insert_entry/std_btree_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched_ref(
                    || {
                        let mut map = BTreeMap::new();
                        for i in 0..size as u32 {
                            map.insert(i, RecordOwnedU32::new(i));
                        }
                        map
                    },
                    |map| {
                        let size = size as u32;
                        for step in 0..CHURN_OPS as u32 {
                            let key = step % size;
                            let v = map.remove(&key).unwrap();
                            match map.entry(key) {
                                std::collections::btree_map::Entry::Vacant(
                                    entry,
                                ) => {
                                    entry.insert(v);
                                }
                                std::collections::btree_map::Entry::Occupied(
                                    _,
                                ) => unreachable!("key was just removed"),
                            }
                        }
                    },
                    // See `churn_std_btree_map` for the batch size rationale.
                    BatchSize::NumBatches(8),
                );
            },
        );
    }
    group.finish();
}

fn insert_entry_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("insert_entry/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched_ref(
                    || {
                        let mut map = IdOrdMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                        }
                        map
                    },
                    |map| {
                        let size = size as u32;
                        for step in 0..CHURN_OPS as u32 {
                            let key = step % size;
                            let v = map.remove(key).unwrap();
                            match map.entry(key) {
                                iddqd::id_ord_map::Entry::Vacant(entry) => {
                                    entry.insert_entry(v);
                                }
                                iddqd::id_ord_map::Entry::Occupied(_) => {
                                    unreachable!("key was just removed")
                                }
                            }
                        }
                    },
                    // See `churn_id_ord_map` for the batch size rationale.
                    BatchSize::NumBatches(8),
                );
            },
        );
    }
    group.finish();
}

// ---------- retain ----------------------------------------------------------

/// Pre-fill with `size` records, then retain every other one.
fn retain_std_btree_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("retain/std_btree_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || {
                        let mut map = BTreeMap::new();
                        for i in 0..size as u32 {
                            map.insert(i, RecordOwnedU32::new(i));
                        }
                        map
                    },
                    |mut map| {
                        map.retain(|_, r| r.index % 2 == 0);
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration.
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

fn retain_id_ord_map(c: &mut Criterion) {
    let mut group = c.benchmark_group("retain/id_ord_map");
    for &size in SIZES {
        group.bench_with_input(
            BenchmarkId::from_parameter(size),
            &size,
            |b, &size| {
                b.iter_batched(
                    || {
                        let mut map = IdOrdMap::new();
                        for i in 0..size as u32 {
                            map.insert_unique(RecordOwnedU32::new(i)).unwrap();
                        }
                        map
                    },
                    |mut map| {
                        map.retain(|r| r.index % 2 == 0);
                        // Returning the map here is important so it is dropped
                        // outside the scope of the benchmark.
                        map
                    },
                    // PerIteration means the map will be dropped after each
                    // iteration.
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

criterion_group!(
    benches,
    get_std_hash_map,
    get_std_btree_map,
    get_id_hash_map_owned,
    get_id_hash_map_borrowed,
    get_id_ord_map_owned,
    get_id_ord_map_borrowed,
    get_large_std_hash_map,
    get_large_std_btree_map,
    get_large_id_hash_map_owned,
    get_large_id_hash_map_borrowed,
    get_large_id_ord_map_owned,
    get_large_id_ord_map_borrowed,
    get_random_std_btree_set,
    get_random_btree,
    get_random_sorted_vec_binary,
    get_random_sorted_vec_linear,
    get_random_std_btree_map,
    get_random_id_ord_map,
    bulk_insert_std_hash_map,
    bulk_insert_std_btree_map,
    bulk_insert_id_hash_map,
    bulk_insert_id_ord_map,
    bulk_insert_large_std_hash_map,
    bulk_insert_large_std_btree_map,
    bulk_insert_large_id_hash_map,
    bulk_insert_large_id_ord_map,
    churn_std_hash_map,
    churn_std_btree_map,
    churn_id_hash_map,
    churn_id_ord_map,
    iter_std_hash_map,
    iter_std_btree_map,
    iter_id_hash_map,
    iter_id_ord_map,
    iter_large_std_hash_map,
    iter_large_std_btree_map,
    iter_large_id_hash_map,
    iter_large_id_ord_map,
    shrink_to_fit_std_hash_map,
    shrink_to_fit_id_hash_map,
    shrink_to_fit_id_ord_map,
    ref_mut_id_ord_map,
    iter_mut_std_btree_map,
    iter_mut_id_ord_map,
    entry_or_insert_std_btree_map,
    entry_or_insert_id_ord_map,
    and_modify_std_btree_map,
    and_modify_id_ord_map,
    insert_entry_std_btree_map,
    insert_entry_id_ord_map,
    retain_std_btree_map,
    retain_id_ord_map,
);
criterion_main!(benches);
