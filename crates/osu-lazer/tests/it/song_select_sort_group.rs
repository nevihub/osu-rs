//! The sort and group dropdowns of the filter control: a choice in the dropdown is reported for saving
//! (`OsuSetting.SongSelectSortingMode` / `SongSelectGroupMode`, bound with `config.BindWith` in lazer's
//! `FilterControl.load`), a choice set from outside (the saved one, at startup) is not; and Ctrl+Enter starts the
//! map with autoplay (`SoloSongSelect.OnStart`).
//!
//! The pointer and keys go through the host's input path, as the window delivers them.

use osu_lazer::song_select::criteria::{GroupMode, SortMode};
use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use osu_lazer::song_select::host::{HostEvent, HostKey, SongSelectHost};
use osu_lazer::song_select::screen::ScreenEvent;
use osu_ui::{MouseButton, NodeId, Tree};

fn sets() -> Vec<SetInfo> {
    ["A", "B", "C"]
        .iter()
        .enumerate()
        .map(|(i, md5)| {
            let mut s = SetInfo::new(i as u64 + 1, &format!("Song {md5}"), "Artist", "Mapper");
            s.difficulties.push(DifficultyInfo { name: "Normal".into(), md5: md5.to_string(), ..Default::default() });
            s
        })
        .collect()
}

fn host() -> Option<SongSelectHost> {
    let assets = crate::common::manifest_dir().join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(SongSelectHost::new(osu_lazer::results::slice::load_results_fonts(&assets), &assets, [1366.0, 768.0], sets()))
}

fn run_events(h: &mut SongSelectHost, t: &mut f64, ms: f64) -> Vec<HostEvent> {
    let mut out = Vec::new();
    let until = *t + ms;
    while *t < until {
        out.extend(h.frame(*t));
        *t += 4.0;
    }
    out
}

fn find(tree: &Tree, from: NodeId, name: &str) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack = vec![from];
    while let Some(n) = stack.pop() {
        let node = tree.node(n);
        if node.type_name == Some(name) || node.name == name {
            out.push(n);
        }
        stack.extend(node.children.iter().rev());
    }
    out
}

