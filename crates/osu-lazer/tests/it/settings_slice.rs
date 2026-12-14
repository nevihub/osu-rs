//! The settings overlay (`osu_lazer::settings`) run headless: its nodes (path, type, text) against the oracle's, and what the model and the keys
//! do. The geometry compare with the oracle's `settings` target is `examples/settings_check.rs` + `tools/ui-compare/ui_compare.py tree`. Skips
//! (and says so) without `.assets/lazer`; the goldens (`settings-sections.json`, `settings-sections-<n>.json`: the oracle's `ui-tree settings
//! --only-present --times 1500,3000 --size 1920x1080`, the second kind with the sidebar click of `SECTION_BUTTONS` as `--script`) are read only
//! when `reference/golden/ui/settings` has them.

use osu_lazer::settings::model::SettingChange;
use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use crate::common::{root};

fn slice(times: Vec<f64>, script: serde_json::Value) -> Option<SettingsSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(SettingsSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: times, assets, script }, oracle_model()))
}

type Node = (String, String, String);

/// What the panel leaves out because osu-rs has no feature behind it (`available: false` in the model's `FLAGS`, `NUMS` and `CHOICES`): the
/// oracle draws lazer's whole panel, so the compare drops these from the oracle's tree and numbers the nodes after them again.
/// `(subsection type, item positions in its flow)`; `usize::MAX` means the subsection itself.
const LEFT_OUT: &[(&str, &[usize])] = &[
    ("QuickActionSettings", &[usize::MAX]),
    // "Change folder location..." and its note
    ("OracleInstallationSettings", &[1, 2]),
    // parallax
    ("OracleUiGeneral", &[2]),
    // show converted beatmaps
    ("OracleUiSongSelect", &[0]),
    // storyboard / video
    ("OracleGameplayBeatmap", &[3]),
    // health when you can't fail (the HUD visibility mode, key overlay, leaderboard and replay settings overlay are wired now)
    ("OracleGameplayHud", &[6]),
    // gameplay cursor during touch
    ("OracleGameplayInput", &[2]),
    // legacy audio mode (output device dropdown is wired now)
    ("OracleAudioDevices", &[1]),
    // threading mode (Show FPS is wired now: the FPS counter)
    ("OracleRendererSettings", &[1]),
    // "Use hardware acceleration" is wired now (stored; video is out of scope), so the Video subsection stands
];

/// Drops [`LEFT_OUT`] and the skin's rename / export / delete row from the oracle's nodes. (Maintenance is
/// built now and stays, sidebar button included; only its latency-certifier button, which the oracle panel
/// omits, is dropped from ours in [`rust_nodes`].)
fn without_what_osu_rs_lacks(nodes: Vec<Node>) -> Vec<Node> {
    let mut roots: Vec<String> = Vec::new();
    for (ty, positions) in LEFT_OUT {
        for n in nodes.iter().filter(|n| n.1 == *ty) {
            for p in *positions {
                roots.push(if *p == usize::MAX { n.0.clone() } else { format!("{}.1.0.{p}", n.0) });
            }
        }
    }
    for n in nodes.iter().filter(|n| n.1 == "SettingsFilterableGroup") {
        roots.push(format!("{}.1", n.0));
    }
    // osu-rs leaves the Star fountains row out (user decision 2026-12-14)
    for n in nodes.iter().filter(|n| n.1 == "SettingsItemV2") {
        let joined: String = nodes.iter().filter(|m| m.0 == n.0 || m.0.starts_with(&format!("{}.", n.0))).map(|m| m.2.as_str()).collect();
        if joined == "Star fountains" {
            roots.push(n.0.clone());
        }
    }
    let under = |path: &str, root: &str| path == root || path.starts_with(&format!("{root}."));
    // for each parent path, the positions of its removed children
    let mut gone: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for r in &roots {
        let (parent, last) = r.rsplit_once('.').unwrap_or(("", r.as_str()));
        gone.entry(parent.to_string()).or_default().push(last.parse().expect("path index"));
    }
    nodes
        .into_iter()
        .filter(|n| !roots.iter().any(|r| under(&n.0, r)))
        .map(|(path, ty, text)| {
            let segs: Vec<usize> = path.split('.').map(|x| x.parse().expect("path index")).collect();
            let mut renumbered = Vec::with_capacity(segs.len());
            for (k, seg) in segs.iter().enumerate() {
                let parent = segs[..k].iter().map(|x| x.to_string()).collect::<Vec<_>>().join(".");
                let before = gone.get(&parent).map_or(0, |g| g.iter().filter(|x| *x < seg).count());
                renumbered.push((seg - before).to_string());
            }
            (renumbered.join("."), ty, text)
        })
        .collect()
}

