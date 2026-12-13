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

#[test]
fn the_largest_present_gaps_keep_the_same_frames_phases_even_late_in_a_play() {
    let mut diag = PlayDiag::default();
    let mut previous = std::time::Instant::now();
    let us = Duration::from_micros;
    let mut s = osu_render::FrameStats { presented: true, acquire_time: us(200), ..Default::default() };
    diag.render_return(previous, previous, previous, &s);
    // More than the bounded tail can hold. Each frame has a distinct acquisition time and draw count.
    for i in 1..=130 {
        let entered = previous + us(50);
        s.draw_calls = i as u32;
        s.acquire_time = us(200 + i);
        s.phases.submit = us(8);
        s.phases.present = us(i);
        let work = entered + s.acquire_time + us(35);
        let returned = work + us(400);
        diag.field_us(25);
        diag.render_us(300);
        diag.render_phases(&s);
        diag.render_return(entered, work, returned, &s);
        diag.frame_work(us(400));
        previous = returned;
    }
    let m = diag.to_json();
    let rows = m["longest_present_intervals"].as_array().unwrap();
    assert_eq!(rows.len(), 64);
    assert_eq!(m["present_return_interval"]["count"], 130);
    assert_eq!(m["present_return_interval"]["max_ms"], 0.815);
    for (n, row) in rows.iter().enumerate() {
        let i = 130 - n;
        assert_eq!(row["sequence"], i);
        assert_eq!(row["gap_us"], 685 + i);
        assert_eq!(row["acquire_us"], 200 + i);
        assert_eq!(row["outside_frame_us"], 50);
        assert_eq!(row["before_work_us"], 35);
        assert_eq!(row["work_us"], 400);
        assert_eq!(row["field_us"], 25);
        assert_eq!(row["render_us"], 300);
        assert_eq!(row["submit_us"], 8);
        assert_eq!(row["present_us"], i);
        assert_eq!(row["draws"], i);
    }
}

#[test]
fn a_hidden_window_or_an_unpresented_surface_breaks_the_gap_sequence() {
    let mut diag = PlayDiag::default();
    let start = std::time::Instant::now();
    let frame = |d: &mut PlayDiag, ms, presented| {
        let t = start + Duration::from_millis(ms);
        d.render_return(t, t, t, &osu_render::FrameStats { presented, ..Default::default() });
    };
    frame(&mut diag, 1, true);
    diag.skip_present();
    frame(&mut diag, 800, true);
    frame(&mut diag, 1000, false);
    frame(&mut diag, 2000, true);
    assert!(!diag.to_json().contains_key("present_return_interval"));
    frame(&mut diag, 2002, true);
    let m = diag.to_json();
    assert_eq!(m["present_return_interval"]["count"], 1);
    assert_eq!(m["longest_present_intervals"][0]["gap_us"], 2000);
}
