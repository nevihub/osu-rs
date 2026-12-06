//! Tests on the user's own lazer skins. They skip (with a message) when `reference/library/skins.json` is absent.
//! Nothing here names a skin: the selected skin is whatever `skins.json` says.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));


use osu_skin::{SkinIndex, SkinStack};

fn index() -> Option<SkinIndex> {
    let path = SkinIndex::default_path();
    if !path.exists() {
        skipped!("{} not found", path.display());
        return None;
    }
    Some(SkinIndex::load(&path).expect("skins.json loads"))
}

#[test]
fn selected_skin_opens_and_has_a_config() {
    let Some(index) = index() else { return };
    let Some(entry) = index.selected() else {
        skipped!("skins.json selects no skin");
        return;
    };
    if !entry.is_file_skin() {
        skipped!("the selected skin is a built-in one with no files");
        return;
    }
    let skin = index.open_selected().expect("selected skin opens");
    assert!(!skin.files().is_empty());
    // Every listed file must resolve to a stored blob (a missing blob would be an error when read).
    let version = skin.config().version();
    assert!((1.0..=2.7).contains(&version), "version {version}");
    assert!(skin.config().combo_colours().is_some());
}

#[test]
fn gameplay_images_decode() {
    let Some(index) = index() else { return };
    if index.selected().is_none_or(|e| !e.is_file_skin()) {
        skipped!("no file skin selected");
        return;
    }
    let stack = SkinStack::new(index.open_selected().unwrap(), None);
    let mut found = 0;
    for name in ["hitcircle", "hitcircleoverlay", "approachcircle", "cursor", "hit300", "default-0", "score-0"] {
        if let Some(t) = stack.texture(name).expect("no io error").map(|l| l.value) {
            assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize, "{name}");
            assert!(t.width > 0 && t.height > 0);
            found += 1;
        }
    }
    eprintln!("{found} of 7 probe images found in the selected skin");
    assert!(stack.layers()[0].problems().is_empty(), "{:?}", stack.layers()[0].problems());
}