/// The oracle's nodes of snapshot `index` of golden `name` as `(path, type, text)`, or `None` (with a note) when the golden is not there.
/// Only what osu-rs's panel keeps (see [`without_what_osu_rs_lacks`]).
fn golden_nodes(name: &str, index: usize) -> Option<Vec<Node>> {
    let golden = root().join("reference/golden/ui/settings").join(name);
    let Ok(text) = std::fs::read_to_string(&golden) else {
        skipped!("no golden {}", golden.display());
        return None;
    };
    let g: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    let nodes = g["snapshots"][index]["nodes"].as_array().expect("nodes");
    Some(without_what_osu_rs_lacks(nodes.iter().map(|n| (n["path"].as_str().unwrap().to_string(), n["type"].as_str().unwrap().to_string(), n["text"].as_str().unwrap_or("").to_string())).collect()))
}

fn rust_nodes(s: &SettingsSlice) -> Vec<Node> {
    let nodes: Vec<Node> = s.snapshots[0]
        .lines
        .iter()
        .map(|l| {
            let n: serde_json::Value = serde_json::from_str(l).expect("dump line");
            (n["path"].as_str().unwrap().to_string(), n["type"].as_str().unwrap().to_string(), n["text"].as_str().unwrap_or("").to_string())
        })
        .collect();
    // The oracle panel's Maintenance > General holds only "Import files..."; ours also builds lazer's
    // "Run latency certifier..." (disabled: no certifier screen here), dropped so the settled compare stays
    // against the oracle panel's nodes. It is the flow's last item, so no sibling path renumbers.
    let latency_root = nodes.iter().find(|n| n.2 == "Run latency certifier...").map(|n| {
        let mut p = n.0.clone();
        loop {
            if nodes.iter().any(|m| m.0 == p && m.1 == "SettingsButtonV2") {
                break p;
            }
            match p.rsplit_once('.') {
                Some((parent, _)) => p = parent.to_string(),
                None => break p,
            }
        }
    });
    match latency_root {
        Some(root) => nodes.into_iter().filter(|n| !(n.0 == root || n.0.starts_with(&format!("{root}.")))).collect(),
        None => nodes,
    }
}

/// The nodes only the oracle has, the nodes only this panel has, and the paths both have with a different type or text, restricted to
/// the paths under `prefix` (all with `""`).
type Diff = (Vec<(String, String)>, Vec<(String, String)>, Vec<String>);

fn differences(oracle: &[Node], rust: &[Node], prefix: &str) -> Diff {
    let under = |p: &str| prefix.is_empty() || p == prefix || p.starts_with(&format!("{prefix}."));
    let o: std::collections::HashMap<&str, &Node> = oracle.iter().filter(|n| under(&n.0)).map(|n| (n.0.as_str(), n)).collect();
    let r: std::collections::HashMap<&str, &Node> = rust.iter().filter(|n| under(&n.0)).map(|n| (n.0.as_str(), n)).collect();
    let mut only_oracle: Vec<(String, String)> = o.iter().filter(|(p, _)| !r.contains_key(*p)).map(|(p, n)| (p.to_string(), n.1.clone())).collect();
    let mut only_rust: Vec<(String, String)> = r.iter().filter(|(p, _)| !o.contains_key(*p)).map(|(p, n)| (p.to_string(), n.1.clone())).collect();
    let mut changed: Vec<String> = o.iter().filter(|(p, n)| r.get(*p).is_some_and(|m| m.1 != n.1 || m.2 != n.2)).map(|(p, _)| p.to_string()).collect();
    only_oracle.sort();
    only_rust.sort();
    changed.sort();
    (only_oracle, only_rust, changed)
}

