//! Unit tests of the carousel drawables' maths and a headless run of the slice.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));


use super::panel::flash_interval;
use super::synthetic::synthetic_library;
use super::view::{damp_continuously, offset_x};

#[test]
fn offset_is_smallest_at_the_centre_and_grows_outwards() {
    // lazer: Carousel.offsetX: dist 0 is the centre of the carousel
    let half = 300.0;
    assert_eq!(offset_x(0.0, half), 0.0);
    assert!(offset_x(1.0, half) > offset_x(0.0, half));
    // the circle is clamped where the discriminant would turn negative
    assert_eq!(offset_x(10.0, half), 3.0 * half);
}

#[test]
fn damping_halves_the_distance_every_half_time() {
    let v = damp_continuously(0.0, 100.0, 50.0, 50.0);
    assert!((v - 50.0).abs() < 1e-9, "{v}");
    let v = damp_continuously(0.0, 100.0, 50.0, 100.0);
    assert!((v - 75.0).abs() < 1e-9, "{v}");
}

#[test]
fn flash_interval_follows_the_prime_factors_of_the_bar() {
    // lazer: PulsatingBox.getFlashInterval, 4/4: layer 0 flashes every beat, 1 every 2nd, 2 every 4th, then doubles
    let v: Vec<i64> = (0..4).map(|d| flash_interval(d, 4)).collect();
    assert_eq!(v, vec![1, 2, 4, 8]);
    // 3/4: every beat, every 3rd, then 2 once the factors are used up
    let v: Vec<i64> = (0..3).map(|d| flash_interval(d, 3)).collect();
    assert_eq!(v, vec![1, 3, 6]);
}

/// The slice builds panels for the display range, moves them with the scroll and drops the expired ones (needs `.assets/lazer` for the fonts).
#[test]
fn slice_shows_panels_around_the_selection() {
    use super::slice::{SliceConfig, SongSelectSlice};
    let assets = crate::manifest_dir().join("../../.assets/lazer");
    if !assets.exists() {
        skipped!("{} is missing", assets.display());
        return;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: Vec::new(), assets, sets: synthetic_library(200, 3), select: Some((100, 0)), script: serde_json::Value::Null };
    let mut s = SongSelectSlice::new(cfg);
    for i in 0..250 {
        s.step(i as f64 * 4.0);
    }
    let n = s.screen.view.panel_count();
    assert!((8..=40).contains(&n), "panels alive: {n}");
    // scrolling replaces the panels without leaking the old ones
    for i in 250..600 {
        if i % 10 == 0 {
            s.screen.model.on_scroll(-1.0);
        }
        s.step(i as f64 * 4.0);
    }
    let m = s.screen.view.panel_count();
    assert!((8..=40).contains(&m), "panels alive after scrolling: {m}");
}

/// A slice of 200 synthetic sets run for a second, or `None` without `.assets/lazer` (the fonts).
fn settled_slice() -> Option<super::slice::SongSelectSlice> {
    use super::slice::{SliceConfig, SongSelectSlice};
    let assets = crate::manifest_dir().join("../../.assets/lazer");
    if !assets.exists() {
        skipped!("{} is missing", assets.display());
        return None;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: Vec::new(), assets, sets: synthetic_library(200, 3), select: Some((100, 0)), script: serde_json::Value::Null };
    let mut s = SongSelectSlice::new(cfg);
    for i in 0..250 {
        s.step(i as f64 * 4.0);
    }
    Some(s)
}

/// lazer: SongSelect.SELECTION_DEBOUNCE: the global beatmap follows the carousel's selection 150 ms after the last request (twice that with a key held).
#[test]
fn selection_waits_for_the_debounce() {
    use super::carousel::Action;
    use super::screen::ScreenEvent;
    for (held, expect) in [(false, 150.0), (true, 300.0)] {
        let Some(mut s) = settled_slice() else { return };
        s.screen.model.on_action(Action::SelectNext);
        let mut waited = 0.0;
        let mut changed = None;
        while waited < 600.0 {
            let events = s.screen.update(&mut s.tree, 4.0, held);
            s.tree.update();
            waited += 4.0;
            if events.iter().any(|e| matches!(e, ScreenEvent::BeatmapChanged(_))) {
                changed = Some(waited);
                break;
            }
        }
        let at = changed.expect("the selection never reached the global beatmap");
        assert!((expect - 4.0..=expect + 8.0).contains(&at), "held {held}: changed after {at} ms, expected about {expect}");
    }
}

