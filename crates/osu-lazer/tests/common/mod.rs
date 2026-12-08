//! Helpers shared by the test binaries of this crate (`it` and `no_alloc` include this file as `mod common`). Needs `skipped!` in scope
//! (`tools/test-support/skip.rs`, included at the root of each binary before the `mod` lines).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// The repository root.
pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The python that runs the compare scripts, or `None` when there is none.
pub fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// The atlas order is process-wide state of osu-render: every check that renders offscreen holds this lock, so the pixel checks of all
/// modules do not interleave.
static PIXEL_CHECKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn pixel_lock() -> std::sync::MutexGuard<'static, ()> {
    PIXEL_CHECKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// lazer's texture atlases hold their pictures in the order the whole game asked for textures, which a slice cannot know: the oracle's
/// `ORACLE_ATLAS_LOG` (one line per `TextureAtlas.Add`, next to the golden pixels) gives it. Checks that the places osu-render gives the
/// pictures are the places lazer gave them. `None` (after `skipped!`) when the log is missing.
pub fn feed_atlas_order(golden_dir: &Path) -> Option<()> {
    let text = std::fs::read_to_string(golden_dir.join("atlas.jsonl")).ok().or_else(|| {
        skipped!("{} has no atlas.jsonl", golden_dir.display());
        None
    })?;
    let rows: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).expect("atlas log line")).collect();
    for (kind, store) in [("fonts", osu_render::UiStore::Fonts), ("textures", osu_render::UiStore::Textures)] {
        let rows: Vec<&serde_json::Value> = rows.iter().filter(|r| r["store"] == kind && !r["page"].is_null()).collect();
        let entries: Vec<osu_render::UiScriptEntry> = rows
            .iter()
            .map(|r| osu_render::UiScriptEntry { name: r["name"].as_str().expect("name").to_string(), width: r["w"].as_u64().expect("w") as u32, height: r["h"].as_u64().expect("h") as u32 })
            .collect();
        let placed = osu_render::set_ui_atlas_script(store, &entries);
        let mut pages = std::collections::HashMap::new();
        for (r, p) in rows.iter().zip(&placed) {
            let (page, x, y) = p.expect("a picture of lazer's atlas fits a page");
            assert_eq!((x as u64, y as u64), (r["x"].as_u64().expect("x"), r["y"].as_u64().expect("y")), "place of {} in lazer's {kind} atlas", r["name"]);
            // the page numbers differ, but the pictures that shared a page in lazer share one here
            assert_eq!(*pages.entry(r["page"].as_u64().expect("page")).or_insert(page), page, "page of {} in lazer's {kind} atlas", r["name"]);
        }
    }
    Some(())
}

/// Our nodes under `root` that the oracle's `--only-present` keeps (a node that is not present is left out with everything under it), as dump
/// lines parsed: the shape `ui_compare.py tree` reads.
pub fn present_nodes(tree: &osu_ui::Tree, root: osu_ui::NodeId) -> Vec<serde_json::Value> {
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(tree, root, &|id| ("Loaded", tree.node(id).is_alive), &mut lines);
    let mut out = Vec::new();
    let mut skip: Option<String> = None;
    for line in lines {
        let v: serde_json::Value = serde_json::from_str(&line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
        if let Some(s) = &skip {
            if path.starts_with(s.as_str()) {
                continue;
            }
            skip = None;
        }
        if v["present"] != true {
            skip = Some(format!("{path}."));
            continue;
        }
        out.push(v);
    }
    out
}

/// What `ui_compare.py tree A B` says about two lists of snapshots (`{time, gameplay_time, nodes}`) wrapped as dumps: `(passed, report)`.
pub fn compare_trees(py: &str, theirs: Vec<serde_json::Value>, ours: Vec<serde_json::Value>, size: [u32; 2], tag: &str) -> (bool, String) {
    let out = std::env::temp_dir().join(format!("osu-lazer-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let wrap = |snaps: Vec<serde_json::Value>, what: &str| serde_json::json!({ "schema": 1, "target": "player", "size": size, "root": what, "snapshots": snaps });
    let (a, b) = (out.join("golden.json"), out.join("ours.json"));
    std::fs::write(&a, wrap(theirs, "oracle").to_string()).expect("write");
    std::fs::write(&b, wrap(ours, "osu-lazer").to_string()).expect("write");
    let o = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg("--show").arg("60").arg(&a).arg(&b).output().expect("python runs");
    let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    let _ = std::fs::remove_dir_all(out);
    (o.status.success(), text)
}
