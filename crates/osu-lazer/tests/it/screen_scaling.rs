//! Screen scaling against lazer's own `ui-tree player` dumps: the rectangle of the `ScalingContainer` the oracle puts the game or the
//! ruleset in (`SizeableAlwaysInputContainer`, `osu.Game/Graphics/Containers/ScalingContainer.cs`), its masking and corner radius, and the
//! rounding of the settings (`BindableNumber.Precision` 0.01).
//!
//! Golden: `reference/golden/ui-scaling/<Mode>.json` (gitignored; the oracle is deterministic: two runs were identical but `wall_ms`):
//!
//! ```text
//! export DOTNET_ROOT=<repo>/.tools/dotnet
//! lazer-oracle ui-tree player --only-present --pixels --map reference/maps/linear.osu --skin argon --times 2000,6500 --size 1280x720 \
//!   --scaling <Gameplay|Everything|ExcludeOverlays> --scaling-rect 0.2,0.1,0.6,0.7 --hold-button -o reference/golden/ui-scaling/<Mode>.json
//! ```
//!
//! The rectangle is x 0.2, y 0.1, width 0.6, height 0.7 of the 1280x720 window: lazer's settings hold size 0.6, 0.7 and position
//! 0.2 / 0.4 = 0.5 and 0.1 / 0.3 = 0.3333, which its bindables round to 0.33, so the top is at 0.33 * 0.3 * 720 = 71.28.

use osu_lazer::screen_scaling::{self as ss, Config, ScalingMode};
use std::sync::Mutex;

/// The screen scaling state is process-wide: tests that set it take turns.
static LOCK: Mutex<()> = Mutex::new(());

fn dump(mode: &str) -> Option<serde_json::Value> {
    let path = crate::common::root().join(format!("reference/golden/ui-scaling/{mode}.json"));
    if !path.exists() {
        skipped!("{} is missing (see this file's header)", path.display());
        return None;
    }
    Some(serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap())
}

/// The first `SizeableAlwaysInputContainer` of the snapshot at `time`: the container the Gameplay `ScalingContainer` sizes.
fn sizeable(d: &serde_json::Value, time: f64) -> serde_json::Value {
    let snap = d["snapshots"].as_array().unwrap().iter().find(|s| s["time"].as_f64() == Some(time)).expect("snapshot");
    snap["nodes"].as_array().unwrap().iter().find(|n| n["type"] == "SizeableAlwaysInputContainer").expect("a SizeableAlwaysInputContainer").clone()
}

fn rect(n: &serde_json::Value) -> [f32; 4] {
    let q: Vec<f32> = n["quad"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    [q[0], q[1], q[4] - q[0], q[5] - q[1]]
}

const OURS: Config = Config { mode: ScalingMode::Off, size: [0.6, 0.7], pos: [0.2 / 0.4, 0.1 / 0.3], dim: 0.9 };

fn close(a: [f32; 4], b: [f32; 4], tol: f32) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

/// PROVEN: the Gameplay container's rectangle in the oracle is ours to 0.01 px, masking on, corner radius 10.
#[test]
fn gameplay_rectangle_and_mask_match_lazer() {
    let Some(d) = dump("Gameplay") else { return };
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ss::set(Config { mode: ScalingMode::Gameplay, ..OURS });
    let ours = ss::play_rect([1280.0, 720.0]).expect("a rectangle");
    for t in [2000.0, 6500.0] {
        let n = sizeable(&d, t);
        assert!(close(ours, rect(&n), 0.01), "t={t}: ours {ours:?}, lazer {:?}", rect(&n));
        assert_eq!(n["masking"], true);
        assert_eq!(n["corner_radius"].as_f64(), Some(ss::CORNER_RADIUS as f64));
    }
    assert_eq!(ss::ui_rect([1280.0, 720.0]), None, "Gameplay leaves the frame whole");
    ss::set(Config::default());
}

/// PROVEN: `Everything` and `ExcludeOverlays` scale the frame to the oracle's rectangle (the viewport is whole pixels, so within one).
#[test]
fn frame_rectangle_matches_lazer() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (name, mode) in [("Everything", ScalingMode::Everything), ("ExcludeOverlays", ScalingMode::ExcludeOverlays)] {
        let Some(d) = dump(name) else { continue };
        ss::set(Config { mode, ..OURS });
        let ours = ss::ui_rect([1280.0, 720.0]).expect("a rectangle");
        let theirs = rect(&sizeable(&d, 6500.0));
        assert!(close(ours, theirs, 1.0), "{name}: ours {ours:?}, lazer {theirs:?}");
        assert_eq!(ss::play_rect([1280.0, 720.0]), None, "{name} leaves the playfield to the frame");
        assert_eq!(ss::ui_corner_radius(), ss::CORNER_RADIUS, "{name}: the container masks with CornerRadius 10 while its rectangle is not the screen");
    }
    ss::set(Config::default());
    assert_eq!(ss::ui_corner_radius(), 0.0, "a frame that fills the screen is not masked");
}

/// STRONG (OsuConfigManager.cs, BindableNumber.Precision): the settings are rounded to 0.01 as lazer's bindables do.
#[test]
fn settings_round_to_their_precision() {
    let c = Config { mode: ScalingMode::Gameplay, size: [0.604, 0.7], pos: [0.5, 0.1 / 0.3], dim: 0.874 }.clamped();
    assert_eq!(c.size, [0.6, 0.7]);
    assert_eq!(c.pos, [0.5, 0.33]);
    assert_eq!(c.dim, 0.87);
}
