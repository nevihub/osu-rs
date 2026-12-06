//! Typing in the mod select's search box plays lazer's keyboard samples (`OsuTextBox.PlayFeedbackSample`): the song select host hands
//! them to the app like its other sounds. Needs lazer's extracted resources (`.assets/lazer`, or `OSU_RS_ASSETS`).

use osu_lazer::mod_select::footer::MapInfo;
use osu_lazer::song_select::host::{HostEvent, SongSelectHost};

#[test]
fn typing_in_the_mod_search_box_makes_keyboard_samples() {
    let Some(assets) = osu_app::skin::asset_dir() else {
        eprintln!("SKIPPED: no lazer resources");
        return;
    };
    let fonts = osu_app::lazer_select::read_fonts(&assets).expect("fonts");
    let mut host = SongSelectHost::new(fonts, &assets, [1280.0, 720.0], Vec::new());
    host.open_mods(&[], MapInfo { stars: 5.0, bpm: 180.0, cs: 4.0, ar: 9.0, od: 8.0, hp: 6.0 });
    let mut now = 0.0;
    let mut names = Vec::new();
    for _ in 0..40 {
        now += 16.0;
        host.frame(now);
    }
    for c in ["h", "d", "a"] {
        host.type_text(c);
        now += 40.0;
        for e in host.frame(now) {
            if let HostEvent::Sample(s) = e {
                assert!((0.98..=1.02).contains(&s.frequency), "the feedback pitch is 0.98 + RNG(0.04): {}", s.frequency);
                names.push(s.name);
            }
        }
    }
    assert!(!names.is_empty() && names.iter().all(|n| n.starts_with("Keyboard/key-")), "{names:?}");
    // the samples are handed over once
    assert!(host.frame(now + 40.0).iter().all(|e| !matches!(e, HostEvent::Sample(s) if s.name.starts_with("Keyboard/"))));
}
