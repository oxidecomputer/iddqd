<!-- cargo-sync-rdme title [[ -->
# iddqd-btree
<!-- cargo-sync-rdme ]] -->
<!-- cargo-sync-rdme badge [[ -->
![License: MIT OR Apache-2.0](https://img.shields.io/crates/l/iddqd-btree.svg?)
[![crates.io](https://img.shields.io/crates/v/iddqd-btree.svg?logo=rust)](https://crates.io/crates/iddqd-btree)
[![docs.rs](https://img.shields.io/docsrs/iddqd-btree.svg?logo=docs.rs)](https://docs.rs/iddqd-btree)
[![Rust: ^1.88.0](https://img.shields.io/badge/rust-%5E1.88.0-93450a.svg?logo=rust)](https://doc.rust-lang.org/cargo/reference/manifest.html#the-rust-version-field)
<!-- cargo-sync-rdme ]] -->
<!-- cargo-sync-rdme rustdoc [[ -->
A fork of std’s BTreeMap (Rust 1.100.1, commit 20ddd0171) that iddqd uses to
search with external comparators.

The vendored files under `btree/` and `testing/` are not yet linked into the
crate.
<!-- cargo-sync-rdme ]] -->

## License

This project is available under the terms of either the [Apache 2.0 license](LICENSE-APACHE) or the [MIT
license](LICENSE-MIT).

Portions adapted from [The Rust Programming Language](https://github.com/rust-lang/rust) and used under the MIT and Apache 2.0 licenses. The Rust Programming Language is (c) The Rust Project Contributors.
