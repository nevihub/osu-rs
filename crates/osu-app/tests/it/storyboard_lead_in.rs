//! Where the clock starts on maps with a storyboard (STRONG: lazer's source, no oracle run yet).
//!
//! lazer: `MasterGameplayClockContainer.findEarliestStartTime` takes `Storyboard.EarliestEventTime` into the start, and
//! `EarliestEventTime` leaves videos out. The fixtures are set 1038445 ("Chikatto Chika Chika"), trimmed to the first three objects:
//! "3mplify's Normal" has only a `Video` event (a `F` fade from -3000), "Xenon's Advanced" has no events at all. Both have the first
//! object at 833 ms, so `GameplayStartTime` is 833 - 2000 = -1167.

use osu_app::playfield::Playfield;
use osu_core::{load_playable, Mods};
use std::sync::Arc;

const NORMAL: &[u8] = include_bytes!("../fixtures/storyboard/chika_normal.osu");
const ADVANCED: &[u8] = include_bytes!("../fixtures/storyboard/chika_advanced.osu");

fn lead_in(osu: &[u8], osb: Option<&[u8]>) -> f64 {
    let mut map = load_playable(osu, &Mods::default()).expect("fixture loads");
    if osb.is_some() {
        map.metadata.storyboard_start = osu_core::storyboard_start::earliest_event_time(osu, osb);
    }
    Playfield::new(Arc::new(map)).lead_in_ms()
}

#[test]
fn the_control_map_without_events_starts_at_the_gameplay_start() {
    let map = load_playable(ADVANCED, &Mods::default()).unwrap();
    assert_eq!(map.metadata.storyboard_start, None);
    assert_eq!(map.objects[0].time_preempt, 1200.0 - 750.0 * 2.0 / 5.0);
    assert_eq!(lead_in(ADVANCED, None), -1167.0);
}

#[test]
fn a_video_alone_does_not_move_the_start() {
    let map = load_playable(NORMAL, &Mods::default()).unwrap();
    assert_eq!(map.metadata.storyboard_start, None, "lazer's EarliestEventTime skips StoryboardVideo");
    assert_eq!(lead_in(NORMAL, None), -1167.0);
}

#[test]
fn a_sprite_at_minus_3000_starts_the_play_there() {
    // the fixture has CRLF line ends, which lazer's reader splits the same way (a checkout with LF ends, as on macOS, is
    // turned back to CRLF first, so the inserted lines match the rest of the file)
    let text = String::from_utf8(NORMAL.to_vec()).unwrap().replace("\r\n", "\n").replace('\n', "\r\n").replace(
        "//Storyboard Layer 0 (Background)\r\n",
        "//Storyboard Layer 0 (Background)\r\nSprite,Background,Centre,\"a.png\",320,240\r\n F,0,-3000,-2000,0,1\r\n",
    );
    assert!(text.contains("-3000,-2000,0,1"));
    let map = load_playable(text.as_bytes(), &Mods::default()).unwrap();
    assert_eq!(map.metadata.storyboard_start, Some(-3000.0));
    assert_eq!(Playfield::new(Arc::new(map)).lead_in_ms(), -3000.0);
}

#[test]
fn the_sets_osb_counts_too_and_a_later_event_never_delays_the_start() {
    let osb = b"[Events]\nSprite,Foreground,Centre,\"b.png\",0,0\n F,0,-4500,-4000,0,1\n";
    assert_eq!(lead_in(NORMAL, Some(osb)), -4500.0);
    let late = b"[Events]\nSample,5000,Foreground,\"s.wav\"\n";
    assert_eq!(lead_in(ADVANCED, Some(late)), -1167.0);
}
