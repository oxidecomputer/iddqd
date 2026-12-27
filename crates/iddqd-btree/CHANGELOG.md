# Changelog

<!-- next-header -->
## Unreleased - ReleaseDate

## [0.1.2] - 2026-12-27

### Added

- `Range::split_off_front_while` and `Range::split_off_back_while`, which remove elements from the front or back of a range for as long as a closure returns true, and return them as a separate `Range`.

## [0.1.1] - 2026-12-14

### Added

- Range queries via `BTree::range` and `BTree::range_mut`. These functions accept callbacks that are expected to return `Ordering::Equal` for elements in the range, and `Ordering::Less` or `Ordering::Greater` otherwise. See their documentation for more details and examples.

## [0.1.0] - 2026-12-13

Initial release.

<!-- next-url -->
[0.1.2]: https://github.com/oxidecomputer/iddqd/releases/tag/iddqd-btree-0.1.2
[0.1.1]: https://github.com/oxidecomputer/iddqd/releases/tag/iddqd-btree-0.1.1
[0.1.0]: https://github.com/oxidecomputer/iddqd/releases/tag/iddqd-btree-0.1.0
