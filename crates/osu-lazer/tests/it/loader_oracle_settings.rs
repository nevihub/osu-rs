//! The player loader's settings pane against lazer's own answer: the "adjust the global offset" link of
//! `BeatmapOffsetControl` and the Hitsound volume slider.
//!
//! Golden `reference/golden/ui/player-loader/link/player-loader.json`: `ui-tree player-loader --map
//! reference/maps/linear.osu --size 1920x1080 --step-ms 4 --reference-score 205:8 --freeze-player-load
//! --script tools/lazer-oracle/scripts/player-loader-link.json --times 1000,1200,1450,1700,2000,2600`
//! (two fresh runs byte-identical except `wall_ms`/`host_time`). The script hovers the link at 1200 ms and
//! clicks it at 1900 ms, then drags the Hitsound volume slider's nub to the right edge (2200-2400 ms).
//!
//! Compared: every word of the link (text, quad, colour) at every snapshot — idle `Light2`, the 500 ms
//! OutQuint fade to `OsuColour.Yellow` on hover and back on hover lost; every `SliderNub` quad before and
//! after the drag; our `OpenGlobalOffset` event at the oracle's click time (1900 ms, the trace's click on
//! the `DrawableLinkCompiler`). Found and fixed: the hover colour was YellowLight (#ffdd55), lazer's
//! `OsuHoverContainer` fades to Yellow (#ffcc22).

use osu_judge::HitResult;
use osu_lazer::player_loader::events::PlayerLoaderEvent;
use osu_lazer::player_loader::settings::ReferenceScore;
use osu_lazer::player_loader::slice::STEP_MS;
use osu_lazer::player_loader::LoaderConfig;
use osu_ui::{v2, Input, MouseButton};
use serde_json::Value;

use super::player_loader_slice::{linear, slice_with};
use crate::common::root;

fn reference_events(hits: usize, mean: f64) -> Vec<osu_lazer::results::data::HitEvent> {
    (0..hits)
        .map(|k| {
            let offset = mean + 2.0 * ((k % 41) as f64 - 20.0);
            let result = if offset.abs() < 25.0 {
                HitResult::Great
            } else if offset.abs() < 50.0 {
                HitResult::Ok
            } else {
                HitResult::Meh
            };
            osu_lazer::results::data::HitEvent { time_offset: offset, result, timed: true, windows: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None }
        })
        .collect()
}

fn nodes_by_text_flow(snapshot: &Value, flow_type: &str) -> Vec<Value> {
    let nodes = snapshot["nodes"].as_array().expect("nodes");
    let Some(flow) = nodes.iter().rev().find(|n| n["type"] == flow_type) else { return Vec::new() };
    let path = flow["path"].as_str().expect("path").to_string();
    nodes.iter().filter(|n| n["type"] == "OsuSpriteText" && n["path"].as_str().is_some_and(|p| p.starts_with(&format!("{path}.")))).cloned().collect()
}

fn nodes_of_type(snapshot: &Value, type_name: &str) -> Vec<Value> {
    snapshot["nodes"].as_array().expect("nodes").iter().filter(|n| n["type"] == type_name).cloned().collect()
}

/// The subtree under the first node of `type_name` (itself included), in dump order.
fn nodes_subtree(snapshot: &Value, type_name: &str) -> Vec<Value> {
    let nodes = snapshot["nodes"].as_array().expect("nodes");
    let Some(root) = nodes.iter().find(|n| n["type"] == type_name) else { return Vec::new() };
    let path = root["path"].as_str().expect("path").to_string();
    nodes.iter().filter(|n| n["path"].as_str().is_some_and(|p| p == path || p.starts_with(&format!("{path}.")))).cloned().collect()
}