/// What differs, and why (each is known, none is a rule of the panel):
/// - nothing is only in the oracle: the hint icon of "Hit animations" (`ArbitraryDrawableWrapper`) is drawn too.
/// - sections the oracle never scrolled to are frozen in their first frame (their animations never advance), so a `SettingsRevertToDefaultButton`
///   that should have faded in is not present there: its nodes are only here. A scripted dump of the section (below) has none of these.
fn assert_only_known(only_oracle: &[(String, String)], only_rust: &[(String, String)], reverts: &[String], what: &str) {
    assert!(only_oracle.is_empty(), "{what}: nodes only the oracle has: {only_oracle:?}");
    for (p, t) in only_rust {
        assert!(reverts.iter().any(|r| p == r || p.starts_with(&format!("{r}."))), "{what}: only this panel has {p} ({t})");
    }
}

/// PROVEN: every present node of the settled panel at 1920x1080 is one the oracle has (same path, type and text), apart from the known few.
#[test]
fn the_settled_panel_has_the_oracles_nodes() {
    let Some(oracle) = golden_nodes("settings-sections.json", 1) else { return };
    let Some(mut s) = slice(vec![3000.0], serde_json::Value::Null) else { return };
    s.run(3000.0);
    let rust = rust_nodes(&s);
    let (only_oracle, only_rust, changed) = differences(&oracle, &rust, "");
    let reverts: Vec<String> = rust.iter().filter(|n| n.1 == "SettingsRevertToDefaultButton").map(|n| n.0.clone()).collect();
    assert_only_known(&only_oracle, &only_rust, &reverts, "settled panel");
    assert!(changed.is_empty(), "type or text differs at {changed:?}");
    assert_eq!(oracle.len() - only_oracle.len(), rust.len() - only_rust.len(), "the nodes they share");
    assert!(oracle.len() > 1500, "the golden has the new sections (lazer's 2350 nodes minus what the panel leaves out)");
}

/// The sidebar button of each section after the first: where it is clicked (design pixels at 1920x1080) and so which section is scrolled to.
/// The oracle freezes sections that are off screen, so each is compared in a run that scrolled to it (the click).
const SECTION_BUTTONS: [(usize, f64); 6] = [(2, 161.71875), (3, 226.40625), (4, 291.09375), (5, 349.3125), (6, 407.53125), (7, 472.21875)];

/// PROVEN: after scrolling to it, a section's nodes are the oracle's (path, type and text), for every section after the first two (Maintenance is compared in the settled panel above).
#[test]
fn each_section_has_the_oracles_nodes_once_scrolled_to() {
    for (i, y) in SECTION_BUTTONS {
        let Some(oracle) = golden_nodes(&format!("settings-sections-{i}.json"), 1) else { return };
        let script = serde_json::json!({"events": [{"t": 100, "type": "move", "x": 119.5, "y": y}, {"t": 200, "type": "click", "button": "left"}]});
        let Some(mut s) = slice(vec![3000.0], script) else { return };
        s.run(3000.0);
        let rust = rust_nodes(&s);
        let prefix = format!("0.0.3.0.0.0.0.0.{i}");
        let (only_oracle, only_rust, changed) = differences(&oracle, &rust, &prefix);
        assert_only_known(&only_oracle, &only_rust, &[], &format!("section {i}"));
        assert!(changed.is_empty(), "section {i}: type or text differs at {changed:?}");
        assert!(rust.iter().filter(|n| n.0.starts_with(&prefix)).count() > 50, "section {i} has its items");
    }
}

/// A value changed in the panel's model is shown and reported once.
#[test]
fn a_changed_value_is_shown_and_reported_once() {
    let Some(mut s) = slice(vec![], serde_json::Value::Null) else { return };
    s.run(400.0);
    assert!(s.panel.model.take_changes().is_empty(), "building the panel changes nothing");
    s.panel.model.music.set(0.3);
    s.panel.model.hit_lighting.set(false);
    s.step(404.0);
    assert_eq!(s.panel.model.take_changes(), vec![SettingChange::MusicVolume(0.3), SettingChange::HitLighting(false)]);
    assert!(s.panel.model.take_changes().is_empty());
    s.tree.read_all();
    let lines = s.dump().join("\n");
    assert!(lines.contains("\"text\":\"30%\"") || lines.contains("\"text\": \"30%\""), "the slider's label shows the new value");
}

