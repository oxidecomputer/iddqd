//! A fork of std's BTreeMap (Rust 1.100.1, commit 20ddd0171) that iddqd uses to
//! search with external comparators.
//!
//! The vendored files under `btree/` and `testing/` are not yet linked into the
//! crate.

#![no_std]
