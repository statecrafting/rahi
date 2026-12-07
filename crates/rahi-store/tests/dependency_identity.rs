//! Spec 053 FR-003 (replacing 043 FR-001's patched identity): the workspace
//! builds on the registry release of upstream hiqlite 0.17.0 (B-1), and no
//! fork, patch section or fork name is left in the manifest, the lock file,
//! the packaging tree or the deploy tree (B-3).

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::process::Command;

const VERSION: &str = "0.17.0";
const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// The three upstream crates and their crates.io checksums, read from the
/// lock file when the pin moved (spec 053 B-1).
const UPSTREAM: [(&str, &str); 3] = [
    (
        "hiqlite",
        "0a0c84b351616f2730781391704284a384d243002c2b98d9628924e7a22392a0",
    ),
    (
        "hiqlite-wal",
        "caa1872cb6bfb9ef7f3ef69ec4d8e839ce0835283d35393081acf705324d9d90",
    ),
    (
        "hiqlite-derive",
        "482822a94160d9fd65840e33bbc56c1419312d3ac04da2fa68068da05e093f12",
    ),
];

/// Names that may appear only in history (specs, past CHANGELOG entries,
/// `docs/design/`), never in what is built or deployed (B-3).
const FORK_NAMES: [&str; 6] = [
    "hiqlite-patched",
    "hiqlite-wal-patched",
    "hiqlite-derive-patched",
    "bartekus/hiqlite",
    "bartekus/rauthy",
    "rauthy-patched",
];

#[derive(Default)]
struct LockPkg {
    name: String,
    version: String,
    source: String,
    checksum: String,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn lock_packages(root: &Path) -> Vec<LockPkg> {
    let cargo_lock = std::fs::read_to_string(root.join("Cargo.lock")).expect("read Cargo.lock");
    let mut packages = Vec::new();
    for block in cargo_lock.split("[[package]]").skip(1) {
        let mut pkg = LockPkg::default();
        for line in block.lines() {
            let line = line.trim();
            let field = |prefix: &str| {
                line.strip_prefix(prefix)
                    .and_then(|rest| rest.strip_suffix('"'))
                    .map(str::to_owned)
            };
            if let Some(val) = field("name = \"") {
                pkg.name = val;
            } else if let Some(val) = field("version = \"") {
                pkg.version = val;
            } else if let Some(val) = field("source = \"") {
                pkg.source = val;
            } else if let Some(val) = field("checksum = \"") {
                pkg.checksum = val;
            }
        }
        packages.push(pkg);
    }
    packages
}

#[test]
fn the_lock_file_holds_upstream_hiqlite_from_the_registry() {
    let packages = lock_packages(&workspace_root());
    for pkg in &packages {
        assert!(
            !pkg.name.ends_with("-patched"),
            "Cargo.lock holds the fork package {} {}",
            pkg.name,
            pkg.version
        );
        if pkg.name.starts_with("hiqlite") {
            assert!(
                !pkg.source.contains("git+"),
                "{} has a git source: {}",
                pkg.name,
                pkg.source
            );
        }
    }
    for (name, checksum) in UPSTREAM {
        let found: Vec<&LockPkg> = packages.iter().filter(|p| p.name == name).collect();
        assert_eq!(found.len(), 1, "exactly one {name} in Cargo.lock");
        let pkg = found[0];
        assert_eq!(pkg.version, VERSION, "{name} version");
        assert_eq!(pkg.source, REGISTRY, "{name} source");
        assert_eq!(pkg.checksum, checksum, "{name} checksum");
    }
}

#[test]
fn both_linux_targets_resolve_the_same_upstream_set() {
    let root = workspace_root();
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let output = Command::new("cargo")
            .current_dir(&root)
            .args([
                "metadata",
                "--format-version",
                "1",
                "--locked",
                "--filter-platform",
                target,
            ])
            .output()
            .expect("cargo metadata failed to execute");
        assert!(
            output.status.success(),
            "cargo metadata for {target} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let json: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("parse metadata JSON");
        let pkgs = json
            .get("packages")
            .and_then(serde_json::Value::as_array)
            .expect("packages array");
        let field = |p: &serde_json::Value, key: &str| {
            p.get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        for (name, _) in UPSTREAM {
            let found: Vec<&serde_json::Value> =
                pkgs.iter().filter(|p| field(p, "name") == name).collect();
            assert_eq!(found.len(), 1, "{target}: exactly one {name}");
            assert_eq!(field(found[0], "version"), VERSION, "{target}: {name}");
            assert_eq!(field(found[0], "source"), REGISTRY, "{target}: {name}");
        }
        assert!(
            !pkgs.iter().any(|p| field(p, "name").ends_with("-patched")),
            "{target}: a fork package is in the resolved graph"
        );
    }
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_under(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn no_patch_section_and_no_fork_name_is_left() {
    let root = workspace_root();
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("read Cargo.toml");
    assert!(
        !manifest
            .lines()
            .any(|l| l.trim_start().starts_with("[patch")),
        "Cargo.toml carries a [patch] section"
    );

    let mut files = vec![
        root.join("Cargo.toml"),
        root.join("Cargo.lock"),
        root.join("deny.toml"),
    ];
    files_under(&root.join("docker"), &mut files);
    files_under(&root.join("deploy"), &mut files);
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        for name in FORK_NAMES {
            assert!(
                !text.contains(name),
                "{} names the fork {name}",
                file.display()
            );
        }
    }
}