/// lazer: SongSelect.criteriaChanged: the first filter applies at once, later ones after `filter_delay` (250 ms).
#[test]
fn typing_filters_after_the_delay() {
    let Some(mut s) = settled_slice() else { return };
    let all = s.screen.model.matched_beatmaps;
    assert!(all > 0);
    s.screen.type_text(&mut s.tree, "zzzzqqqq");
    let mut ms = 0.0;
    let mut applied = None;
    while ms < 1000.0 {
        s.screen.update(&mut s.tree, 4.0, false);
        s.tree.update();
        ms += 4.0;
        if s.screen.model.matched_beatmaps != all {
            applied = Some(ms);
            break;
        }
    }
    let at = applied.expect("the filter never applied");
    assert!((246.0..=262.0).contains(&at), "filter applied after {at} ms");
    assert_eq!(s.screen.model.matched_beatmaps, 0);
    // Esc clears the text first (consumed), then leaves
    assert!(s.screen.key(&mut s.tree, super::screen::ScreenKey::Escape));
    assert!(s.screen.filter.search_text().is_empty());
    let events = s.screen.update(&mut s.tree, 4.0, false);
    assert!(!events.contains(&super::screen::ScreenEvent::Exit));
    s.screen.key(&mut s.tree, super::screen::ScreenKey::Escape);
    let events = s.screen.update(&mut s.tree, 4.0, false);
    assert!(events.contains(&super::screen::ScreenEvent::Exit));
}

/// F1 mods, F3 options, Enter plays the (debounced) selection.
#[test]
fn function_keys_become_events() {
    use super::screen::{ScreenEvent, ScreenKey};
    let Some(mut s) = settled_slice() else { return };
    s.screen.set_global_beatmap(&mut s.tree, Some((100, 0)));
    s.screen.key(&mut s.tree, ScreenKey::F1);
    s.screen.key(&mut s.tree, ScreenKey::F3);
    s.screen.key(&mut s.tree, ScreenKey::Enter);
    let events = s.screen.update(&mut s.tree, 4.0, false);
    assert!(events.contains(&ScreenEvent::OpenMods));
    assert!(events.contains(&ScreenEvent::OpenOptions));
    assert!(events.contains(&ScreenEvent::Play(100, 0, false)), "{events:?}");
}

/// The shown star rating is the mod-adjusted one once it arrived, the stored one before and after; the order keeps the stored one.
#[test]
fn shown_stars_follow_the_cache_and_leave_the_stored_rating_alone() {
    let Some(mut s) = settled_slice() else { return };
    let on_show = s.screen.visible_beatmaps();
    assert!(!on_show.is_empty(), "the selected set's difficulties have panels");
    let (set, d) = on_show[0];
    let stored = s.screen.model.sets[set as usize].difficulties[d as usize].star_rating;
    assert_eq!(s.screen.model.shown_stars(set, d), stored, "a panel starts with BeatmapInfo.StarRating");
    s.screen.apply_shown_stars(&mut s.tree, &[(set, d, Some(stored + 2.0))]);
    assert_eq!(s.screen.model.shown_stars(set, d), stored + 2.0);
    assert_eq!(s.screen.model.sets[set as usize].difficulties[d as usize].star_rating, stored, "sorting and grouping keep the stored rating");
    s.step(2000.0);
    s.screen.apply_shown_stars(&mut s.tree, &[(set, d, None)]);
    assert_eq!(s.screen.model.shown_stars(set, d), stored, "back to the stored rating");
}

/// Three sets for the original-language preference: one with distinct originals, one with none (empty strings), one with only an original artist.
fn unicode_sets() -> Vec<super::data::SetInfo> {
    use super::data::{DifficultyInfo, SetInfo};
    let diff = || DifficultyInfo { name: "Hard".into(), star_rating: 3.0, ..DifficultyInfo::default() };
    let mut a = SetInfo::new(1, "RomTitleAAA", "RomArtistAAA", "mapperA");
    a.title_unicode = "元のタイトルAAA".into();
    a.artist_unicode = "元のアーティストAAA".into();
    a.difficulties = vec![diff()];
    let mut b = SetInfo::new(2, "PlainTitleBBB", "PlainArtistBBB", "mapperB");
    b.title_unicode = String::new();
    b.artist_unicode = String::new();
    b.difficulties = vec![diff()];
    let mut c = SetInfo::new(3, "RomTitleCCC", "RomArtistCCC", "mapperC");
    c.title_unicode = String::new();
    c.artist_unicode = "元のアーティストCCC".into();
    c.difficulties = vec![diff()];
    vec![a, b, c]
}

