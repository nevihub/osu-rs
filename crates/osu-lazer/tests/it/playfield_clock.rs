//! The playfield capture's replay clock is osu-judge's `ReferenceClock` at the play's rate (the derived
//! hand-over from `crates/osu-judge/src/replay.rs`: the track takes over when the time minus the 15 ms
//! platform offset, rate-adjusted, reaches 0), not a copy of the old fitted "first pass at or after
//! 16 * rate" rule. `Capture` builds its driver with `playable.mods.rate`.

use osu_core::{load_playable, Mods};
use osu_judge::{ReplayPasses, ReferenceClock, HOST_STEP_MS};
use osu_lazer::playfield::capture::{assets, root, Capture, STEP_MS};

/// The host-frame reference times of a driver, one per host frame (catch-up passes repeat the reference).
fn distinct_references(driver: &mut ReplayPasses, count: usize) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for pass in driver.by_ref() {
        if out.last() != Some(&pass.reference) {
            out.push(pass.reference);
            if out.len() == count {
                break;
            }
        }
    }
    out
}

#[test]
fn dt2_passes_hand_over_by_the_derived_rule_not_the_old_fitted_one() {
    // DT 2.0 on repeat_sliders (gameplay start -1968: first object at 32 ms with a 2000 ms preempt) at a
    // 16 ms host step: the decoupled time reaches 0 at the pass at 31 ms (final time >= 15 * rate = 30),
    // so the next pass already damps towards the stalled source. The old fitted rule (first pass at or
    // after 16 * rate = 32 ms) handed over one pass late and stepped straight to 63.
    let mut driver = ReplayPasses::new_with_rate(&[], 32.0, 2000.0, HOST_STEP_MS, 2.0);
    let references = distinct_references(&mut driver, 80);
    let at = references.iter().position(|&t| t == 31.0).expect("a host-frame reference at 31 ms");
    assert!((references[at + 1] - 58.857_618_025_475_968).abs() < 1e-9, "DT 2.0 references around the hand-over: {:?}", &references[at - 1..at + 3]);
}

#[test]
fn capture_driver_runs_at_the_mods_rate() {
    let ready = assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join("reference/maps/repeat_sliders.osu").exists() && root().join("reference/golden/repeat_sliders.NM.autoplay.json").exists();
    if !ready {
        skipped!("the lazer assets or the reference map are missing");
        return;
    }
    let mut cap = Capture::with_mods("repeat_sliders", 1920, 1080, osu_lazer::argon::SkinKind::Argon, "DT");
    let references = distinct_references(&mut cap.driver, 40);

    let bytes = std::fs::read(root().join("reference/maps/repeat_sliders.osu")).expect("reference map");
    let playable = load_playable(&bytes, &Mods::from_codes("DT").expect("DT")).expect("map");
    let first = &playable.objects[0];
    let mut clock = ReferenceClock::with_start_rate(first.start_time - first.time_preempt.max(2000.0), STEP_MS, playable.mods.rate);
    let expected: Vec<f64> = (0..40).map(|_| clock.next_time()).collect();
    assert_eq!(references, expected, "the capture driver's references are the reference clock at the DT rate");
}
