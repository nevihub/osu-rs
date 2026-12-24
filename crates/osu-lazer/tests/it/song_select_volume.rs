//! `ScrollAdjustsVolume` on the song select (lazer: `SongSelect.load` adds it first, so it gets a scroll only when nothing above it takes it):
//! a scroll that the carousel does not take asks the app to adjust the volume (`VolumeOverlay.Adjust(IncreaseVolume, delta, precise)`). STRONG: `osu.Game/Overlays/Volume/ScrollAdjustsVolume.cs`.

use crate::common::root;
use osu_lazer::song_select::host::{HostEvent, HostKey, SongSelectHost};
use osu_lazer::song_select::screen::ScreenEvent;

#[test]
fn a_scroll_nothing_takes_adjusts_the_volume() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut host = SongSelectHost::new(osu_lazer::results::slice::load_results_fonts(&assets), &assets, [1366.0, 768.0], Vec::new());
    // the carousel's scroll container takes every scroll (`ReceivePositionalInputAtSubTree`), so it is made deaf to get the ScrollAdjustsVolume
    // behind it a turn; this checks the node's own handler
    let scroll = host.screen.view.scroll;
    host.tree.set_input(scroll, osu_ui::InputProps::DEFAULT);
    let mut events = Vec::new();
    host.mouse_move(300.0, 300.0);
    for i in 0..10 {
        events.extend(host.frame(f64::from(i) * 16.0));
    }
    // lazer: LeftSideInteractionContainer.cs LeftSideInteractionContainer.OnScroll
    // The left side consumes a plain scroll, but must let a modified scroll reach the volume handler.
    host.scroll(1.0);
    events.extend(host.frame(160.0));
    host.key(HostKey::Ctrl, true);
    host.scroll(-1.0);
    events.extend(host.frame(176.0));
    host.key(HostKey::Ctrl, false);
    host.mouse_move(1000.0, 300.0);
    host.scroll(-2.0);
    for i in 12..16 {
        events.extend(host.frame(f64::from(i) * 16.0));
    }
    let volume: Vec<(f32, bool)> = events
        .iter()
        .filter_map(|e| match e {
            HostEvent::Screen(ScreenEvent::AdjustVolume { delta, precise }) => Some((*delta, *precise)),
            _ => None,
        })
        .collect();
    assert_eq!(volume, vec![(-1.0, false), (-2.0, false)], "{events:?}");
}