/// Every text the screen's tree shows right now.
fn shown_texts(s: &super::slice::SongSelectSlice) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![s.screen.root];
    while let Some(n) = stack.pop() {
        let node = s.tree.node(n);
        if let Some(t) = &node.text
            && !t.text.is_empty()
        {
            out.push(t.text.clone());
        }
        stack.extend(node.children.iter().copied());
    }
    out
}

/// A slice on `unicode_sets` with set A's first difficulty as the global beatmap; `standalone` sorts by difficulty (standalone panels).
fn unicode_slice(standalone: bool) -> Option<super::slice::SongSelectSlice> {
    use super::criteria::SortMode;
    use super::slice::{SliceConfig, SongSelectSlice};
    let assets = crate::manifest_dir().join("../../.assets/lazer");
    if !assets.exists() {
        skipped!("{} is missing", assets.display());
        return None;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: Vec::new(), assets, sets: unicode_sets(), select: Some((0, 0)), script: serde_json::Value::Null };
    let mut s = SongSelectSlice::new(cfg);
    if standalone {
        s.screen.filter.set_sort(&mut s.tree, SortMode::Difficulty);
        let mut criteria = s.screen.filter.create_criteria();
        criteria.sort = SortMode::Difficulty;
        s.screen.model.filter(criteria);
    }
    s.screen.set_global_beatmap(&mut s.tree, Some((0, 0)));
    Some(s)
}

fn run_slice(s: &mut super::slice::SongSelectSlice, t: &mut f64, frames: u32) {
    for _ in 0..frames {
        s.step(*t);
        *t += 4.0;
    }
}

/// lazer: `RomanisableString(TitleUnicode, Title)` in `PanelBeatmapSet`/`BeatmapTitleWedge`, shown by `LocalisationParameters.PreferOriginalScript`:
/// toggling `FrameworkSetting.ShowUnicode` re-shows the panels on show and the wedge on the other side, per field, with missing
/// originals falling back; the selection and the scroll do not move.
#[test]
fn prefer_original_language_switches_set_panels_and_the_wedge_both_ways() {
    let Some(mut s) = unicode_slice(false) else { return };
    let mut t = 0.0;
    run_slice(&mut s, &mut t, 250);
    let texts = shown_texts(&s);
    assert!(texts.contains(&"RomTitleAAA".to_string()), "romanised title shown first: {texts:?}");
    assert!(texts.contains(&"RomArtistAAA".to_string()));
    assert!(!texts.contains(&"元のタイトルAAA".to_string()), "original hidden first");
    assert!(!texts.contains(&"元のアーティストAAA".to_string()));

    let (selected, item, scroll) = (s.screen.selected, s.screen.model.current_selection_item(), s.screen.model.scroll.current);
    s.screen.set_prefer_unicode(&mut s.tree, true);
    assert!(s.screen.prefer_unicode());
    assert_eq!(s.screen.selected, selected, "selection preserved");
    assert_eq!(s.screen.model.current_selection_item(), item);
    assert_eq!(s.screen.model.scroll.current, scroll, "scroll preserved");
    run_slice(&mut s, &mut t, 60);
    let texts = shown_texts(&s);
    assert!(texts.contains(&"元のタイトルAAA".to_string()), "original title after toggling on: {texts:?}");
    assert!(texts.contains(&"元のアーティストAAA".to_string()));
    assert!(!texts.contains(&"RomTitleAAA".to_string()), "no stale romanised title");
    assert!(!texts.contains(&"RomArtistAAA".to_string()), "no stale romanised artist");

    // a set with no originals falls back to the ordinary fields while the preference is on
    s.screen.set_global_beatmap(&mut s.tree, Some((1, 0)));
    run_slice(&mut s, &mut t, 60);
    let texts = shown_texts(&s);
    assert!(texts.contains(&"PlainTitleBBB".to_string()), "fallback title: {texts:?}");
    assert!(texts.contains(&"PlainArtistBBB".to_string()), "fallback artist");

    // per field: set C has only an original artist
    s.screen.set_global_beatmap(&mut s.tree, Some((2, 0)));
    run_slice(&mut s, &mut t, 60);
    let texts = shown_texts(&s);
    assert!(texts.contains(&"RomTitleCCC".to_string()), "title falls back: {texts:?}");
    assert!(texts.contains(&"元のアーティストCCC".to_string()), "artist prefers the original");
    assert!(!texts.contains(&"RomArtistCCC".to_string()));

    // and back off: the romanised sides return
    s.screen.set_prefer_unicode(&mut s.tree, false);
    assert!(!s.screen.prefer_unicode());
    s.screen.set_global_beatmap(&mut s.tree, Some((0, 0)));
    run_slice(&mut s, &mut t, 60);
    let texts = shown_texts(&s);
    assert!(texts.contains(&"RomTitleAAA".to_string()), "romanised title back: {texts:?}");
    assert!(texts.contains(&"RomArtistAAA".to_string()));
    assert!(!texts.contains(&"元のタイトルAAA".to_string()), "no stale original title");
    assert!(!texts.contains(&"元のアーティストAAA".to_string()));
}