fn click(h: &mut SongSelectHost, t: &mut f64, node: NodeId) {
    let q = h.tree.screen_space_draw_quad(node);
    h.mouse_move((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
    run_events(h, t, 40.0);
    h.mouse_button(MouseButton::Left, true);
    run_events(h, t, 40.0);
    h.mouse_button(MouseButton::Left, false);
    run_events(h, t, 40.0);
}

/// Opens the dropdown of `type_name` and clicks its row `row`.
fn choose(h: &mut SongSelectHost, t: &mut f64, type_name: &str, row: usize) {
    let dd = find(&h.tree, h.screen.filter.root, type_name)[0];
    let header = find(&h.tree, dd, "ClickHandler")[0];
    click(h, t, header);
    run_events(h, t, 500.0);
    let rows = find(&h.tree, dd, "ShearedMenuItem");
    click(h, t, rows[row]);
    run_events(h, t, 500.0);
}

/// lazer: FilterControl's sort dropdown (`config.BindWith(OsuSetting.SongSelectSortingMode, sortDropdown.Current)`)
/// and group dropdown (`SongSelectGroupMode`): the user's choice is saved, the startup value is not re-reported.
#[test]
fn choosing_sort_and_group_reports_them_for_saving() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run_events(&mut h, &mut t, 1500.0);
    assert_eq!(h.take_sort_change(), None, "nothing chosen yet");
    assert_eq!(h.take_group_change(), None, "nothing chosen yet");

    // row 2 of the sort dropdown is BPM (lazer's SortMode order)
    choose(&mut h, &mut t, "ShearedDropdown", 2);
    assert_eq!(h.take_sort_change(), Some(SortMode::Bpm));
    assert_eq!(h.screen.filter.create_criteria().sort, SortMode::Bpm);
    assert_eq!(h.take_sort_change(), None, "reported once");

    // row 4 of the group dropdown is Collections (lazer's GroupMode order)
    choose(&mut h, &mut t, "GroupModeDropdown", 4);
    assert_eq!(h.take_group_change(), Some(GroupMode::Collections));
    assert_eq!(h.screen.filter.create_criteria().group, GroupMode::Collections);

    // A value set from outside (the saved one at startup) applies but is not reported back.
    let Some(mut h2) = host() else { return };
    let mut t2 = 0.0;
    run_events(&mut h2, &mut t2, 500.0);
    h2.screen.filter.set_sort(&mut h2.tree, SortMode::Length);
    h2.screen.filter.set_group(&mut h2.tree, GroupMode::Artist);
    run_events(&mut h2, &mut t2, 500.0);
    assert_eq!(h2.take_sort_change(), None);
    assert_eq!(h2.take_group_change(), None);
    let c = h2.screen.filter.create_criteria();
    assert_eq!((c.sort, c.group), (SortMode::Length, GroupMode::Artist));
}

/// The autoplay flag of the first play Enter starts (repeated Enters: the first may only select the difficulty).
fn first_play_autoplay(ctrl: bool) -> Option<bool> {
    let mut h = host()?;
    let mut t = 0.0;
    run_events(&mut h, &mut t, 1500.0);
    // the global beatmap the app starts song select with (the first difficulty, as the slice harness sets it)
    h.screen.model.set_current_beatmap(Some((0, 0)));
    h.screen.set_global_beatmap(&mut h.tree, Some((0, 0)));
    run_events(&mut h, &mut t, 400.0);
    next_play_autoplay(&mut h, &mut t, ctrl)
}

/// Presses Enter (with Ctrl held first when `ctrl`) until a play starts; its autoplay flag.
fn next_play_autoplay(h: &mut SongSelectHost, t: &mut f64, ctrl: bool) -> Option<bool> {
    if ctrl {
        h.key(HostKey::Ctrl, true);
    }
    let mut found = None;
    for _ in 0..4 {
        h.key(HostKey::Enter, true);
        let events = run_events(h, t, 240.0);
        h.key(HostKey::Enter, false);
        run_events(h, t, 40.0);
        if let Some(auto) = events.iter().find_map(|e| match e {
            HostEvent::Screen(ScreenEvent::Play(_, _, auto)) => Some(*auto),
            _ => None,
        }) {
            found = Some(auto);
            break;
        }
    }
    found
}

/// lazer: SoloSongSelect.OnStart: "Ctrl+Enter should start map with autoplay enabled" (the Ctrl key held when the
/// play starts marks it).
#[test]
fn ctrl_enter_plays_with_autoplay_plain_enter_without() {
    assert_eq!(first_play_autoplay(false), Some(false));
    assert_eq!(first_play_autoplay(true), Some(true));
}

/// A Ctrl released while the loader has the keyboard is not still held when song select comes back: the next
/// plain Enter plays without autoplay.
#[test]
fn ctrl_released_behind_the_loader_does_not_stay_held() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run_events(&mut h, &mut t, 1500.0);
    h.screen.model.set_current_beatmap(Some((0, 0)));
    h.screen.set_global_beatmap(&mut h.tree, Some((0, 0)));
    run_events(&mut h, &mut t, 400.0);
    assert_eq!(next_play_autoplay(&mut h, &mut t, true), Some(true));
    // the Ctrl release went to the loader, never to song select
    run_events(&mut h, &mut t, 400.0);
    assert_eq!(next_play_autoplay(&mut h, &mut t, false), Some(false), "Ctrl stayed latched after the autoplay launch");
}

/// A Ctrl whose release an overlay swallowed (Ctrl+O opens settings, which takes the release) is dropped once the
/// window reports Ctrl up: the next plain Enter plays without autoplay (lazer reads the keyboard at `OnStart`).
#[test]
fn ctrl_release_swallowed_by_an_overlay_does_not_start_autoplay() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run_events(&mut h, &mut t, 1500.0);
    h.screen.model.set_current_beatmap(Some((0, 0)));
    h.screen.set_global_beatmap(&mut h.tree, Some((0, 0)));
    run_events(&mut h, &mut t, 400.0);
    // Ctrl went down here, its release went to the settings overlay; the window's modifier state says it is up
    h.key(HostKey::Ctrl, true);
    run_events(&mut h, &mut t, 100.0);
    h.sync_modifiers(false, false);
    assert_eq!(next_play_autoplay(&mut h, &mut t, false), Some(false), "a swallowed Ctrl release started autoplay");
}
