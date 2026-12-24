//! lazer: osu.Game.Tests/NonVisual/Filtering/FilterQueryParserTest.cs, ported case by case.

use super::criteria::{FilterCriteria, MatchMode};
use super::data::{DifficultyInfo, OnlineDates, OnlineStatus, SetInfo};
use super::filter::{check_criteria_match, SearchIndex};
use super::query_dates::{date_only, DATE_MAX, DATE_MIN};

fn apply(query: &str) -> FilterCriteria {
    let mut c = FilterCriteria::new();
    c.apply_queries(query);
    c
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn terms(c: &FilterCriteria) -> Vec<(&str, MatchMode)> {
    c.search_terms.iter().map(|t| (t.search_term(), t.match_mode())).collect()
}

#[test]
fn bare_words() {
    let c = apply("looking for a beatmap");
    assert_eq!(c.search_text(), "looking for a beatmap");
    assert_eq!(c.search_terms.len(), 4);
}

#[test]
fn bare_words_with_exact_match() {
    let c = apply("looking for \"a beatmap\"! like \"this\"");
    assert_eq!(c.search_text(), "looking for \"a beatmap\"! like \"this\"");
    assert_eq!(
        terms(&c),
        [
            ("a beatmap", MatchMode::FullPhrase),
            ("this", MatchMode::IsolatedPhrase),
            ("looking", MatchMode::Substring),
            ("for", MatchMode::Substring),
            ("like", MatchMode::Substring)
        ]
    );
}

#[test]
fn full_phrase_with_exclamation_point_in_term() {
    let c = apply("looking for \"circles!\"!");
    assert_eq!(c.search_text(), "looking for \"circles!\"!");
    assert_eq!(terms(&c), [("circles!", MatchMode::FullPhrase), ("looking", MatchMode::Substring), ("for", MatchMode::Substring)]);
}

#[test]
fn broken_full_phrase() {
    let c = apply("\"!");
    assert_eq!(c.search_text(), "\"!");
    assert_eq!(terms(&c), [("!", MatchMode::IsolatedPhrase)]);
}

#[test]
fn star_queries() {
    for variant in ["star", "stars"] {
        let c = apply(&format!("{variant}<4 easy"));
        assert_eq!(c.search_text().trim(), "easy");
        assert_eq!(c.search_terms.len(), 1);
        assert_eq!(c.star_difficulty.max, Some(4.0));
        assert_eq!(c.star_difficulty.min, None);
    }
}

#[test]
fn star_queries_inclusive() {
    let c = apply("stars>=6");
    assert_eq!(c.star_difficulty.min, Some(6.0));
    assert!(c.star_difficulty.is_lower_inclusive);
    assert_eq!(c.star_difficulty.max, None);
}

#[test]
fn approach_rate_queries() {
    let c = apply("ar>=9 difficult");
    assert_eq!(c.search_text().trim(), "difficult");
    assert_eq!(c.search_terms.len(), 1);
    let min = c.approach_rate.min.unwrap();
    assert!(min > 8.9 && min < 9.0);
    assert_eq!(c.approach_rate.max, None);
}

#[test]
fn drain_rate_queries() {
    for q in ["dr>2 quite specific dr<:6", "hp>2 quite specific hp<=6"] {
        let c = apply(q);
        assert_eq!(c.search_text().trim(), "quite specific");
        assert_eq!(c.search_terms.len(), 2);
        let (min, max) = (c.drain_rate.min.unwrap(), c.drain_rate.max.unwrap());
        assert!(min > 2.0 && min < 2.1);
        assert!(max > 6.0);
    }
}

#[test]
fn overall_difficulty_queries() {
    let c = apply("od>4 easy od<8");
    assert_eq!(c.search_text().trim(), "easy");
    assert_eq!(c.search_terms.len(), 1);
    let (min, max) = (c.overall_difficulty.min.unwrap(), c.overall_difficulty.max.unwrap());
    assert!(min > 4.0 && min < 4.1);
    assert!(max > 7.9 && max < 8.0);
}

#[test]
fn bpm_queries() {
    let c = apply("bpm=200");
    assert_eq!((c.bpm.min, c.bpm.max), (Some(199.5), Some(200.5)));
    let c = apply("bpm>:200 gotta go fast");
    assert_eq!(c.search_text().trim(), "gotta go fast");
    assert_eq!(c.search_terms.len(), 3);
    assert_eq!((c.bpm.min, c.bpm.max), (Some(199.5), None));
}

#[test]
fn length_queries() {
    const SEC: f64 = 1000.0;
    const MIN: f64 = 60_000.0;
    const HOUR: f64 = 3_600_000.0;
    let cases: [(&str, f64, f64); 19] = [
        ("23s", 23.0 * SEC, SEC),
        ("9m", 9.0 * MIN, MIN),
        ("0.25h", 0.25 * HOUR, HOUR),
        ("70", 70.0 * SEC, SEC),
        ("7m27s", 447.0 * SEC, SEC),
        ("7:27", 447.0 * SEC, SEC),
        ("1h2m3s", 3723.0 * SEC, SEC),
        ("1h2m3.5s", 3723.5 * SEC, SEC),
        ("1:2:3", 3723.0 * SEC, SEC),
        ("1:02:03", 3723.0 * SEC, SEC),
        ("6", 6.0 * SEC, SEC),
        ("6.5", 6.5 * SEC, SEC),
        ("6.5s", 6.5 * SEC, SEC),
        ("6.5m", 6.5 * MIN, MIN),
        ("6h5m", 365.0 * MIN, MIN),
        ("65m", 65.0 * MIN, MIN),
        ("90s", 90.0 * SEC, SEC),
        ("80m20s", 4820.0 * SEC, SEC),
        ("1h20s", 3620.0 * SEC, SEC),
    ];
    for (q, expected, scale) in cases {
        let c = apply(&format!("length={q} time"));
        assert_eq!(c.search_text().trim(), "time", "{q}");
        assert_eq!(c.search_terms.len(), 1, "{q}");
        assert_eq!(c.length.min, Some(expected - scale / 2.0), "{q}");
        assert_eq!(c.length.max, Some(expected + scale / 2.0), "{q}");
    }
}

#[test]
fn invalid_length_queries() {
    for q in ["7.5m27s", "7m27", "7m7m7m", "7m70s", "5s6m", "0:", ":0", "0:3:", "3:15.5"] {
        let c = apply(&format!("length={q} time"));
        assert!(!c.length.has_filter(), "{q}");
    }
}

#[test]
fn divisor_queries() {
    let c = apply("that's a time signature alright! divisor:12");
    assert_eq!(c.search_text().trim(), "that's a time signature alright!");
    assert_eq!(c.search_terms.len(), 5);
    assert_eq!((c.beat_divisor.min, c.beat_divisor.max), (Some(12), Some(12)));
    assert!(c.beat_divisor.is_lower_inclusive && c.beat_divisor.is_upper_inclusive);
}

#[test]
fn status_queries() {
    let has = |c: &FilterCriteria, s: OnlineStatus| c.online_status.values.contains(&s);

    let c = apply("status=r");
    assert!(!c.online_status.values.is_empty() && has(&c, OnlineStatus::Ranked));

    let c = apply("I want the pp status=ranked");
    assert_eq!(c.search_text().trim(), "I want the pp");
    assert_eq!(c.search_terms.len(), 4);
    assert!(has(&c, OnlineStatus::Ranked));

    // two equalities intersect to nothing
    assert!(apply("status=ranked status=loved").online_status.values.is_empty());

    let c = apply("status!=r");
    assert!(!c.online_status.values.is_empty() && !has(&c, OnlineStatus::Ranked));

    let c = apply("status=ranked,loved");
    assert!(has(&c, OnlineStatus::Ranked) && has(&c, OnlineStatus::Loved));

    let c = apply("status>=r");
    assert_eq!(c.online_status.values.len(), 4);
    for s in [OnlineStatus::Ranked, OnlineStatus::Approved, OnlineStatus::Qualified, OnlineStatus::Loved] {
        assert!(has(&c, s));
    }

    // an ordered comparison with several values is refused: the set stays whole
    assert_eq!(apply("status>=r,l").online_status.values.len(), OnlineStatus::ALL.len());

    let c = apply("status>r status<l");
    assert_eq!(c.online_status.values.len(), 2);
    assert!(has(&c, OnlineStatus::Approved) && has(&c, OnlineStatus::Qualified));

    let c = apply("status>r status=loved");
    assert!(!c.online_status.values.is_empty() && has(&c, OnlineStatus::Loved));
}

#[test]
fn creator_title_artist_source_queries() {
    for kw in ["creator", "author", "mapper"] {
        let c = apply(&format!("beatmap specifically by {kw}=my_fav"));
        assert_eq!(c.search_text().trim(), "beatmap specifically by");
        assert_eq!(c.search_terms.len(), 3);
        assert_eq!(c.creator.search_term(), "my_fav");
    }
    let c = apply("find me songs with title=\"a certain title\" please");
    assert_eq!(c.search_text().trim(), "find me songs with  please");
    assert_eq!(c.search_terms.len(), 5);
    assert_eq!((c.title.search_term(), c.title.match_mode()), ("a certain title", MatchMode::IsolatedPhrase));

    let c = apply("find me songs by artist=singer please");
    assert_eq!(c.search_text().trim(), "find me songs by  please");
    assert_eq!(c.search_terms.len(), 5);
    assert_eq!((c.artist.search_term(), c.artist.match_mode()), ("singer", MatchMode::Substring));

    let c = apply("really like artist=\"name with space\" yes");
    assert_eq!(c.search_text().trim(), "really like  yes");
    assert_eq!(c.search_terms.len(), 3);
    assert_eq!((c.artist.search_term(), c.artist.match_mode()), ("name with space", MatchMode::IsolatedPhrase));

    let c = apply("artist=\"The Only One\"!");
    assert!(c.search_text().trim().is_empty());
    assert_eq!(c.search_terms.len(), 0);
    assert_eq!((c.artist.search_term(), c.artist.match_mode()), ("The Only One", MatchMode::FullPhrase));

    let c = apply("weird artist=double\"quote");
    assert_eq!(c.search_text().trim(), "weird");
    assert_eq!(c.search_terms.len(), 1);
    assert_eq!(c.artist.search_term(), "double\"quote");

    assert_eq!(apply("artist=><something").artist.search_term(), "><something");

    let c = apply("find me songs with source=\"unit tests\" please");
    assert_eq!(c.search_text().trim(), "find me songs with  please");
    assert_eq!(c.search_terms.len(), 5);
    assert_eq!((c.source.search_term(), c.source.match_mode()), ("unit tests", MatchMode::IsolatedPhrase));
}

#[test]
fn unrecognised_and_invalid_keywords_stay_in_the_text() {
    assert_eq!(apply("unrecognised=keyword").search_text(), "unrecognised=keyword");
    for q in ["cs=nope", "bpm>=bad", "divisor<nah", "status=noidea"] {
        assert_eq!(apply(q).search_text(), q);
    }
}

#[test]
fn multiple_text_filters() {
    let c = apply("tag=\"simple\" tag=\"clean\"!");
    assert_eq!(c.user_tags.len(), 2);
    assert_eq!((c.user_tags[0].search_term(), c.user_tags[0].match_mode()), ("simple", MatchMode::IsolatedPhrase));
    assert_eq!((c.user_tags[1].search_term(), c.user_tags[1].match_mode()), ("clean", MatchMode::FullPhrase));
}

#[test]
fn valid_date_queries() {
    for q in ["600", "0.5s", "120m", "48h120s", "10y24M", "10y60d120s", "0y0M2d", "1y1M2d"] {
        assert!(apply(&format!("lastplayed<{q} time")).last_played.has_filter(), "{q}");
    }
}

#[test]
fn invalid_date_queries() {
    for q in [".5s", "7m27", "7m7m7m", "5s6m", "7d7y", "0:3:6", "0:3:", "\"three days\"", "0.1y0.1M2d", "0.99y0.99M2d", ""] {
        assert!(!apply(&format!("played<{q} time")).last_played.has_filter(), "{q}");
    }
}

#[test]
fn date_ago_directions() {
    let day = 86_400_000i64;
    let tol = 5_000;

    let c = apply("lastplayed>50");
    assert!(c.last_played.min.is_none());
    assert!((c.last_played.max.unwrap() - (now() - 50 * day)).abs() < tol);

    let c = apply("lastplayed<50");
    assert!(c.last_played.max.is_none());
    assert!((c.last_played.min.unwrap() - (now() - 50 * day)).abs() < tol);

    // `AddMonths(-3)` and `AddMonths(-6).AddYears(-1)`, from the same instant
    let c = apply("lastplayed>3M lastplayed<1y6M");
    let n = now();
    let expect_max = super::query_dates::add_months(n, -3).unwrap();
    let expect_min = super::query_dates::add_years(super::query_dates::add_months(n, -6).unwrap(), -1).unwrap();
    assert!((c.last_played.max.unwrap() - expect_max).abs() < tol);
    assert!((c.last_played.min.unwrap() - expect_min).abs() < tol);

    // an equality on an "ago" value is not supported
    assert!(!apply("lastplayed=50").last_played.has_filter());

    let c = apply("lastplayed<10000y");
    assert!(c.last_played.has_filter());
    assert_eq!(c.last_played.min, Some(DATE_MIN + 1));
}

#[test]
fn ranked_date_queries() {
    let d = |y, m, dd| date_only(y, m, dd).unwrap();
    let cases: [(&str, i64, bool); 24] = [
        ("ranked<2012", d(2012, 1, 1), true),
        ("ranked<2012.03", d(2012, 3, 1), true),
        ("ranked<2012/03/05", d(2012, 3, 5), true),
        ("ranked<2012-3-5", d(2012, 3, 5), true),
        ("ranked<=2012", d(2013, 1, 1), true),
        ("ranked<=2012.03", d(2012, 4, 1), true),
        ("ranked<=2012/03/05", d(2012, 3, 6), true),
        ("ranked<=2012-3-5", d(2012, 3, 6), true),
        ("ranked>2012", d(2013, 1, 1), false),
        ("ranked>2012.03", d(2012, 4, 1), false),
        ("ranked>2012/03/05", d(2012, 3, 6), false),
        ("ranked>2012-3-5", d(2012, 3, 6), false),
        ("ranked>=2012", d(2012, 1, 1), false),
        ("ranked>=2012.03", d(2012, 3, 1), false),
        ("ranked>=2012/03/05", d(2012, 3, 5), false),
        ("ranked>=2012-3-5", d(2012, 3, 5), false),
        ("ranked=2012", d(2012, 1, 1), false),
        ("ranked=2012-03", d(2012, 3, 1), false),
        ("ranked=2012-03", d(2012, 4, 1), true),
        ("ranked=2012-03-05", d(2012, 3, 5), false),
        ("ranked=2012-03-05", d(2012, 3, 6), true),
        ("ranked=2012", d(2013, 1, 1), true),
        ("ranked<=2012-03", d(2012, 4, 1), true),
        ("ranked>2012-03", d(2012, 4, 1), false),
    ];
    for (q, expected, is_max) in cases {
        let c = apply(q);
        assert!(c.date_ranked.has_filter(), "{q}");
        assert_eq!(if is_max { c.date_ranked.max } else { c.date_ranked.min }, Some(expected), "{q}");
    }
    for q in ["ranked<0", "ranked=99999", "ranked>=2012-03-05-04"] {
        assert!(!apply(q).date_ranked.has_filter(), "{q}");
    }
}

#[test]
fn submitted_and_created_date_queries() {
    let cases = [
        ("<2012", true),
        ("<2012.03", true),
        ("<2012/03/05", true),
        ("<2012-3-5", true),
        ("<0", false),
        ("=99999", false),
        (">=2012-03-05-04", false),
        (">=2012/03.05-04", false),
    ];
    for kw in ["submitted", "created"] {
        for (rest, expected) in cases {
            assert_eq!(apply(&format!("{kw}{rest}")).date_submitted.has_filter(), expected, "{kw}{rest}");
        }
    }
}

#[test]
fn played_query() {
    let n = now();
    let cases = [
        ("0", DATE_MIN, true),
        ("0", n, false),
        ("false", DATE_MIN, true),
        ("false", n, false),
        ("no", DATE_MIN, true),
        ("no", n, false),
        ("1", DATE_MIN, false),
        ("1", n, true),
        ("true", DATE_MIN, false),
        ("true", n, true),
        ("yes", DATE_MIN, false),
        ("yes", n, true),
    ];
    for (q, reference, matched) in cases {
        let c = apply(&format!("played={q}"));
        assert!(c.last_played.has_filter(), "{q}");
        assert_eq!(c.last_played.is_in_range(reference), matched, "played={q} at {reference}");
    }
    // `!=` flips the answer
    assert!(apply("played!=yes").last_played.is_in_range(DATE_MIN));
    assert!(DATE_MAX > now());
}

#[test]
fn difficulty_search() {
    let infos = [
        ("Title1", "Diff1"),
        ("Title1", "Diff2"),
        ("My[Favourite]Song", "Expert"),
        ("Title", "My Favourite Diff"),
        ("Another One", "diff ]with [[ brackets]]]"),
        ("Diff in title", "a"),
        ("a", "Diff in diff"),
    ];
    let sets: Vec<SetInfo> = infos
        .iter()
        .enumerate()
        .map(|(i, (title, diff))| {
            let mut s = SetInfo::new(i as u64 + 1, *title, "", "");
            s.push(DifficultyInfo { name: (*diff).into(), ..Default::default() });
            s
        })
        .collect();
    let cases: [(&str, &[usize]); 19] = [
        ("[1]", &[0]),
        ("[1", &[0]),
        ("My[Favourite", &[2]),
        ("My[Favourite]", &[2]),
        ("My[Favourite]Song", &[2]),
        ("Favourite]", &[2]),
        ("[Diff", &[0, 1, 3, 4, 6]),
        ("[Diff]", &[0, 1, 3, 4, 6]),
        ("[Favourite]", &[3]),
        ("Title1 [Diff]", &[0, 1]),
        ("Title1[Diff]", &[]),
        ("[diff ]with]", &[4]),
        ("[diff ]with [[ brackets]]]]", &[4]),
        ("[Diff in title]", &[]),
        ("[Diff in diff]", &[6]),
        ("diff=Diff", &[0, 1, 3, 4, 6]),
        ("diff=Diff1", &[0]),
        ("diff=\"Diff\"", &[3, 4, 6]),
        ("diff=!\"Diff\"", &[]),
    ];
    let index = SearchIndex::new(&sets);
    for (q, expected) in cases {
        let c = apply(q);
        let visible: Vec<usize> = (0..sets.len()).filter(|&i| check_criteria_match(&index, &sets, i, 0, 0.0, &c, 0, false)).collect();
        assert_eq!(visible, expected, "{q}");
    }
}

#[test]
fn matching_the_new_keywords() {
    let mut a = SetInfo::new(1, "a", "", "");
    a.status = OnlineStatus::Ranked;
    a.dates = Some(Box::new(OnlineDates { ranked_ms: date_only(2012, 3, 5), ..Default::default() }));
    a.push(DifficultyInfo { name: "x".into(), rare: Some(Box::new(osu_core::Rare { beat_divisor: 12, ..Default::default() })), last_played_ms: Some(now()), md5: Some("AAA".into()), ..Default::default() });
    let mut b = SetInfo::new(2, "b", "", "");
    b.status = OnlineStatus::Loved;
    b.push(DifficultyInfo { name: "y".into(), rare: Some(Box::new(osu_core::Rare { beat_divisor: 4, ..Default::default() })), md5: Some("BBB".into()), ..Default::default() });
    let sets = vec![a, b];
    let index = SearchIndex::new(&sets);
    let hit = |q: &str| -> Vec<usize> {
        let c = apply(q);
        (0..2).filter(|&i| check_criteria_match(&index, &sets, i, 0, 0.0, &c, 0, false)).collect()
    };
    assert_eq!(hit("divisor=12"), [0]);
    assert_eq!(hit("divisor<12"), [1]);
    assert_eq!(hit("status=ranked"), [0]);
    assert_eq!(hit("status!=ranked"), [1]);
    assert_eq!(hit("played=yes"), [0]);
    assert_eq!(hit("played=no"), [1]);
    assert_eq!(hit("lastplayed<1"), [0]);
    // a set without a ranked date never matches a ranked filter
    assert_eq!(hit("ranked=2012"), [0]);
    assert_eq!(hit("ranked>2013"), Vec::<usize>::new());
    // the collection's hashes
    let mut c = apply("");
    c.collection_md5 = Some(std::rc::Rc::new(["BBB".to_string()].into_iter().collect()));
    assert!(!check_criteria_match(&index, &sets, 0, 0, 0.0, &c, 0, false));
    assert!(check_criteria_match(&index, &sets, 1, 0, 0.0, &c, 0, false));
}

/// lazer: BeatmapInfoExtensions.AllowGameplayWithRuleset (read in source; the oracle has no carousel target). With osu! as the ruleset,
/// `AllowConvertedBeatmaps` changes nothing: other-mode maps never convert into osu!, osu! maps always match.
#[test]
fn converted_beatmaps_setting_changes_nothing_for_osu() {
    use super::filter::allow_gameplay_with_ruleset;
    for allow in [false, true] {
        assert!(allow_gameplay_with_ruleset(0, 0, allow));
        for other in 1..=3 {
            assert!(!allow_gameplay_with_ruleset(other, 0, allow), "mode {other} into osu! (allow {allow})");
        }
    }
    // the part of the rule this client never reaches: an osu! map is playable in another ruleset only with conversion on
    assert!(!allow_gameplay_with_ruleset(0, 1, false) && allow_gameplay_with_ruleset(0, 1, true));
    assert!(!allow_gameplay_with_ruleset(3, 1, true));

    let mut a = SetInfo::new(1, "a", "", "");
    a.push(DifficultyInfo { name: "std".into(), ..Default::default() });
    let mut b = SetInfo::new(2, "b", "", "");
    b.push(DifficultyInfo { name: "taiko".into(), rare: Some(Box::new(osu_core::Rare { ruleset: 1, ..Default::default() })), ..Default::default() });
    let sets = vec![a, b];
    let index = SearchIndex::new(&sets);
    for allow in [false, true] {
        let mut c = apply("");
        c.allow_converted_beatmaps = allow;
        let visible: Vec<usize> = (0..2).filter(|&i| check_criteria_match(&index, &sets, i, 0, 0.0, &c, 0, false)).collect();
        assert_eq!(visible, [0], "allow {allow}");
    }
}
