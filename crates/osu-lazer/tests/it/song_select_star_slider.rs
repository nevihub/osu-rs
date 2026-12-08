//! The star difficulty range slider of `FilterControl`: click-to-value mapping (accounting for `SliderContainer`'s -10px left padding / nub overlap)
//! and persisting/restoring `DisplayStarsMinimum` / `DisplayStarsMaximum`.
//!
//! lazer: osu.Game/Screens/Select/FilterControl.DifficultyRangeSlider.cs, osu.Game/Graphics/UserInterface/ShearedRangeSlider.cs,
//! osu-framework/osu.Framework/Graphics/UserInterface/SliderBar.cs (`handleMouseInput`).

use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use osu_lazer::song_select::host::{HostEvent, SongSelectHost};
use osu_ui::{v2, MouseButton, NodeId, Tree};
use std::path::PathBuf;

const NUB_WIDTH: f32 = 30.0 * 1.16;

fn sets() -> Vec<SetInfo> {
    [("Easy", 1.8), ("Normal", 3.5), ("Hard", 5.2), ("Insane", 6.8), ("Expert", 8.4)]
        .iter()
        .enumerate()
        .map(|(i, (name, stars))| {
            let mut s = SetInfo::new(i as u64 + 1, &format!("Song {name}"), "Artist", "Mapper");
            s.difficulties.push(DifficultyInfo { name: (*name).into(), star_rating: *stars, md5: format!("md5-{i}"), ..Default::default() });
            s
        })
        .collect()
}

fn host() -> Option<SongSelectHost> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(SongSelectHost::new(osu_lazer::results::slice::load_results_fonts(&assets), &assets, [1366.0, 768.0], sets()))
}

fn run(h: &mut SongSelectHost, t: &mut f64, ms: f64) -> Vec<HostEvent> {
    let mut events = Vec::new();
    let until = *t + ms;
    while *t < until {
        events.extend(h.frame(*t));
        *t += 4.0;
    }
    events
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

fn click_at(h: &mut SongSelectHost, t: &mut f64, x: f32, y: f32) -> Vec<HostEvent> {
    h.mouse_move(x, y);
    let mut out = run(h, t, 40.0);
    h.mouse_button(MouseButton::Left, true);
    out.extend(run(h, t, 40.0));
    h.mouse_button(MouseButton::Left, false);
    out.extend(run(h, t, 40.0));
    out
}

#[test]
fn star_range_slider_clicks_map_to_lazer_values() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);

    let slider = find(&h.tree, h.screen.filter.root, "DifficultyRangeSlider")[0];
    let bounds = find(&h.tree, slider, "DifficultyBoundSliderBar");
    assert_eq!(bounds.len(), 2, "upper and lower DifficultyBoundSliderBar");
    // In range_slider, upper is added before lower.
    let upper_bar = bounds[0];
    let lower_bar = bounds[1];

    let range_padding = NUB_WIDTH / 2.0;
    let bar_size = h.tree.draw_size(lower_bar);
    let usable = bar_size.x - NUB_WIDTH;
    assert!(usable > 100.0, "slider bar has positive usable width: {usable}");

    // Click at 30% of lower bar's usable width: lazer gives 0.3 * 10.0 = 3.0.
    // With the old 10px overlap bug, this would have been ~2.8 instead of 3.0.
    let p_lower_30 = h.tree.to_screen_space(lower_bar, v2(range_padding + 0.3 * usable, bar_size.y / 2.0));
    let events = click_at(&mut h, &mut t, p_lower_30.x, p_lower_30.y);
    assert_eq!(h.screen.filter.star_bounds(), (3.0, 10.1));
    assert!(events.iter().any(|e| matches!(e, HostEvent::StarBoundsChanged(min, max) if (*min - 3.0).abs() < 1e-9 && (*max - 10.1).abs() < 1e-9)));

    // Click at 50% of lower bar's usable width: lazer gives 0.5 * 10.0 = 5.0.
    let p_lower_50 = h.tree.to_screen_space(lower_bar, v2(range_padding + 0.5 * usable, bar_size.y / 2.0));
    let _ = click_at(&mut h, &mut t, p_lower_50.x, p_lower_50.y);
    assert_eq!(h.screen.filter.star_bounds(), (5.0, 10.1));

    // Click at 80% of upper bar's usable width (past the halfway point between 5.0 and 10.1):
    // lazer gives (0.8 * 10.1 * 10.0).round() / 10.0 = 8.1.
    let p_upper_80 = h.tree.to_screen_space(upper_bar, v2(range_padding + 0.8 * usable, bar_size.y / 2.0));
    let events = click_at(&mut h, &mut t, p_upper_80.x, p_upper_80.y);
    assert_eq!(h.screen.filter.star_bounds(), (5.0, 8.1));
    assert!(events.iter().any(|e| matches!(e, HostEvent::StarBoundsChanged(min, max) if (*min - 5.0).abs() < 1e-9 && (*max - 8.1).abs() < 1e-9)));
}

#[test]
fn star_bounds_restore_and_filter_on_reopen() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);
    assert_eq!(h.screen.model.displayable_items(), 5, "all 5 maps visible before star filter");

    let slider = find(&h.tree, h.screen.filter.root, "DifficultyRangeSlider")[0];
    let bounds = find(&h.tree, slider, "DifficultyBoundSliderBar");
    let upper_bar = bounds[0];
    let lower_bar = bounds[1];
    let range_padding = NUB_WIDTH / 2.0;
    let bar_size = h.tree.draw_size(lower_bar);
    let usable = bar_size.x - NUB_WIDTH;

    let p_lo = h.tree.to_screen_space(lower_bar, v2(range_padding + 0.3 * usable, bar_size.y / 2.0));
    let _ = click_at(&mut h, &mut t, p_lo.x, p_lo.y);
    let p_hi = h.tree.to_screen_space(upper_bar, v2(range_padding + 0.7 * usable, bar_size.y / 2.0));
    let events = click_at(&mut h, &mut t, p_hi.x, p_hi.y);
    let saved = events.into_iter().rev().find_map(|e| match e {
        HostEvent::StarBoundsChanged(min, max) => Some((min, max)),
        _ => None,
    });
    assert_eq!(saved, Some((3.0, 7.1)));

    // Simulate a restart: fresh host, restore saved star bounds.
    let Some(mut h2) = host() else { return };
    let (min, max) = saved.unwrap();
    h2.set_star_bounds(min, max);
    let mut t2 = 0.0;
    run(&mut h2, &mut t2, 1500.0);
    assert_eq!(h2.screen.filter.star_bounds(), (3.0, 7.1));
    // Maps with stars in [3.0, 7.1]: Normal (3.5), Hard (5.2), Insane (6.8) -> 3 maps.
    assert_eq!(h2.screen.model.displayable_items(), 3, "restored star bounds filter to 3 maps");
}
