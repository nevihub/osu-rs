//! lazer: `OsuSetting.UIScale` as `ScalingContainer.ScalingDrawSizePreservingFillContainer` applies it: that container has
//! `Scale = CurrentScale` and `Size = 1 / CurrentScale` (relative), and its `DrawSizePreservingFillContainer` content scales on top, so the
//! user's scale multiplies the fill scale.
//!
//! The value is the setting's, set by the host (`set`); a screen reads it when it is built. At 1 nothing is written, so the trees equal the oracle's.
use osu_ui::{v2, NodeId, Tree};

use std::sync::Mutex;
use std::time::Instant;

/// `ScalingContainer.CurrentScale`'s transition: `TransformTo(CurrentScale, value, 500, Easing.OutQuart)`.
const DURATION_MS: f64 = 500.0;

struct Anim {
    from: f32,
    to: f32,
    start: Option<Instant>,
}

static ANIM: Mutex<Anim> = Mutex::new(Anim { from: 1.0, to: 1.0, start: None });

fn lock() -> std::sync::MutexGuard<'static, Anim> {
    ANIM.lock().unwrap_or_else(|e| e.into_inner())
}

fn shown(a: &Anim) -> f32 {
    match a.start {
        Some(t) => {
            let p = (t.elapsed().as_secs_f64() * 1000.0 / DURATION_MS).min(1.0);
            a.from + (a.to - a.from) * osu_ui::Easing::OutQuart.apply(p) as f32
        }
        None => a.to,
    }
}

/// The scale the containers show now (0.8 to 1.6, 1 by default): the setting's value, or mid-way while a change plays.
pub fn current() -> f32 {
    shown(&lock())
}

/// The setting's value (lazer: `OsuConfigManager.SetDefault(UIScale, 1f, 0.8f, 1.6f, 0.01f)`), taken at once (start up, tests).
pub fn set(v: f32) {
    let mut a = lock();
    a.to = v.clamp(0.8, 1.6);
    a.from = a.to;
    a.start = None;
}

/// The player changes the setting: the shown scale moves to it over 500 ms OutQuart, from where it is now.
// lazer: osu.Game/Graphics/Containers/ScalingContainer.cs ScalingContainer.CurrentScale (TransformTo, 500, OutQuart)
pub fn set_animated(v: f32) {
    let mut a = lock();
    let v = v.clamp(0.8, 1.6);
    if v == a.to {
        return;
    }
    a.from = shown(&a);
    a.to = v;
    a.start = Some(Instant::now());
}

/// True while a change is still moving.
pub fn animating() -> bool {
    let a = lock();
    a.start.is_some_and(|t| t.elapsed().as_secs_f64() * 1000.0 < DURATION_MS)
}

/// lazer: `ScalingDrawSizePreservingFillContainer.Update`: `Scale = new Vector2(CurrentScale); Size = new Vector2(1 / CurrentScale)`.
/// Writes nothing while the scale is 1 and the node never held another, so the trees equal the oracle's.
pub fn apply(tree: &mut Tree, scaling: NodeId) {
    let cs = current();
    if cs != 1.0 || tree.node(scaling).scale.x != 1.0 {
        tree.set_scale(scaling, v2(cs, cs));
        tree.set_width(scaling, 1.0 / cs);
        tree.set_height(scaling, 1.0 / cs);
    }
}

/// [`apply`] for a screen's content node (`scaling_content`): the live change reaches screens already built.
pub fn refresh(tree: &mut Tree, content: NodeId) {
    if let Some(scaling) = tree.node(content).parent {
        apply(tree, scaling);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_starts_where_the_scale_is_and_ends_on_the_value() {
        set(1.0);
        set_animated(1.4);
        assert!(animating());
        assert!((current() - 1.0).abs() < 0.05, "starts near the old value");
        std::thread::sleep(std::time::Duration::from_millis(520));
        assert_eq!(current(), 1.4);
        // a screen built now and one built before the change both show it
        let mut tree = Tree::new();
        let root = tree.root();
        let scaling = tree.add(root, osu_ui::Kind::Container);
        let content = tree.add(scaling, osu_ui::Kind::Container);
        refresh(&mut tree, content);
        assert_eq!(tree.node(scaling).scale, v2(1.4, 1.4));
        set(1.0);
        refresh(&mut tree, content);
        assert_eq!(tree.node(scaling).scale, v2(1.0, 1.0), "back to 1 is written too");
    }
}
