//! The local leaderboard: the Sort dropdown reorders the rows (`ScoreInfoExtensions.OrderByCriteria`) and a right click on a row opens its
//! context menu with the items that need a replay file, the export or the database greyed out.
//!
//! lazer: osu.Game/Scoring/ScoreInfoExtensions.cs, osu.Game/Screens/Select/BeatmapLeaderboardScore.cs (`ContextMenuItems`). The pointer goes
//! through the host's input path, as the window delivers it.

use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use osu_lazer::song_select::details::{order_by_criteria, DetailsEvent, LeaderboardScore, LeaderboardSortMode, ScoreMenuAction};
use osu_lazer::song_select::host::{HostEvent, SongSelectHost};
use osu_ui::{MouseButton, NodeId, Tree};

fn score(name: &str, score: u64, acc: f64, combo: u32, misses: u32, date: i64, mods: &str) -> LeaderboardScore {
    LeaderboardScore { rank: "A".into(), name: name.into(), score, combo, accuracy: acc, mods: mods.into(), id: osu_lazer::song_select::details::ScoreId { md5: "revision-a".into(), date_ms: date }, misses, has_replay: true }
}

fn scores() -> Vec<LeaderboardScore> {
    vec![
        score("high", 900_000, 0.95, 400, 5, 100, "HD"),
        score("acc", 800_000, 0.99, 300, 2, 200, ""),
        score("combo", 850_000, 0.97, 500, 2, 50, ""),
        score("recent", 700_000, 0.90, 100, 9, 300, ""),
    ]
}

fn names(v: &[LeaderboardScore]) -> Vec<&str> {
    v.iter().map(|s| s.name.as_str()).collect()
}

#[test]
fn order_by_criteria_matches_lazer() {
    let s = scores();
    assert_eq!(names(&order_by_criteria(&s, LeaderboardSortMode::Score)), ["high", "combo", "acc", "recent"]);
    assert_eq!(names(&order_by_criteria(&s, LeaderboardSortMode::Accuracy)), ["acc", "combo", "high", "recent"]);
    assert_eq!(names(&order_by_criteria(&s, LeaderboardSortMode::MaxCombo)), ["combo", "high", "acc", "recent"]);
    // fewest misses first, ties by score
    assert_eq!(names(&order_by_criteria(&s, LeaderboardSortMode::Misses)), ["combo", "acc", "high", "recent"]);
    assert_eq!(names(&order_by_criteria(&s, LeaderboardSortMode::Date)), ["recent", "acc", "high", "combo"]);
}

fn host() -> Option<SongSelectHost> {
    let assets = crate::common::manifest_dir().join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut set = SetInfo::new(1, "Song", "Artist", "Mapper");
    set.difficulties.push(DifficultyInfo { name: "Normal".into(), md5: "A".into(), ..Default::default() });
    Some(SongSelectHost::new(osu_lazer::results::slice::load_results_fonts(&assets), &assets, [1366.0, 768.0], vec![set]))
}

fn run(h: &mut SongSelectHost, t: &mut f64, ms: f64) -> Vec<HostEvent> {
    let until = *t + ms;
    let mut out = Vec::new();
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

fn text_of(tree: &Tree, from: NodeId) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![from];
    while let Some(n) = stack.pop() {
        let node = tree.node(n);
        if node.alpha > 0.0 && let Some(t) = node.text.as_ref() {
            out.push(t.text.clone());
        }
        stack.extend(node.children.iter().rev());
    }
    out
}

