set positional-arguments

# Note: help messages should be 1 line long as required by just.

# Print a help message.
help:
    just --list

# Run `cargo hack --feature-powerset` on crates
powerset *args:
    NEXTEST_NO_TESTS=pass cargo hack --feature-powerset --workspace "$@"

# Build docs for crates and direct dependencies
rustdoc *args:
    @cargo tree --depth 1 -e normal --prefix none --workspace --all-features \
        | gawk '{ gsub(" v", "@", $0); printf("%s\n", $1); }' \
        | xargs printf -- '-p %s\n' \
        | RUSTC_BOOTSTRAP=camino,daft,iddqd RUSTDOCFLAGS='--cfg=doc_cfg' xargs cargo doc --no-deps --all-features {{args}}

# Generate README.md files using `cargo-sync-rdme`.
generate-readmes:
    cargo +stable sync-rdme --toolchain nightly-2026-09-30 --workspace --all-features

# Install the pinned Soteria toolchain into `~/.soteria` (or `$SOTERIA_HOME`).
soteria-install:
    scripts/soteria-install

# Run the Soteria symbolic-execution proofs in parallel (process-per-test).
soteria *args:
    cargo nextest run -p iddqd-soteria-runner --profile soteria --run-ignored all -E 'binary_id(iddqd-soteria-runner::runner)' {{args}}

# Run cargo release in CI.
ci-cargo-release:
    # cargo-release requires a release off a branch.
    git checkout -B to-release
    cargo release publish --publish --execute --no-confirm --workspace
    git checkout -
    git branch -D to-release
