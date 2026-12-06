//! The Hidden and Traceable mods on the Argon playfield against lazer's own `Player` (oracle `ui-tree player --mods HD|TC`, goldens in
//! `reference/golden/ui/mods-hd` and `mods-tc`): our tree at each snapshot's gameplay time, reduced to the hit object subtrees, must match
//! the oracle's (every node, its alpha, colour, scale and paint order). Skips (and says so) when the goldens, `.assets/lazer`, the reference
//! maps or python are missing.

use osu_lazer::playfield::capture::{assets, oracle_snaps, root, snapshot_json, Capture};
use std::path::{Path, PathBuf};
use std::process::Command;

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

fn out_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("osu-lazer-argon-playfield-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn run(py: &str, args: &[&Path]) -> Result<String, String> {
    let out = Command::new(py).arg("-I").args(args).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() { Ok(text) } else { Err(text) }
}


/// `mods`: the mod codes; `golden`: the oracle dump's folder under `reference/golden/ui`.
fn check(map: &str, golden: &str, mods: &str) {
    let dump = root().join(format!("reference/golden/ui/{golden}/{map}.json"));
    let ok = dump.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists() && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists();
    let Some(py) = python().filter(|_| ok) else {
        eprintln!("SKIPPED: python, {} or the lazer assets are missing", dump.display());
        return;
    };
    let dir = out_dir(golden);
    let subset = dir.join("golden-subset.json");
    run(py, &[&root().join("crates/osu-lazer/check/subset_objects.py"), &dump, &subset]).expect("subset of the golden");

    let snaps = oracle_snaps(&dump);
    let mut cap = Capture::with_mods(map, 1920, 1080, osu_lazer::argon::SkinKind::Argon, mods);
    let mut json = String::new();
    for (i, s) in snaps.iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        json.push_str(&snapshot_json(map, 1920, 1080, s, "", &lines, i == 0));
    }
    json.push_str("]}");
    let ours = dir.join("ours.json");
    std::fs::write(&ours, json).expect("write ours");

    let result = run(py, &[&root().join("tools/ui-compare/ui_compare.py"), Path::new("tree"), &subset, &ours]);
    match result {
        Ok(text) => {
            eprintln!("{map} {mods}: {}", text.lines().last().unwrap_or(""));
            let _ = std::fs::remove_dir_all(dir);
        }
        Err(e) => panic!("{map} {mods}: tree check against {} failed (ours kept in {}):
{e}", dump.display(), dir.display()),
    }
}

#[test]
fn hidden_matches_lazer() {
    check("linear", "mods-hd", "HD");
}

#[test]
fn traceable_matches_lazer() {
    check("linear", "mods-tc", "TC");
}
