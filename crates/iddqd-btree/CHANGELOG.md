# Changelog

<!-- next-header -->
## Unreleased - ReleaseDate

### Added

- `BTree::occupied_entries` finds several different elements and returns an `OccupiedEntries` handle to them. `OccupiedEntries::remove` then removes them together without making any more comparisons.

## [0.1.1] - 2026-12-14

### Added

- Range queries via `BTree::range` and `BTree::range_mut`. These functions accept callbacks that are expected to return `Ordering::Equal` for elements in the range, and `Ordering::Less` or `Ordering::Greater` otherwise. See their documentation for more details and examples.

## [0.1.0] - 2026-12-13

Initial release.

<!-- next-url -->
[0.1.1]: https://github.com/oxidecomputer/iddqd/releases/tag/iddqd-btree-0.1.1
[0.1.0]: https://github.com/oxidecomputer/iddqd/releases/tag/iddqd-btree-0.1.0
