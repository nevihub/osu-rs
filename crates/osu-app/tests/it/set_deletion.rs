//! Follow lazer's right-click on an unselected imported set through the real
//! hold dialog, disk move, carousel reload and an osu-rs Maintenance restore.

use crate::common::{golden, root};
use osu_app::{lazer_select::{LazerSelect, read_fonts, sets_of}, loader, maintenance};
use osu_lazer::song_select::host::{HostEvent, HostKey, SongSelectHost};
use osu_library::Library;
use osu_ui::MouseButton;
use serde_json::Value;
use std::{fs, path::Path, process::Command, sync::Arc};

fn nodes(h: &SongSelectHost, root: osu_ui::NodeId) -> Vec<Value> {
    let mut lines = Vec::new();
    osu_ui::dump::dump_cached(&h.tree, root, &mut lines);
    lines.iter().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn press(h: &mut SongSelectHost, e: &Value) {
    let button = if e["button"] == "Right" { MouseButton::Right } else { MouseButton::Left };
    match e["input"].as_str().unwrap() {
        "move" => h.mouse_move(e["x"].as_f64().unwrap() as f32, e["y"].as_f64().unwrap() as f32),
        "mouse_down" => h.mouse_button(button, true),
        "mouse_up" => h.mouse_button(button, false),
        "click" => {
            h.mouse_button(button, true);
            h.mouse_button(button, false);
        }
        other => panic!("unexpected input {other}"),
    }
}

fn open(songs: &Path) -> Arc<Library> {
    Arc::new(Library::open(None, songs).unwrap())
}

fn hashes(lib: &Library) -> Vec<&str> {
    let mut out = lib.sets().iter().map(|s| s.difficulties[0].md5.as_deref().unwrap()).collect::<Vec<_>>();
    out.sort_unstable();
    out
}

fn text(nodes: &[Value]) -> String {
    nodes.iter().filter_map(|n| n["text"].as_str()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn run(golden: &Value, songs: &Path, replace_during_hold: bool) {
    let mut lib = open(songs);
    let assets = root().join(".assets/lazer");
    let mut ui = LazerSelect::new(lib.clone(), read_fonts(&assets).unwrap(), assets, [1920.0, 1080.0]);
    assert!(ui.host.screen.model.sets.iter().all(|s| s.can_delete));
    ui.select(0, 0);
    let snaps = golden["snapshots"].as_array().unwrap();
    let events = golden["trace"].as_array().unwrap();
    let mut deleted = Vec::new();
    for t in (0..=8800).step_by(4) {
        for e in events.iter().filter(|e| e["kind"] == "input" && e["t"] == t) {
            press(&mut ui.host, e);
        }
        if t == 5300 && replace_during_hold {
            ui.replace_library(open(songs));
        }
        for ev in ui.host.frame(t as f64) {
            if let HostEvent::DeleteSet(i) = ev {
                assert!(!replace_during_hold, "a dialog for an old library cannot act on a new index");
                deleted.push(t);
                maintenance::delete_import(&lib.sets()[i as usize]).unwrap();
                lib = open(songs);
                ui.replace_library(lib.clone());
            }
        }
        let Some(snap) = snaps.iter().find(|s| s["time"] == t) else { continue };
        let state = &snap["deletion"];
        if replace_during_hold && t >= 5300 { continue }
        assert_eq!(serde_json::json!(hashes(&open(songs))), state["usable"], "library at {t}");
        let screen = &ui.host.screen;
        let (s, d) = screen.selected.expect("selection");
        assert_eq!(screen.model.sets[s as usize].difficulties[d as usize].md5, state["selected"], "selection at {t}");
        if t == 3400 || t == 4000 || t == 5596 {
            let dialog = nodes(&ui.host, ui.host.dialogs.node());
            assert!(dialog.iter().any(|n| n["type"] == "BeatmapDeleteDialog"), "no set dialog at {t}: {}", text(&dialog));
            assert_eq!(text(&dialog), text(snap["nodes"].as_array().unwrap()), "dialog at {t}");
        }
        if t == 1900 || t == 8800 {
            let tree = nodes(&ui.host, screen.root);
            let mut panels = Vec::new();
            for panel in tree.iter().filter(|n| n["type"] == "PanelBeatmapSet" && n["present"] == true) {
                let prefix = format!("{}.", panel["path"].as_str().unwrap());
                let titles = tree.iter().filter(|n| n["path"].as_str().unwrap().starts_with(&prefix)).filter_map(|n| n["text"].as_str()).collect::<Vec<_>>();
                let set = screen.model.sets.iter().find(|set| titles.contains(&set.title.as_str())).unwrap_or_else(|| panic!("unknown panel {titles:?}"));
                panels.push(set.difficulties[0].md5.as_str());
            }
            panels.sort_unstable();
            assert_eq!(serde_json::json!(panels), state["panels"], "visible sets at {t}");
            assert!(!ui.host.dialogs.is_visible());
        }
    }
    if replace_during_hold {
        assert!(deleted.is_empty());
        assert_eq!(hashes(&open(songs)).len(), 3);
    } else {
        assert_eq!(deleted, [5600]);
        assert_eq!(maintenance::restore_beatmaps(songs).unwrap(), 1);
        assert_eq!(hashes(&open(songs)).len(), 3);
    }
}

fn options(songs: &Path, allowed: bool) {
    let assets = root().join(".assets/lazer");
    let mut ui = LazerSelect::new(open(songs), read_fonts(&assets).unwrap(), assets, [1920.0, 1080.0]);
    ui.select(0, 0);
    let h = &mut ui.host;
    let mut confirmed = Vec::new();
    for t in (0..=4600).step_by(4) {
        match t {
            1800 => h.key(HostKey::F(3), true),
            1804 => h.key(HostKey::F(3), false),
            2400 => {
                assert!(h.options_open());
                h.key(HostKey::Digit(2), true);
            }
            2404 => h.key(HostKey::Digit(2), false),
            3000 => {
                assert_eq!(h.dialogs.is_visible(), allowed);
                if !allowed { return }
                h.key(HostKey::Enter, true);
            }
            3004 => h.key(HostKey::Enter, false),
            3500 => {
                assert!(h.dialogs.is_visible(), "Enter must never confirm deletion");
                let dialog = h.dialogs.current_dialog().unwrap();
                let q = h.tree.screen_space_draw_quad(dialog.buttons()[0].node());
                h.mouse_move((q.tl.x + q.br.x) * 0.5, (q.tl.y + q.br.y) * 0.5);
            }
            3600 => h.mouse_button(MouseButton::Left, true),
            4200 => h.mouse_button(MouseButton::Left, false),
            _ => {}
        }
        for event in h.frame(t as f64) {
            if let HostEvent::DeleteSet(i) = event {
                confirmed.push((t, i));
            }
        }
    }
    assert_eq!(confirmed, [(4100, 0)]);
}

// Set the default data root for this process only, even under plain cargo test.
// No test imports to, deletes from or opens the player's own songs folder.
#[test]
fn deleting_an_import_matches_lazer_and_preserves_the_selection() {
    let Some(g) = golden("reference/golden/ui/set-deletion/delete.json") else { return };
    if !root().join(".assets/lazer").exists() { skipped!("no lazer assets"); return }
    const CHILD: &str = "OSU_RS_DELETION_TEST_DIR";
    let Some(home) = std::env::var_os(CHILD) else {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "set_deletion::deleting_an_import_matches_lazer_and_preserves_the_selection", "--nocapture"])
            .env(CHILD, p).env("HOME", p).env("APPDATA", p).env("LOCALAPPDATA", p).env("XDG_DATA_HOME", p)
            .env("OSU_RS_SETTINGS", p.join("settings.json")).env("OSU_RS_NO_LAZER", "1").env_remove("OSU_RS_SONGS")
            .status().unwrap();
        assert!(status.success() && p.join("passed").is_file());
        return;
    };
    let p = Path::new(&home);
    let songs = loader::songs_dir();
    assert!(songs.starts_with(p) && !songs.exists());
    for (name, file) in [("a", "linear.osu"), ("b", "catmull.osu"), ("c", "repeat_sliders.osu")] {
        fs::create_dir_all(songs.join(name)).unwrap();
        fs::copy(root().join("reference/maps").join(file), songs.join(name).join("map.osu")).unwrap();
    }
    options(&songs, true);
    run(&g, &songs, true);
    run(&g, &songs, false);
    let lib = open(&songs);
    let first = &lib.sets()[0];
    fs::copy(songs.join("b/map.osu"), songs.join("a/map.osu")).unwrap();
    assert!(maintenance::delete_import(first).is_err());
    assert_eq!(hashes(&open(&songs)).len(), 3);
    let other = p.join("outside");
    fs::create_dir_all(other.join("a")).unwrap();
    fs::copy(songs.join("a/map.osu"), other.join("a/map.osu")).unwrap();
    options(&other, false);
    let outside = open(&other);
    assert!(!sets_of(&outside)[0].can_delete);
    assert!(maintenance::delete_import(&outside.sets()[0]).is_err());
    assert!(other.join("a/map.osu").is_file());
    fs::write(p.join("passed"), b"ok").unwrap();
}