/// The search box filters the items by caption.
#[test]
fn typing_in_the_search_box_hides_what_does_not_match() {
    let Some(mut s) = slice(vec![], serde_json::Value::Null) else { return };
    s.run(400.0);
    let before = s.dump().len();
    s.panel.type_text(&mut s.tree, "offset");
    s.step(404.0);
    s.step(808.0);
    let after = s.dump().len();
    assert!(after < before, "{after} < {before}");
    assert_eq!(s.panel.search_text(), "offset");
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.step(1212.0);
    s.step(1616.0);
    assert_eq!(s.dump().len(), before, "an empty search shows everything again");
}

/// Escape closes the panel, a step at a time: the key panel first, then the overlay.
#[test]
fn escape_goes_back_one_step() {
    let Some(mut s) = slice(vec![], serde_json::Value::Null) else { return };
    s.run(400.0);
    s.panel.open_keys(&mut s.tree);
    assert!(s.panel.keys.is_shown());
    assert!(!s.panel.escape(&mut s.tree), "the first Escape closes the key panel only");
    assert!(!s.panel.keys.is_shown() && s.panel.is_shown());
    assert!(s.panel.escape(&mut s.tree), "the second closes the overlay");
    assert!(!s.panel.is_shown());
    // it slides out and is gone
    s.run(1400.0);
    assert!(!s.panel.is_visible(&s.tree));
}

/// Settings osu-rs has no feature for are not in the panel at all, with osu-rs's own items too: no Tablet, no disabled rows,
/// and the search never finds them. The Maintenance section is built now (2026-12-09 decision) and the search finds it; the key
/// overlay (wired now, on by default) is there.
#[test]
fn settings_without_a_feature_are_not_in_the_panel() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script: serde_json::Value::Null };
    let mut s = SettingsSlice::with_app_extras(cfg, oracle_model(), true);
    s.run(3000.0);
    let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let words: std::collections::HashSet<&str> = nodes.iter().filter_map(|n| n["text"].as_str()).flat_map(|t| t.split_whitespace()).collect();
    for gone in ["Tablet", "Parallax", "Threading", "Storyboard", "Leaderboard", "Rename...", "Export"] {
        assert!(!words.contains(gone), "{gone} is still in the panel");
    }
    for kept in ["Language", "Installation", "Gameplay", "Graphics", "Maintenance", "overlay", "lighting"] {
        assert!(words.contains(kept), "{kept} is not in the panel");
    }
    assert!(nodes.iter().all(|n| !matches!(n["type"].as_str(), Some("TabletAreaSelection" | "QuickActionSettings" | "RenameSkinButton"))));
    assert!(nodes.iter().any(|n| n["type"] == "OracleMaintenanceSection"), "the Maintenance section is built");
    for key in ["key_overlay", "show_unicode", "cursor_rotation", "snaking_in"] {
        assert!(!s.panel.model.flag(key).disabled.get(), "{key}");
    }
    assert!(s.panel.model.flag("key_overlay").get(), "the key overlay is on by default");
    // the search does not find a removed item
    for (word, found) in [("tablet", false), ("maintenance", true), ("parallax", false), ("overlay", true)] {
        s.panel.type_text(&mut s.tree, word);
        s.step(3500.0);
        s.step(4000.0);
        let shown = s.dump().iter().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()).any(|n| n["type"] == "SettingsItemV2" && n["alpha"].as_f64().unwrap_or(1.0) > 0.0);
        assert_eq!(shown, found, "search {word:?}");
        for _ in 0..word.len() {
            s.panel.backspace(&mut s.tree);
        }
        s.step(4500.0);
        s.step(5000.0);
    }
    assert!(s.panel.model.take_changes().is_empty(), "building the panel changes nothing");
}