fn quad_close(a: &Value, b: &Value, tol: f64) -> bool {
    a.as_array().expect("quad").iter().zip(b.as_array().expect("quad")).all(|(x, y)| (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= tol)
}

fn colour_close(a: &Value, b: &Value) -> bool {
    a.as_array().expect("colour").iter().zip(b.as_array().expect("colour")).all(|(x, y)| (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= 1.0 / 255.0)
}

#[test]
fn the_global_offset_link_and_volume_slider_match_the_oracle() {
    let golden_path = root().join("reference/golden/ui/player-loader/link/player-loader.json");
    if !golden_path.exists() {
        skipped!("no golden {}", golden_path.display());
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("json");
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();

    // the golden is the hover/click capture: a handled click on the link's DrawableLinkCompiler at 1900 ms
    let trace = golden["trace"].as_array().expect("trace");
    assert!(
        trace.iter().any(|e| e["t"] == 1900.0 && e["kind"] == "event" && e["event"] == "click" && e["drawable"]["type"] == "DrawableLinkCompiler" && e["handled"] == true),
        "the golden's click on the link at 1900 ms"
    );
    assert!(trace.iter().any(|e| e["t"] == 1200.0 && e["kind"] == "sample" && e["name"] == "UI/default-hover"), "the golden's hover sample at 1200 ms");

    let Some(mut s) = slice_with(1920, 1080, &times, &linear(), 1.0e6, LoaderConfig::default()) else { return };
    let score = ReferenceScore::from_events(&reference_events(205, 8.0)).expect("reference score");
    s.screen.set_reference_score(&mut s.tree, &mut s.input, Some(score));

    let end = *times.last().unwrap();
    let mut i = 0i64;
    loop {
        let t = i as f64 * STEP_MS;
        if t > end {
            break;
        }
        match t {
            1200.0 => s.pending_inputs.push(Input::MouseMove(v2(1642.0, 900.0))),
            1900.0 => {
                s.pending_inputs.push(Input::MouseButton(MouseButton::Left, true));
                s.pending_inputs.push(Input::MouseButton(MouseButton::Left, false));
            }
            2152.0 => s.pending_inputs.push(Input::MouseMove(v2(1731.0, 584.0))),
            2200.0 => s.pending_inputs.push(Input::MouseButton(MouseButton::Left, true)),
            2300.0 => s.pending_inputs.push(Input::MouseMove(v2(1850.0, 584.0))),
            2400.0 => s.pending_inputs.push(Input::MouseButton(MouseButton::Left, false)),
            _ => {}
        }
        s.step(t);
        i += 1;
    }

    // the click reached the link: ours asks the app to open the global offset settings at the same time
    let open_at: Vec<f64> = s.events.iter().filter(|(_, e)| matches!(e, PlayerLoaderEvent::OpenGlobalOffset)).map(|(t, _)| *t).collect();
    assert_eq!(open_at, vec![1900.0], "OpenGlobalOffset events: {:?}", s.events);

    assert_eq!(s.snapshots.len(), times.len(), "snapshots taken");
    for (snap, ours) in golden["snapshots"].as_array().unwrap().iter().zip(&s.snapshots) {
        let t = snap["time"].as_f64().unwrap();
        let ours_doc = serde_json::json!({ "nodes": ours.lines.iter().map(|l| serde_json::from_str::<Value>(l).expect("dump line")).collect::<Vec<_>>() });

        // the link's words: same texts in the same order, quad within 0.5 px, draw colour within 1/255
        let want_words = nodes_by_text_flow(snap, "LinkFlowContainer");
        let got_words = nodes_by_text_flow(&ours_doc, "LinkFlowContainer");
        assert_eq!(got_words.len(), want_words.len(), "t={t}: link word count");
        assert!(!want_words.is_empty(), "t={t}: link words in the golden");
        for (g, w) in got_words.iter().zip(&want_words) {
            assert_eq!(g["text"], w["text"], "t={t}: link word text");
            assert!(quad_close(&g["quad"], &w["quad"], 0.5), "t={t} {:?}: quad {} vs oracle {}", w["text"], g["quad"], w["quad"]);
            assert!(colour_close(&g["draw_colour"], &w["draw_colour"]), "t={t} {:?}: colour {} vs oracle {}", w["text"], g["draw_colour"], w["draw_colour"]);
        }

        // the link's `DrawableLinkCompiler` subtree (the compiler, its `LinkHoverSounds` and its content container):
        // same types in the same order, present, relative-to-both, quads within 0.5 px
        let want_link = nodes_subtree(snap, "DrawableLinkCompiler");
        let got_link = nodes_subtree(&ours_doc, "DrawableLinkCompiler");
        assert_eq!(got_link.len(), want_link.len(), "t={t}: link compiler subtree size: ours {got_link:?}");
        assert!(!want_link.is_empty(), "t={t}: link compiler in the golden");
        for (g, w) in got_link.iter().zip(&want_link) {
            assert_eq!(g["type"], w["type"], "t={t}: link compiler node type");
            assert_eq!(g["present"], w["present"], "t={t} {:?}: link compiler present", w["type"]);
            assert_eq!(g.get("relative_size_axes"), w.get("relative_size_axes"), "t={t} {:?}: link compiler relative axes", w["type"]);
            assert!(quad_close(&g["quad"], &w["quad"], 0.5), "t={t} {:?}: quad {} vs oracle {}", w["type"], g["quad"], w["quad"]);
        }

        // every slider nub where lazer puts it (before the drag same as after, except the volume slider's)
        let want_nubs = nodes_of_type(snap, "SliderNub");
        let got_nubs = nodes_of_type(&ours_doc, "SliderNub");
        assert_eq!(got_nubs.len(), want_nubs.len(), "t={t}: slider nub count");
        for (g, w) in got_nubs.iter().zip(&want_nubs) {
            assert!(quad_close(&g["quad"], &w["quad"], 0.5), "t={t}: nub quad {} vs oracle {}", g["quad"], w["quad"]);
        }
    }

    // the drag landed the volume where the oracle's nub sits: at the top of its range
    let volume = s.screen.groups.hitsound_volume.get();
    assert!((volume - 1.0).abs() < 1e-9, "hitsound volume after the drag: {volume}");
    assert!(s.events.iter().any(|(_, e)| matches!(e, PlayerLoaderEvent::HitsoundVolumeChanged(v) if (*v - 1.0).abs() < 1e-9)), "{:?}", s.events);
}