fn click(h: &mut SongSelectHost, t: &mut f64, node: NodeId, button: MouseButton) -> Vec<HostEvent> {
    let q = h.tree.screen_space_draw_quad(node);
    h.mouse_move((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
    let mut out = run(h, t, 40.0);
    h.mouse_button(button, true);
    out.extend(run(h, t, 40.0));
    h.mouse_button(button, false);
    out.extend(run(h, t, 40.0));
    out
}

/// The rows from top to bottom, as the player names they show.
fn row_order(h: &SongSelectHost) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = find(&h.tree, h.screen.details.root, "BeatmapLeaderboardScore")
        .into_iter()
        .map(|r| (h.tree.screen_space_draw_quad(r).tl.y, text_of(&h.tree, r).into_iter().find(|t| scores().iter().any(|s| &s.name == t)).unwrap_or_default()))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

fn row_of(h: &SongSelectHost, name: &str) -> NodeId {
    find(&h.tree, h.screen.details.root, "BeatmapLeaderboardScore").into_iter().find(|r| text_of(&h.tree, *r).iter().any(|t| t == name)).unwrap()
}

fn menu_labels(h: &SongSelectHost) -> Vec<String> {
    find(&h.tree, h.screen.details.root, "DrawableOsuMenuItem").iter().map(|i| text_of(&h.tree, *i).concat()).collect()
}

#[test]
fn sort_dropdown_reorders_and_right_click_opens_the_menu() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);
    h.set_scores(&scores());
    run(&mut h, &mut t, 500.0);
    assert_eq!(row_order(&h), ["high", "combo", "acc", "recent"]);

    // Sort: Max Combo
    let root = h.screen.details.root;
    let dd = find(&h.tree, root, "ShearedDropdown")[0];
    let header = find(&h.tree, dd, "ClickHandler")[0];
    click(&mut h, &mut t, header, MouseButton::Left);
    let items = find(&h.tree, dd, "ShearedMenuItem");
    assert_eq!(items.len(), 5);
    click(&mut h, &mut t, items[2], MouseButton::Left);
    run(&mut h, &mut t, 500.0);
    assert_eq!(h.screen.details.sort(), LeaderboardSortMode::MaxCombo);
    assert_eq!(row_order(&h), ["combo", "high", "acc", "recent"]);

    // right click on "combo" (no mods): no "Use these mods", the three file items are greyed out
    let combo = row_of(&h, "combo");
    click(&mut h, &mut t, combo, MouseButton::Right);
    assert_eq!(menu_labels(&h), ["Watch replay", "Export", "Delete"]);
    // a disabled item does nothing
    let item = find(&h.tree, root, "DrawableOsuMenuItem")[1];
    let events = click(&mut h, &mut t, item, MouseButton::Left);
    assert!(!events.iter().any(|e| matches!(e, HostEvent::Details(_))));

    // "high" has mods: "Use these mods" comes first, is enabled and reports the score
    let high = row_of(&h, "high");
    click(&mut h, &mut t, high, MouseButton::Right);
    assert_eq!(menu_labels(&h), ["Use these mods", "Watch replay", "Export", "Delete"]);
    let item = find(&h.tree, root, "DrawableOsuMenuItem")[0];
    let events = click(&mut h, &mut t, item, MouseButton::Left);
    let got = events.iter().find_map(|e| if let HostEvent::Details(DetailsEvent::ScoreMenu(a, s)) = e { Some((*a, s.name.clone())) } else { None });
    assert_eq!(got, Some((ScoreMenuAction::UseTheseMods, "high".to_string())));
}