/// lazer: `PanelBeatmapStandalone`'s `RomanisableString`s. The wedge is parked on the plain set B, so set A's texts below can only come from its standalone panel.
#[test]
fn prefer_original_language_switches_standalone_panels_both_ways() {
    let Some(mut s) = unicode_slice(true) else { return };
    s.screen.set_global_beatmap(&mut s.tree, Some((1, 0)));
    let mut t = 0.0;
    run_slice(&mut s, &mut t, 250);
    let texts = shown_texts(&s);
    assert!(texts.contains(&"RomTitleAAA".to_string()), "standalone panel shows the romanised title: {texts:?}");
    assert!(!texts.contains(&"元のタイトルAAA".to_string()));

    s.screen.set_prefer_unicode(&mut s.tree, true);
    run_slice(&mut s, &mut t, 60);
    let texts = shown_texts(&s);
    assert!(texts.contains(&"元のタイトルAAA".to_string()), "standalone panel shows the original title: {texts:?}");
    assert!(texts.contains(&"元のアーティストAAA".to_string()));
    assert!(!texts.contains(&"RomTitleAAA".to_string()), "no stale romanised title on the panel");

    s.screen.set_prefer_unicode(&mut s.tree, false);
    run_slice(&mut s, &mut t, 60);
    let texts = shown_texts(&s);
    assert!(texts.contains(&"RomTitleAAA".to_string()), "romanised title back: {texts:?}");
    assert!(!texts.contains(&"元のタイトルAAA".to_string()), "no stale original title on the panel");
}

/// lazer: Panel.ReceivePositionalInputAt: a panel takes input only inside TopLevelContent (the part of its box left of it, `CORNER_RADIUS` wide, does not).
#[test]
fn panel_input_is_limited_to_its_visible_content() {
    let Some(s) = settled_slice() else { return };
    let mut stack = vec![s.screen.root];
    let mut checked = 0;
    while let Some(n) = stack.pop() {
        let node = s.tree.node(n);
        stack.extend(node.children.iter().copied());
        if node.type_name != Some("PanelBeatmapSet") || !node.is_present() {
            continue;
        }
        let top_level = node.children[0];
        let q = s.tree.screen_space_draw_quad(top_level);
        let mid = (q.tl.y + q.br.y) / 2.0;
        let root = s.tree.screen_space_draw_quad(n);
        // the box of the panel reaches left of the content
        assert!(root.tl.x < q.tl.x - 1.0, "root {} content {}", root.tl.x, q.tl.x);
        let outside = osu_ui::v2((root.tl.x + q.tl.x) / 2.0, mid);
        let inside = osu_ui::v2((q.tl.x + q.br.x) / 2.0, mid);
        assert!(!s.tree.receive_positional_input_at(n, outside), "left of the content must not hit");
        assert!(s.tree.receive_positional_input_at(n, inside));
        checked += 1;
    }
    assert!(checked > 0, "no set panel on screen");
}
