//! Public diagnostic output consumed by the desktop benchmark tools.
use osu_app::diag::{Hist, KEEP_FILES, PlayDiag, trim_files, utc_parts};
use std::time::Duration;

#[test]
fn percentiles_are_close_to_the_exact_ones() {
    let mut h = Hist::default();
    // 1..=10_000 us, uniform: the p-th percentile is p/100 * 10 ms.
    for us in 1..=10_000u64 {
        h.record_us(us);
    }
    assert_eq!(h.count(), 10_000);
    for (p, want_ms) in [(50.0, 5.0), (95.0, 9.5), (99.0, 9.9), (99.9, 9.99)] {
        let got = h.percentile_ms(p);
        assert!(got >= want_ms * 0.999 && got <= want_ms * 1.07, "p{p}: got {got}, want about {want_ms}");
    }
    assert_eq!(h.max_ms(), 10.0);
    assert!((h.avg_ms() - 5.0005).abs() < 1e-3);
    assert_eq!(h.percentile_ms(100.0), 10.0, "never above the maximum");
}

#[test]
fn a_few_slow_frames_show_in_the_tail_only() {
    let mut h = Hist::default();
    for _ in 0..990 {
        h.record_ms(2.0);
    }
    for _ in 0..10 {
        h.record_ms(40.0);
    }
    assert!(h.percentile_ms(50.0) < 2.2);
    assert!(h.percentile_ms(99.0) < 2.2);
    assert!(h.percentile_ms(99.9) > 37.0);
    assert_eq!(h.count_le_ms(4.0), 990);
    assert_eq!(Hist::default().percentile_ms(99.0), 0.0);
}

#[test]
fn frame_thresholds_count_exactly() {
    let mut p = PlayDiag::default();
    for ms in [2.0, 9.0, 17.0, 34.0, 100.0] {
        p.frame_interval(Duration::from_secs_f64(ms / 1000.0));
    }
    assert_eq!(p.to_json()["frame_interval_over"], serde_json::json!({"8_3_ms": 4, "16_7_ms": 3, "33_ms": 2}));
}

#[test]
fn gpu_pass_times_fill_and_memory_reach_the_json() {
    let mut p = PlayDiag::default();
    let mut s = osu_render::FrameStats { gpu_time: Some(Duration::from_micros(3000)), ..Default::default() };
    s.gpu_pass_ns[osu_render::PassKind::Scene as usize] = 2_000_000;
    s.gpu_pass_ns[osu_render::PassKind::Effect as usize] = 1_000_000;
    s.acquire_time = Duration::from_micros(1234);
    s.target_px = 1000;
    s.fill_px = 1500;
    s.pass_px = 1000;
    s.big_quads = 2;
    s.big_quad_px = 1000;
    p.render_phases(&s);
    let m = p.to_json();
    assert_eq!(m["acquire_wait"]["max_ms"], 1.234);
    assert!(m["gpu_pass_time"]["scene"]["max_ms"].as_f64().unwrap() > 1.9);
    assert!(m["gpu_pass_time"]["effect"].is_object());
    assert!(m["gpu_pass_time"].get("under").is_none(), "passes that never ran are left out");
    assert_eq!(m["gpu_fill"]["quads_x_surface"]["avg"], 1.5);
    assert_eq!(m["gpu_fill"]["big_quads"]["max"], 2);
    assert!(m["gpu_memory_mb"]["total"].is_number());
    // without GPU timing the note says why there is no per-pass time
    let m = PlayDiag::default().to_json();
    assert!(m.get("gpu_pass_time").is_none());
}

#[test]
fn rotation_keeps_the_newest_run_files() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..25 {
        std::fs::write(d.path().join(format!("run-20260101-0000{i:02}.json")), "{}").unwrap();
    }
    std::fs::write(d.path().join("latest.json"), "{}").unwrap();
    trim_files(d.path(), KEEP_FILES);
    let mut left: Vec<String> = std::fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left.len(), KEEP_FILES + 1, "twenty runs and latest.json");
    assert!(left.contains(&"latest.json".to_string()));
    assert!(!left.contains(&"run-20260101-000000.json".to_string()));
    assert!(left.contains(&"run-20260101-000024.json".to_string()));
}

#[test]
fn dates_come_out_right() {
    assert_eq!(utc_parts(0), (1970, 1, 1, 0, 0, 0));
    assert_eq!(utc_parts(951_782_400), (2000, 2, 29, 0, 0, 0));
    assert_eq!(utc_parts(1_000_000_000), (2001, 9, 9, 1, 46, 40));
}

#[test]
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn native_memory_is_reported_in_the_right_units() {
    let mut play = PlayDiag::default();
    play.begin();
    let report = play.to_json();
    let memory = &report["memory_mb"];
    assert!(memory["working_set_end"].as_f64().unwrap() > 0.0);
    let (metric, absent) = if cfg!(target_os = "macos") { ("phys_footprint", "private") } else { ("private", "phys_footprint") };
    let end = memory[format!("{metric}_end")].as_f64().unwrap();
    assert!(end > 0.0 && end <= memory[format!("{metric}_peak")].as_f64().unwrap());
    assert!(memory.get(format!("{absent}_start")).is_none());
}
