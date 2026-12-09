//! Results screen behaviours of lazer's `ResultsScreen` that the host depends on (STRONG: read in the source, checked on our tree):
//! the pp row's dim and tooltip, the retry button's tooltip, which configurations have the hotkey retry, the panel focus sample's balance
//! and the background fades' easing. The oracle already proves the dim (`performance_statistic_is_dimmed_by_unranked_mods_only`).

use crate::common::root;
use osu_lazer::results::data::{ResultsScore, ScoreRank};
use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use osu_ui::{Easing, NodeId, TooltipContent, Tree};

fn slice(score: ResultsScore, screen: ScreenConfig) -> Option<ResultsSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(ResultsSlice::new(SliceConfig {
        width: 1280,
        height: 720,
        snapshot_times: vec![],
        assets,
        script: serde_json::Value::Null,
        score,
        screen,
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    }))
}

fn find(tree: &Tree, from: NodeId, name: &str) -> Option<NodeId> {
    if tree.node(from).type_name == Some(name) {
        return Some(from);
    }
    tree.node(from).children.iter().find_map(|c| find(tree, *c, name))
}

fn tooltip(s: &ResultsSlice, name: &str) -> Option<String> {
    let id = find(&s.tree, s.tree.root(), name).unwrap_or_else(|| panic!("no {name} in the tree"));
    match s.tree.valid_tooltip_content(id) {
        Some(TooltipContent::Text(t)) => Some(t),
        _ => None,
    }
}

fn alpha(s: &ResultsSlice, name: &str) -> f32 {
    s.tree.node(find(&s.tree, s.tree.root(), name).expect("node")).alpha
}

const UNRANKED_MAP: &str = "Performance points are not granted for this score because the beatmap is not ranked.";
const UNRANKED_MODS: &str = "Performance points are not granted for this score because of unranked mods.";
const FAILED: &str = "Performance points are not granted for failed scores.";

/// `PerformanceStatistic.setPerformanceValue`: the first reason wins; no reason leaves the row bright with no tooltip.
#[test]
fn pp_row_dims_with_lazers_reason_text() {
    let cases: [(bool, &[&str], ScoreRank, Option<&str>); 5] = [
        (false, &[], ScoreRank::A, Some(UNRANKED_MAP)),
        (false, &["RX"], ScoreRank::F, Some(UNRANKED_MAP)),
        (true, &["RX"], ScoreRank::F, Some(UNRANKED_MODS)),
        (true, &["HD"], ScoreRank::F, Some(FAILED)),
        (true, &["HD"], ScoreRank::A, None),
    ];
    for (grants, mods, rank, want) in cases {
        let mut score = oracle_score();
        score.beatmap.grants_performance_points = grants;
        score.mods = mods.iter().map(|m| m.to_string()).collect();
        score.rank = rank;
        let Some(mut s) = slice(score, ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() }) else { return };
        s.run(4500.0);
        assert_eq!(tooltip(&s, "PerformanceStatistic").as_deref(), want, "grants {grants} mods {mods:?} rank {rank:?}");
        assert_eq!(alpha(&s, "PerformanceStatistic"), if want.is_some() { 0.5 } else { 1.0 });
    }
}

/// `RetryButton.load`: `TooltipText = player is ReplayPlayer ? "replay" : "retry"`.
#[test]
fn retry_button_tooltip_names_the_player() {
    for (replay_player, want) in [(false, "retry"), (true, "replay")] {
        let screen = ScreenConfig { has_player: true, allow_retry: true, replay_player, ..ScreenConfig::default() };
        let Some(s) = slice(oracle_score(), screen) else { return };
        assert_eq!(tooltip(&s, "RetryButton").as_deref(), Some(want));
    }
}

/// `ResultsScreen.load`: the retry button needs `player != null && AllowRetry`; the hotkey retry also exists after a `ReplayPlayer` that
/// allows watching the replay (`ReplayPlayer.CreateResults`: a watched replay has `AllowRetry = false`, `AllowWatchingReplay = true`).
#[test]
fn watched_replay_has_the_hotkey_but_no_retry_button() {
    let watched = ScreenConfig { has_player: true, allow_retry: false, allow_watching_replay: true, replay_player: true, is_local_play: false };
    let auto = ScreenConfig { has_player: true, allow_retry: true, allow_watching_replay: false, replay_player: true, is_local_play: false };
    let played = ScreenConfig { has_player: true, allow_retry: true, allow_watching_replay: true, replay_player: false, is_local_play: true };
    let from_song_select = ScreenConfig::default();
    for (cfg, button, hotkey) in [(watched, false, true), (auto, true, true), (played, true, true), (from_song_select, false, false)] {
        let Some(s) = slice(oracle_score(), cfg) else { return };
        assert_eq!(find(&s.tree, s.tree.root(), "RetryButton").is_some(), button, "{cfg:?}");
        assert_eq!(s.screen.has_hotkey_retry(), hotkey, "{cfg:?}");
    }
}

/// `ResultsScreen.OnEntering` fades the background with no easing.
#[test]
fn entering_background_fade_has_no_easing() {
    let Some(mut s) = slice(oracle_score(), ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() }) else { return };
    s.run(100.0);
    let first = s.events.iter().find_map(|(_, e)| if let ResultsEvent::Background { easing, duration, .. } = e { Some((*easing, *duration)) } else { None });
    assert_eq!(first, Some((Easing::None, 250.0)));
}

/// `ScorePanel.Update`: the focus sample's balance is `(clamp(centre.x / width, -1, 1) * 2 - 1) * 0.6` of the panel's place, so it stays in
/// -1.8..=0.6 and a sample played on selecting a panel is no longer centred by default.
#[test]
fn panel_focus_sample_balance_follows_the_panel() {
    let Some(mut s) = slice(oracle_score(), ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() }) else { return };
    s.run(1500.0);
    let mut other = oracle_score();
    other.id = 2;
    s.add_scores(vec![other]);
    s.run(1600.0);
    s.select_score(2);
    s.run(2400.0);
    let balance: Vec<f64> = s
        .events
        .iter()
        .filter_map(|(_, e)| match e {
            ResultsEvent::Sound(p) if p.name == "Results/score-panel-focus" => Some(p.balance),
            _ => None,
        })
        .collect();
    assert!(!balance.is_empty(), "the focus sample played on selecting a panel");
    for b in balance {
        assert!((-1.8..=0.6).contains(&b) && b != 0.0, "balance {b}");
    }
}
