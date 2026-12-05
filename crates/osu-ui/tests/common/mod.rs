//! Shared by the integration tests: a recording `Sink`, and the check that the cached walk draws exactly what the reference
//! walk (everything computed from the properties) draws.

#![allow(dead_code)]

use osu_ui::*;

#[derive(Default)]
pub struct Recorder(pub Vec<String>);

impl Sink for Recorder {
    fn pill(&mut self, center: [f32; 2], size: [f32; 2], angle: f32, colour: [f32; 4], additive: bool) {
        self.0.push(format!("pill {center:?} {size:?} {angle:?} {colour:?} {additive}"));
    }
    fn text(&mut self, pos: [f32; 2], size: f32, colour: [f32; 4], s: &str) {
        self.0.push(format!("text {pos:?} {size:?} {colour:?} {s:?}"));
    }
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
