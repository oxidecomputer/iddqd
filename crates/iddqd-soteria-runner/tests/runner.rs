//! Runs each iddqd Soteria proof in its own process so `cargo nextest run` can
//! schedule them across cores. Soteria executes entrypoints serially and largely
//! single-threaded, so we use nextest to get parallelism.
//!
//! The ULLBC is compiled once by the nextest setup script; each test here
//! reuses it with `--no-compile`.
//!
//! These tests shell out to the Soteria toolchain, so they are `#[ignore]`d by
//! default and only run via `just soteria`.

use camino::Utf8PathBuf;
use std::process::Command;

fn workspace_root() -> Utf8PathBuf {
    std::env::var("NEXTEST_WORKSPACE_ROOT").map(Utf8PathBuf::from).expect(
        "NEXTEST_WORKSPACE_ROOT should be set by nextest; run the Soteria \
         proofs via `just soteria`",
    )
}

fn soteria_target_dir() -> Utf8PathBuf {
    std::env::var("SOTERIA_TARGET_DIR").map(Utf8PathBuf::from).expect(
        "SOTERIA_TARGET_DIR should be set by scripts/soteria-compile; run the \
         Soteria proofs via `just soteria`",
    )
}

/// A build made by `scripts/soteria-compile` ahead of time.
#[derive(Clone, Copy)]
enum Build {
    /// The proofs in `crates/iddqd/src/proofs.rs`.
    IddqdLib,
    /// The proofs in `crates/iddqd/tests/soteria/`.
    IddqdTests,
    /// The proofs in `crates/iddqd-btree/src/btree/proofs.rs`, built with nodes
    /// of this size. They check for leaks.
    BtreeLib(BtreeNodes),
}

impl Build {
    /// Returns the directory that `scripts/soteria-compile` put this build's
    /// ULLBC in.
    fn ullbc_dir(self) -> Utf8PathBuf {
        match self {
            Self::IddqdLib | Self::IddqdTests => {
                workspace_root().join("crates/iddqd")
            }
            Self::BtreeLib(nodes) => soteria_target_dir()
                .join(format!("iddqd-btree-{}", nodes.as_str())),
        }
    }

    fn btree_nodes(self) -> BtreeNodes {
        match self {
            Self::IddqdLib | Self::IddqdTests => BtreeNodes::Small,
            Self::BtreeLib(nodes) => nodes,
        }
    }

    fn args(self) -> &'static [&'static str] {
        match self {
            Self::IddqdLib => &["--ignore-leaks"],
            Self::IddqdTests => &["--test", "soteria", "--ignore-leaks"],
            Self::BtreeLib(_) => &[],
        }
    }
}

/// The size of iddqd-btree's nodes, as passed to `scripts/soteria-rust` in
/// `SOTERIA_BTREE_NODES`.
#[derive(Clone, Copy)]
enum BtreeNodes {
    Small,
    Standard,
}

impl BtreeNodes {
    fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Standard => "standard",
        }
    }
}

/// Shells out to one Soteria entrypoint, reusing the pre-compiled ULLBC.
///
/// `name` is matched as a trailing path (`::name$`); for test-target proofs it
/// is module-qualified (e.g. `id_hash_map::lawful_roundtrip`) so short names
/// stay unique across the per-map modules.
fn run(build: Build, name: &str) {
    let root = workspace_root();
    let status = Command::new(root.join("scripts/soteria-rust"))
        .env("SOTERIA_BTREE_NODES", build.btree_nodes().as_str())
        .arg("exec")
        .arg(build.ullbc_dir())
        .args(build.args())
        .args(["--no-compile", "--no-color", "--filter"])
        .arg(format!("::{name}$"))
        .status()
        .expect("spawned scripts/soteria-rust");
    assert!(status.success(), "Soteria proof `{name}` failed");
}

/// A proof defined in `crates/iddqd/src/proofs.rs`.
macro_rules! lib_proof {
    ($name:ident) => {
        #[test]
        #[ignore = "Soteria proof; run via `just soteria`"]
        fn $name() {
            run(Build::IddqdLib, stringify!($name));
        }
    };
}

/// The proofs in `crates/iddqd-btree/src/btree/proofs.rs`.
///
/// Each becomes two nextest tests, `btree_node::small::<name>` and
/// `btree_node::standard::<name>`.
macro_rules! btree_lib_proofs {
    ($($name:ident),+ $(,)?) => {
        mod btree_node {
            mod small {
                btree_lib_proofs!(@tests Small { $($name),+ });
            }
            mod standard {
                btree_lib_proofs!(@tests Standard { $($name),+ });
            }
        }
    };
    (@tests $nodes:ident { $($name:ident),+ }) => {
        $(
            #[test]
            #[ignore = "Soteria proof -- run via `just soteria`"]
            fn $name() {
                crate::run(
                    crate::Build::BtreeLib(crate::BtreeNodes::$nodes),
                    stringify!($name),
                );
            }
        )+
    };
}

/// The proofs in one `tests/soteria/<module>.rs` module.
///
/// Each becomes a nextest test `<module>::<name>`.
macro_rules! test_module {
    ($module:ident { $($name:ident),+ $(,)? }) => {
        mod $module {
            $(
                #[test]
                #[ignore = "Soteria proof; run via `just soteria`"]
                fn $name() {
                    super::run(
                        super::Build::IddqdTests,
                        concat!(stringify!($module), "::", stringify!($name)),
                    );
                }
            )+
        }
    };
}

// Keep in sync with the `#[soteria::test]` entrypoints in iddqd/src/proofs.rs.
lib_proof!(item_set_insert_assigns_dense_indexes);
lib_proof!(item_set_remove_then_insert_reuses_freed_slot);

// Keep in sync with the `#[soteria::test]` entrypoints in iddqd/tests/soteria/.
test_module!(id_hash_map {
    lawful_roundtrip,
    lawless_operation_sequence,
    lawless_overwrite_is_sound,
    lawless_lookup_can_miss,
});

test_module!(id_ord_map {
    lawful_roundtrip,
    lawless_operation_sequence,
    lawless_overwrite_is_sound,
});

test_module!(btree {
    lawful_multilevel_roundtrip,
    lawful_multilevel_teardown,
    lawful_symbolic_insert_remove,
    lawless_sequence_multilevel,
    lawless_range_multilevel,
    lawless_range_mut_multilevel,
    lawful_symbolic_range,
});

// Keep in sync with the `#[soteria::test]` entrypoints in
// iddqd-btree/src/btree/proofs.rs.
btree_lib_proofs!(
    fix_underfull_leaf_of_any_length,
    fix_underfull_internal_of_any_length,
    merge_underfull_leaf_at_any_position,
    insert_into_leaf_at_any_position,
    insert_split_leaf_at_any_position,
    remove_from_leaf_at_any_position,
    remove_from_internal,
    remove_from_root_leaf_at_any_position,
);

test_module!(bi_hash_map {
    lawful_roundtrip,
    lawless_operation_sequence,
    lawless_overwrite_is_sound,
});

test_module!(tri_hash_map {
    lawful_roundtrip,
    lawless_operation_sequence,
    lawless_overwrite_is_sound,
});
