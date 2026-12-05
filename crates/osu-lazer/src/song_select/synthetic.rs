//! A synthetic library for speed checks.

use super::data::{DifficultyInfo, SetInfo};

/// `sets` sets with `diffs_per_set` difficulties each; titles and artists come from a fixed word list in a pseudo-random order, so
/// searches hit a realistic share of them.
pub fn synthetic_library(sets: usize, diffs_per_set: usize) -> Vec<SetInfo> {
    const WORDS: [&str; 24] = [
        "Dohna", "Blue", "Zenith", "Moonlight", "Sakura", "Dream", "Freedom", "Dive", "Night", "Planet", "Echo", "Crimson", "Harmony", "Rave", "Neon",
        "Ocean", "Tempest", "Aria", "Lost", "Chronos", "Spirit", "Wave", "Cosmic", "Fragment",
    ];
    const NAMES: [&str; 12] = ["Easy", "Normal", "Hard", "Insane", "Expert", "Extra", "Another", "Hyper", "Collab", "Lunatic", "Beginner", "Oni"];
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    (0..sets)
        .map(|i| {
            let title = format!("{} {} {}", WORDS[next() as usize % 24], WORDS[next() as usize % 24], next() % 1000);
            let artist = format!("{} {}", WORDS[next() as usize % 24], WORDS[next() as usize % 24]);
            let creator = format!("mapper{}", next() % 3000);
            let mut s = SetInfo::new(i as u64 + 1, &title, &artist, &creator);
            s.tags = format!("{} {} tag{}", WORDS[next() as usize % 24].to_lowercase(), WORDS[next() as usize % 24].to_lowercase(), next() % 50);
            s.date_added_ms = (next() % 1_000_000_000) as i64;
            s.online_id = (i + 1) as i32;
            for d in 0..diffs_per_set {
                s.difficulties.push(DifficultyInfo {
                    name: NAMES[(next() as usize + d) % 12].to_string(),
                    star_rating: 1.0 + d as f64 * 1.1 + (next() % 100) as f64 / 100.0,
                    length_ms: 90_000.0 + (next() % 120_000) as f64,
                    bpm: 120.0 + (next() % 100) as f64,
                    online_id: (i * 10 + d + 1) as i32,
                    ..DifficultyInfo::default()
                });
            }
            s
        })
        .collect()
}
