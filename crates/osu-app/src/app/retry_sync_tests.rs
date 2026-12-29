//! Retry sync: 50 in-place retries in a row (quick, normal, from pause: every stable Retry button and the held key
//! land on `App::restart`), each issued at a different sub-step phase of the fake audio device, which steps exactly
//! 10 ms per render. The clock after a retry must read `target + elapsed × rate`; an anchor taken at callback time
//! instead of issue time shows up as a phase-dependent offset.
//! lazer: Player.Restart(quickRestart) -> PlayerLoader.QuickRestart -> the new player's
//! MasterGameplayClockContainer.Reset(startClock: true) + SkipWhenReady; ours seeks the one
//! clock at issue time and the mixer extrapolates from that same issue time
//! (`osu-audio` transport `Cmd::Seek { at_time_ns }`, mixer transport application).
use super::resume_tests::test_app_with_map;
use super::*;
use osu_audio::FakeAudioDevice;
use std::time::Duration;

// First object at 20 s: a long intro, so a quick restart has a skip target well past the lead-in.
const MAP: &[u8] = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,20000,1,0,0:0:0:0:\n256,192,21000,1,0,0:0:0:0:\n";

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// Steps the fake device `steps` times and returns (clock - expected) where expected is the
/// restart/seek target plus the fake time elapsed since the issue (`steps × 10 ms × rate`;
/// the harness offsets are zero and the rate is 1, so audio time and map time coincide).
fn drift_after(app: &App, dev: &mut FakeAudioDevice, target_audio_ms: f64, steps: usize) -> f64 {
    for _ in 0..steps {
        dev.step();
    }
    app.clock.now_ms() - (target_audio_ms + steps as f64 * 10.0 * app.rate)
}

/// Steps until the gameplay clock reaches `first_audio_ms`; returns how many steps that took.
fn steps_to_first(app: &App, dev: &mut FakeAudioDevice, first_audio_ms: f64, cap: usize) -> usize {
    let mut n = 0;
    while app.map_time() < first_audio_ms && n < cap {
        dev.step();
        n += 1;
    }
    n
}

#[test]
fn retry_sync_fifty_in_place_retries_do_not_drift() {
    let (mut app, dev_any) = test_app_with_map(MAP);
    let mut dev = dev_any.downcast::<FakeAudioDevice>().expect("the harness device");
    let first = app.pf.map.objects.first().map(|o| (o.start_time, o.time_preempt));
    let first_start = first.expect("one object").0;
    assert!(app.timing.offsets.total(app.rate) == 0.0 && app.rate == 1.0, "harness offsets/rate are zero/one");

    // Baseline: the first play's start, as `new_play` does it (seek, then play).
    let first_audio = app.timing.offsets.audio_time(app.lead_in, app.rate);
    app.audio.seek(first_audio);
    app.audio.play();
    let baseline = drift_after(&app, &mut dev, first_audio, 20);
    assert!(baseline.abs() < 1.0, "first-play clock drift {baseline:.3} ms");
    // The entry hold of a fresh play is long over by the time a player retries (frame() clears it).
    app.entry.practice.holding = false;

    let samples_before = app.audio.sample_count();
    let mut walls: Vec<f64> = Vec::new();
    let mut drifts: Vec<f64> = Vec::new();
    let mut first_step_errors: Vec<f64> = Vec::new();
    for i in 0..50usize {
        // Vary the sub-step phase the retry is issued at (0..=6 ms past a render boundary).
        dev.advance_time(Duration::from_millis((i % 7) as u64));
        let (quick, from_pause) = match i % 3 {
            0 => (true, false),  // held quick-retry key / restart-on-fail
            1 => (false, true),   // stable pause-menu Retry: paused, then restart(false)
            _ => (false, false),  // stable in-play Retry key path: restart(false) while playing
        };
        if from_pause {
            app.audio.pause();
            app.pause.flow = PauseFlow::Paused;
            app.judge.set_paused(true);
            dev.step();
        }
        let target = crate::play_keys::restart_start_time(first, app.lead_in, quick);
        let t0 = Instant::now();
        app.restart(quick);
        walls.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert!(
            app.audio.is_playing(),
            "attempt {i}: audio must be running after a retry (holding={} waiting={} paused={} dropped={})",
            app.entry.practice.holding,
            app.music.gate.waiting(),
            app.pause.flow.paused(),
            app.audio.dropped_commands()
        );
        let drift = drift_after(&app, &mut dev, app.timing.offsets.audio_time(target, app.rate), 20);
        drifts.push(drift);
        assert!(
            drift.abs() <= baseline.abs() + 1.0,
            "attempt {i} (quick={quick} from_pause={from_pause}): clock drift {drift:.3} ms vs first-play {baseline:.3} ms"
        );
        // The first hit object must be reached after exactly the expected number of fake steps
        // (10 ms each) from the restart target: an audio/gameplay offset at the first object
        // would show up here as a step-count error of one or more whole steps beyond phase.
        let expected_steps = ((first_start - target) / 10.0).ceil() as usize;
        // 20 of those steps were spent by the drift measurement above.
        let got = 20 + steps_to_first(&app, &mut dev, first_start, expected_steps + 5);
        first_step_errors.push(got as f64 - expected_steps as f64);
        assert!(
            got == expected_steps,
            "attempt {i}: first object after {got} steps, expected {expected_steps} (target {target}, first {first_start})"
        );
    }
    assert_eq!(app.stats.d.restarts, 50, "all 50 retries ran");
    assert_eq!(app.audio.sample_count(), samples_before, "retries load no samples");
    let (mut w, mut d) = (walls.clone(), drifts.clone());
    eprintln!(
        "RETRYBENCH in-place x50: wall median {:.3} ms max {:.3} ms; drift median {:.4} ms max-abs {:.4} ms (first-play {:.4} ms); first-object step errors {:?}",
        median(&mut w),
        walls.iter().cloned().fold(0.0f64, f64::max),
        median(&mut d),
        drifts.iter().map(|x| x.abs()).fold(0.0f64, f64::max),
        baseline,
        first_step_errors.iter().all(|e| *e == 0.0)
    );
    assert!(median(&mut walls.clone()) < 100.0, "in-place restart median must stay rebuild-free: {walls:?}");
}
