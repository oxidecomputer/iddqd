//! Soteria proofs for iddqd maps using the public API.
//!
//! Run via `just soteria`.
#![cfg(soteria)]

// Without small nodes, the proofs' trees would fit in a single leaf, so they
// become vacuous.
#[cfg(not(iddqd_btree_small_nodes))]
compile_error!(
    "the Soteria proofs need small B-tree nodes: run them through \
     `just soteria` or `scripts/soteria-rust`, which set \
     `--cfg iddqd_btree_small_nodes`"
);

mod bi_hash_map;
mod btree;
mod hasher;
mod id_hash_map;
mod id_ord_map;
mod ord;
mod params;
mod tri_hash_map;
