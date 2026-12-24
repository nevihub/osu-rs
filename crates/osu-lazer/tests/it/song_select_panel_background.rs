//! Song select panel backgrounds (`PanelSetBackground`), PROVEN against the oracle captures in
//! `song_select_panel_bg.rs` (`ui/panel-bg/set.json` and `standalone.json`, two byte-identical runs): this file keeps the
//! source-level checks (which sets ask for a picture, the plain gradient tree of a set with none).
//! a set whose difficulty has a background file gets its picture loaded centre-out after the 50 ms assignment delay, the
//! `PanelBeatmapBackground` sprite (FillMode.Fill) joins the panel over the gradient box and under the black gradient flow and
//! fades in; a set with no picture file never asks and keeps the plain gradient tree.
//!
//! lazer: osu.Game/Screens/Select/PanelSetBackground.cs (`Beatmap`, `loadContentIfRequired`, `PanelBeatmapBackground`),
//! PanelBeatmapSet.cs `PrepareForUse` (lowest `OnlineID` difficulty, 50 ms), BeatmapPanelBackgroundTextureLoaderStore.cs (the crop).

use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use osu_lazer::song_select::grouping::NO_GROUP;
use osu_lazer::song_select::panel_background::BgKey;
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use osu_ui::*;

fn sets() -> Vec<SetInfo> {
    (0..24)
        .map(|i| {
            let mut s = SetInfo::new(i as u64 + 1, format!("Set {i:02}"), "Artist", "mapper");
            let mut d = DifficultyInfo { name: "Hard".into(), star_rating: Some(3.0), ..DifficultyInfo::default() };
            // set 5 has no picture at all; the rest share one file name
            if i != 5 {
                d.background_file = "bg.jpg".into();
            }
            s.difficulties = vec![d].into();
            s
        })
        .collect()
}

/// Every `PanelBeatmapBackground` sprite in the tree, with its node.
fn background_sprites(tree: &Tree) -> Vec<NodeId> {
    fn walk(tree: &Tree, id: NodeId, out: &mut Vec<NodeId>) {
        let n = tree.node(id);
        if n.type_name == Some("PanelBeatmapBackground") {
            out.push(id);
        }
        let children = n.children.clone();
        for c in children {
            walk(tree, c, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, tree.root(), &mut out);
    out
}

#[test]
fn panel_pictures_load_centre_out_and_fade_in() {
    let root = crate::common::manifest_dir().join("../..");
    let assets = root.join(".assets/lazer");
    if !assets.exists() {
        skipped!("no .assets/lazer");
        return;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, sets: sets(), select: Some((12, 0)), script: serde_json::Value::Null };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.set_global_beatmap(&mut slice.tree, Some((12, 0)));

    // step the clock, draining the load requests the panels hand out each frame
    let mut first_request: Vec<(u32, f64)> = Vec::new();
    let mut t = 0.0;
    while t <= 3000.0 {
        slice.step(t);
        for key in slice.screen.view.take_panel_picture_requests() {
            if !first_request.iter().any(|(s, _)| *s == key.set) {
                first_request.push((key.set, t));
            }
        }
        t += 16.0;
    }
    let at = |set: u32| first_request.iter().find(|(s, _)| *s == set).map(|(_, t)| *t);
    // nothing loads before the 50 ms assignment (`PrepareForUse`'s delayed retrieval)
    assert!(first_request.iter().all(|(_, t)| *t > 50.0), "requests: {first_request:?}");
    // no picture file, no request
    assert_eq!(at(5), None);
    // the selected set's panel loads (its centre-out delay itself is unit-tested in `panel_background.rs`: during the
    // scroll-to-selection animation panels pass the centre, so inter-set order here is not the delay's doing)
    assert!(at(12).is_some(), "the selected set's panel loads: {first_request:?}");
    // no set without a picture file is ever asked for (only set 5 lacks one)
    assert!(first_request.iter().all(|(s, _)| *s != 5));
    // the key the centred panel holds is its own set's file
    assert_eq!(slice.screen.view.panel_background_key(osu_lazer::song_select::carousel::Model::Set(12, NO_GROUP)), Some(BgKey { set: 12, file: "bg.jpg".into() }));
    assert_eq!(slice.screen.view.panel_background_key(osu_lazer::song_select::carousel::Model::Set(5, NO_GROUP)), None);
    // no sprite yet: the picture has not been delivered
    assert!(background_sprites(&slice.tree).is_empty());

    // deliver a finished picture (the app's decode thread would hand over a Texture like this)
    let key = BgKey { set: 12, file: "bg.jpg".into() };
    let tex = Texture::from_rgba_large("bg.jpg", "beatmap-panel", [200u8, 30, 30, 255].repeat(4), 2, 2, 2.0).unwrap();
    assert!(slice.screen.view.set_panel_picture(&mut slice.tree, &key, tex));
    // a key no live panel holds is not delivered
    let tex = Texture::from_rgba_large("bg.jpg", "beatmap-panel", vec![0u8; 16], 2, 2, 2.0).unwrap();
    assert!(!slice.screen.view.set_panel_picture(&mut slice.tree, &BgKey { set: 5, file: "bg.jpg".into() }, tex));

    let sprites = background_sprites(&slice.tree);
    assert_eq!(sprites.len(), 1, "one panel picture landed");
    let s = sprites[0];
    let n = slice.tree.node(s);
    assert_eq!(n.kind, Kind::Sprite);
    assert_eq!(n.fill_mode, FillMode::Fill);
    assert_eq!(n.anchor, Anchor::CENTRE);
    assert_eq!(n.depth, 0.0, "over the Depth=1 gradient box, under the Depth=-1 black flow");
    assert!(n.sprite.as_ref().is_some_and(|s| s.texture.is_some()));
    // its parent is the PanelSetBackground container
    assert_eq!(slice.tree.node(n.parent.unwrap()).type_name, Some("PanelSetBackground"));

    // the fade-in runs: 400 ms OutQuint from zero (the panel is on screen)
    slice.step(t);
    t += 200.0;
    slice.step(t);
    let a200 = slice.tree.node(s).alpha;
    assert!(a200 > 0.5 && a200 < 1.0, "alpha at +200 ms: {a200}");
    t += 300.0;
    slice.step(t);
    let a500 = slice.tree.node(s).alpha;
    assert!((a500 - 1.0).abs() < 0.01, "alpha at +500 ms: {a500}");
}