/// A left click on a row names the score on that row (its `date_ms`), whatever the Sort order shows there, and the menu lists the file items
/// ("Watch replay" ...) only for a score with a replay file.
#[test]
fn a_left_click_on_a_sorted_row_names_that_score_and_watch_replay_follows_the_replay() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);
    let mut list = scores();
    list[0].has_replay = false; // "high", date 100: no files, so lazer's menu has only "Use these mods" for it (`Score.Files.Count <= 0`)
    h.screen.details.set_menu_caps(osu_lazer::song_select::details::ScoreMenuCaps { watch_replay: true, ..Default::default() });
    h.set_scores(&list);
    run(&mut h, &mut t, 500.0);
    // sorted by Date the rows are recent (300), acc (200), high (100), combo (50): not the list's own order
    h.screen.details.set_sort(&mut h.tree, &mut h.input, LeaderboardSortMode::Date);
    run(&mut h, &mut t, 500.0);
    assert_eq!(row_order(&h), ["recent", "acc", "high", "combo"]);
    for (name, date) in [("acc", 200), ("combo", 50), ("recent", 300), ("high", 100)] {
        let row = row_of(&h, name);
        click(&mut h, &mut t, row, MouseButton::Left);
        assert_eq!(h.screen.details.take_score_clicks(), vec![osu_lazer::song_select::details::ScoreId { md5: "revision-a".into(), date_ms: date }], "{name}");
    }

    // "Watch replay" of a score with a replay is enabled; a score without files has no such item
    let watch_enabled = |h: &mut SongSelectHost, t: &mut f64, name: &str| {
        let row = row_of(h, name);
        click(h, t, row, MouseButton::Right);
        let items = find(&h.tree, h.screen.details.root, "DrawableOsuMenuItem");
        let watch = items.into_iter().find(|i| text_of(&h.tree, *i).concat().starts_with("Watch replay"))?;
        Some(h.tree.node(watch).alpha > 0.5)
    };
    assert_eq!(watch_enabled(&mut h, &mut t, "recent"), Some(true));
    let item = find(&h.tree, h.screen.details.root, "DrawableOsuMenuItem")
        .into_iter().find(|i| text_of(&h.tree, *i).concat().starts_with("Watch replay")).unwrap();
    for score in &mut list {
        score.id.md5 = "revision-b".into();
    }
    h.set_scores(&list);
    let events = click(&mut h, &mut t, item, MouseButton::Left);
    assert!(events.iter().any(|event| matches!(event,
        HostEvent::Details(DetailsEvent::ScoreMenu(ScoreMenuAction::WatchReplay, score))
            if score.id.md5.as_ref() == "revision-a" && score.id.date_ms == 300
    )));

    let row = row_of(&h, "acc");
    click(&mut h, &mut t, row, MouseButton::Left);
    h.screen.details.take_score_clicks();
    assert_eq!(watch_enabled(&mut h, &mut t, "high"), None);
}

#[test]
fn a_score_menu_uses_the_right_click_position_even_when_the_pointer_moves_in_the_same_frame() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);
    h.set_scores(&scores());
    run(&mut h, &mut t, 500.0);
    let q = h.tree.screen_space_draw_quad(row_of(&h, "high"));
    let at = (q.tl + q.br) * 0.5;
    h.mouse_move(at.x, at.y);
    h.mouse_button(MouseButton::Right, true);
    h.mouse_move(at.x + 80.0, at.y + 10.0);
    h.mouse_button(MouseButton::Right, false);
    run(&mut h, &mut t, 350.0);

    assert_eq!(menu_labels(&h), ["Use these mods", "Watch replay", "Export", "Delete"]);
    // The unpopulated personal-best menu also exists under a hidden parent.
    let first = find(&h.tree, h.screen.details.root, "DrawableOsuMenuItem")[0];
    let menu = find(&h.tree, h.screen.details.root, "OsuContextMenu").into_iter()
        .find(|&m| h.tree.is_rooted_at(first, m)).unwrap();
    let corner = h.tree.screen_space_draw_quad(menu).tl;
    assert!((corner.x - at.x).abs() < 0.001 && (corner.y - at.y).abs() < 0.001, "menu at {corner:?}, press at {at:?}");
}

#[test]
fn fading_rows_retire_once_and_cannot_open_a_stale_score_menu() {
    let Some(mut h) = host() else { return };
    let list = scores();
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);
    h.set_scores(&list);
    run(&mut h, &mut t, 600.0);
    let old = row_of(&h, "combo");
    h.set_scores(&list[..1]);
    let count = |h: &SongSelectHost| find(&h.tree, h.screen.details.root, "BeatmapLeaderboardScore").len();
    assert_eq!(count(&h), list.len() + 1);
    click(&mut h, &mut t, old, MouseButton::Right);
    assert!(menu_labels(&h).is_empty());
    for i in 0..8 {
        h.set_scores(&list[..(i % 3 + 1)]);
        run(&mut h, &mut t, 40.0);
    }
    // One last change while the previous fade-ins are still pending.
    h.set_scores(&list);
    run(&mut h, &mut t, 220.0);
    assert_eq!(count(&h), list.len());
    run(&mut h, &mut t, 500.0);
    assert_eq!(row_order(&h), ["high", "combo", "acc", "recent"]);
    let row = row_of(&h, "combo");
    click(&mut h, &mut t, row, MouseButton::Right);
    assert_eq!(menu_labels(&h), ["Watch replay", "Export", "Delete"]);
}
