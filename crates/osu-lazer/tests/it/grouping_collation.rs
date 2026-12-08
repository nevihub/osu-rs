//! The group title tie-break of song select against lazer's own comparer: `BeatmapCarouselFilterGrouping` orders groups with
//! `.ThenBy(g => g.Group.Title.ToString())`, that is `Comparer<string>.Default` on the system culture. The oracle command `string-compare`
//! (`reference/golden/string-compare/string-compare.json`, from `strings.txt` in the same folder, two byte-identical runs) gives the sign of the
//! comparison of every pair of 397 strings: accents, symbols, digits, kana, CJK, full width, mixed case, and the titles, artists, creators and
//! sources of the maps in `reference/maps` and lazer's test resources.
//!
//! Run `cargo nextest run -p osu-lazer --test it grouping_collation --no-capture` for the pairs that differ.

use osu_lazer::song_select::grouping::culture_compare;
use serde_json::Value;
use std::cmp::Ordering;

use crate::common::root;

fn sign(o: Ordering) -> char {
    match o {
        Ordering::Less => '-',
        Ordering::Equal => '0',
        Ordering::Greater => '1',
    }
}

#[test]
fn title_tie_break_matches_lazer_for_every_pair() {
    let path = root().join("reference/golden/string-compare/string-compare.json");
    let Ok(bytes) = std::fs::read(&path) else {
        skipped!("{} is missing", path.display());
        return;
    };
    let golden: Value = serde_json::from_slice(&bytes).unwrap();
    let strings: Vec<&str> = golden["strings"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    let matrix: Vec<&str> = golden["matrix"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    assert_eq!(matrix.len(), strings.len());

    let mut bad = Vec::new();
    for (i, a) in strings.iter().enumerate() {
        let row: Vec<char> = matrix[i].chars().collect();
        assert_eq!(row.len(), strings.len());
        for (j, b) in strings.iter().enumerate() {
            let ours = sign(culture_compare(a, b));
            if ours != row[j] {
                bad.push(format!("{a:?} vs {b:?}: ours {ours}, lazer {}", row[j]));
            }
        }
    }
    println!("{} strings, {} pairs, culture {}, {} differ", strings.len(), strings.len() * strings.len(), golden["culture"], bad.len());
    for line in bad.iter().take(60) {
        println!("  {line}");
    }
    assert!(bad.is_empty(), "{} pairs differ from lazer; first 20:\n{}", bad.len(), bad.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}