/// `SettingsOverlay.ShowAtControl<AudioOffsetAdjustControl>()`: clears search, opens the panel, and scrolls to Audio offset.
#[test]
fn show_at_offset_opens_clears_search_and_scrolls_to_audio_offset() {
    let Some(mut s) = slice(vec![], serde_json::Value::Null) else { return };
    let mut t = 0.0;
    let mut step_to = |s: &mut SettingsSlice, end: f64| {
        while t <= end {
            s.step(t);
            t += osu_lazer::slice::STEP_MS;
        }
    };
    step_to(&mut s, 400.0);
    s.panel.type_text(&mut s.tree, "dim");
    step_to(&mut s, 420.0);
    assert_eq!(s.panel.search_text(), "dim");
    s.panel.hide(&mut s.tree);
    step_to(&mut s, 1000.0);
    assert!(!s.panel.is_shown());

    s.panel.show_at_offset(&mut s.tree);
    step_to(&mut s, 2200.0);
    assert!(s.panel.is_shown(), "panel should be open");
    assert_eq!(s.panel.search_text(), "", "search should be cleared");
    assert!(s.panel.scroll_position() > 100.0, "panel should have scrolled down to Audio offset, got {}", s.panel.scroll_position());
    let target = s.panel.audio_offset_item().expect("Audio offset item");
    let screen_y = s.tree.to_screen_space(target, osu_ui::Vec2::ZERO).y;
    assert!((0.0..=500.0).contains(&screen_y), "Audio offset item should be scrolled into the upper viewport, got screen_y={screen_y}");
}

/// The screen-space quads `[tl.x, tl.y, tr.x, ...]` of the caret and of each typed character under the box of type `box_type`, from a dump.
fn caret_and_glyphs(lines: &[String], box_type: &str) -> (Option<f64>, Vec<(f64, f64)>) {
    let nodes: Vec<serde_json::Value> = lines.iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let Some(path) = nodes.iter().find(|n| n["type"] == box_type).and_then(|n| n["path"].as_str()) else { return (None, Vec::new()) };
    let prefix = format!("{path}.");
    let under = || nodes.iter().filter(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&prefix)));
    // the caret's centre: its left edge plus half its width
    let caret = under().find(|n| n["type"] == "OsuCaret").map(|c| (c["quad"][0].as_f64().unwrap() + c["quad"][2].as_f64().unwrap()) / 2.0);
    // each character's left and right edge
    let glyphs = under().filter(|n| n["type"] == "FallingDownContainer").map(|g| (g["quad"][0].as_f64().unwrap(), g["quad"][2].as_f64().unwrap())).collect();
    (caret, glyphs)
}

/// Typing in the search box moves the caret along with the text: it stands at the right edge of the last character, not at the left edge.
#[test]
fn the_search_caret_follows_the_typed_text() {
    let Some(mut s) = slice(vec![], serde_json::Value::Null) else { return };
    // the panel has slid in
    s.run(1500.0);
    let (caret0, glyphs0) = caret_and_glyphs(&s.dump(), "SettingsSearchTextBox");
    assert!(glyphs0.is_empty());
    let caret0 = caret0.expect("the focused box shows its caret");
    s.panel.type_text(&mut s.tree, "dim");
    let mut t = 1504.0;
    while t < 2000.0 {
        s.step(t);
        t += 16.0;
    }
    let (caret, glyphs) = caret_and_glyphs(&s.dump(), "SettingsSearchTextBox");
    let caret = caret.expect("caret");
    assert_eq!(glyphs.len(), 3);
    let last_right = glyphs.last().unwrap().1;
    assert!(caret > caret0 + 5.0, "caret moved right of the start: {caret} vs {caret0}");
    assert!((caret - last_right).abs() < 1.0, "caret {caret} stands at the last glyph's right edge {last_right}");
    s.panel.backspace(&mut s.tree);
    let mut t2 = t;
    while t2 < t + 500.0 {
        s.step(t2);
        t2 += 16.0;
    }
    let (caret2, glyphs2) = caret_and_glyphs(&s.dump(), "SettingsSearchTextBox");
    assert_eq!(glyphs2.len(), 2);
    assert!((caret2.unwrap() - glyphs2.last().unwrap().1).abs() < 1.0, "the caret moves back with a backspace");
}
