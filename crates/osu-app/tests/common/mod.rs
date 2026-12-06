//! Helpers shared by the test modules of `tests/it` (`mod common;` in its `main.rs`).
#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// The repository root.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

/// A JSON file, panicking with its path when it is missing or malformed.
pub fn read_json(p: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The bytes of `reference/maps/<name>.osu`.
pub fn map_bytes(name: &str) -> Vec<u8> {
    std::fs::read(root().join("reference/maps").join(format!("{name}.osu"))).unwrap()
}
