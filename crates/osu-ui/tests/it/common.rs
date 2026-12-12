//! Shared by the integration tests: a recording `Sink`, and the check that the cached walk draws exactly what the reference
//! walk (everything computed from the properties) draws.

#![allow(dead_code)]

use osu_render::{Blend, CompositeMasking, Corners, FontStore, SpriteTextPart, UiQuad};
use osu_ui::*;

#[derive(Default)]
pub struct Recorder(pub Vec<String>);

impl Sink for Recorder {
    fn quad(&mut self, q: &UiQuad) {
        self.0.push(format!("quad {q:?}"));
    }
    fn begin_masking(&mut self, c: &CompositeMasking) {
        self.0.push(format!("mask {c:?}"));
    }
    fn end_masking(&mut self) {
        self.0.push("unmask".to_string());
    }
    fn text(&mut self, parts: &[SpriteTextPart], colour: Corners<[f32; 4]>, shadow: Option<(Corners<[f32; 4]>, [f32; 2])>, blend: Blend) {
        self.0.push(format!("text {parts:?} {colour:?} {shadow:?} {blend:?}"));
    }
}

pub fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

/// The lazer fonts the tests lay text out with (`.assets/lazer`, gitignored): `None` when this checkout does not have them.
pub fn fonts() -> Option<FontStore> {
    let dir = manifest_dir().join("../../.assets/lazer");
    let mut store = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        store.add_font_files(&dir, &format!("Fonts.Torus.Torus-{w}")).ok()?;
    }
    for w in ["Light", "Bold", "Black"] {
        store.add_font_files(&dir, &format!("Fonts.Venera.Venera-{w}")).ok()?;
    }
    Some(store)
}

/// The tree's caches are consistent with its properties, and the cached emit equals the reference emit command for command.
pub fn assert_caches_and_emit(tree: &Tree, what: &str) {
    if let Err(e) = tree.check_caches() {
        panic!("{what}: {e}");
    }
    let (mut a, mut b) = (Recorder::default(), Recorder::default());
    let sa = Emitter::new().emit_cached_to(tree, &mut a);
    let sb = Emitter::new().emit_reference_to(tree, &mut b, EmitOptions::default());
    assert_eq!(sa, sb, "{what}: emit stats differ");
    assert_eq!(a.0.len(), b.0.len(), "{what}: emit command count differs");
    for (i, (x, y)) in a.0.iter().zip(&b.0).enumerate() {
        assert_eq!(x, y, "{what}: emit command {i} differs");
    }
}
