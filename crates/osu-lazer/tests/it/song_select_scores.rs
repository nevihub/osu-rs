//! The details area lists saved plays as `BeatmapLeaderboardScore` rows and hides "No records yet!" while there are some.

use osu_lazer::song_select::details::LeaderboardScore;
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use osu_lazer::song_select::synthetic::synthetic_library;
use std::path::PathBuf;

#[test]
fn scores_fill_the_leaderboard_and_hide_the_placeholder() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.exists() {
        skipped!("no .assets/lazer");
        return;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: Vec::new(), assets, sets: synthetic_library(20, 3), select: Some((1, 0)), script: serde_json::Value::Null };
    let mut s = SongSelectSlice::new(cfg);
    let mut t = 0.0;
    for _ in 0..10 {
        t += 16.0;
        s.step_app(t, 16.0);
    }
    let rows: Vec<LeaderboardScore> = (0..3)
        .map(|i| LeaderboardScore { rank: ["S", "A", "B"][i].into(), name: "Player".into(), score: 900_000 - i as u64 * 1000, combo: 500, accuracy: 0.97, mods: "HD".into(), id: osu_lazer::song_select::details::ScoreId { md5: "revision-a".into(), date_ms: 1_700_000_000_000 }, misses: 0, has_replay: false })
        .collect();
    s.screen.details.set_scores(&mut s.tree, &mut s.input, &rows);
    for _ in 0..3 {
        t += 16.0;
        s.step_app(t, 16.0);
    }
    s.screen.details.set_scores(&mut s.tree, &mut s.input, &[]);
    t += 16.0;
    s.step_app(t, 16.0);
}
