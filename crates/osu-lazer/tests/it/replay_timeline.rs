//! Replay timeline marks (osu-rs practice tool), hand-worked values.
//!
//! The bar: 1000 ms to 11000 ms (10000 ms long), 500 px wide, 40 px tall. The fraction of a time
//! is `(t - 1000) / 10000`, so 3500 ms is at 0.25 * 500 = 125 px, the ends at 0 and 500 px.

use osu_lazer::replay_timeline::{fraction, graph_polygon, seek_time_at_x, time_at_x, x_at, ReplayTimeline, ReplayTimelineData, TimelineKind, GRAPH_COLOUR};
use osu_ui::{v2, Axes, Color4, Kind, Tree};

const START: f64 = 1000.0;
const END: f64 = 11000.0;
const W: f32 = 500.0;
const H: f32 = 40.0;

fn data() -> ReplayTimelineData {
    ReplayTimelineData {
        events: vec![
            (500.0, TimelineKind::Miss),          // before the bar: left out
            (1000.0, TimelineKind::Miss),         // bar start: x 0
            (3500.0, TimelineKind::SliderBreak),  // x 125
            (6000.0, TimelineKind::Meh),          // x 250
            (11000.0, TimelineKind::Ok),          // bar end: x 500
            (11500.0, TimelineKind::Ok),          // after the bar: left out
        ],
        // (1000, 0.25) -> (0, 30); (6000, 1) -> (250, 0); (11000, 0.5) -> (500, 20)
        graph: vec![(1000.0, 0.25), (6000.0, 1.0), (11000.0, 0.5)],
    }
}

#[test]
fn time_maps_to_x_and_back_like_the_lazer_bars() {
    assert_eq!(fraction(3500.0, START, END), Some(0.25));
    assert_eq!(x_at(1000.0, START, END, W), Some(0.0));
    assert_eq!(x_at(3500.0, START, END, W), Some(125.0));
    assert_eq!(x_at(11000.0, START, END, W), Some(500.0));
    assert_eq!(x_at(999.0, START, END, W), None, "before the bar has no place on it");
    assert_eq!(x_at(11001.0, START, END, W), None, "after the bar has no place on it");
    assert_eq!(x_at(3500.0, END, START, W), None, "an empty (backwards) bar maps nothing");
    assert_eq!(time_at_x(125.0, W, START, END), Some(3500.0));
    assert_eq!(time_at_x(0.0, W, START, END), Some(START));
    assert_eq!(time_at_x(500.0, W, START, END), Some(END));
    assert_eq!(time_at_x(600.0, W, START, END), Some(END), "past the end clamps to the end");
    assert_eq!(time_at_x(10.0, 0.0, START, END), None, "a bar with no width seeks nowhere");
}

#[test]
fn a_click_snaps_to_a_nearby_tick() {
    let events = data().events;
    // the tick at 3500 ms sits at x 125; clicks within 6 px of it seek to its own time
    assert_eq!(seek_time_at_x(125.0, W, START, END, &events), Some(3500.0));
    assert_eq!(seek_time_at_x(130.0, W, START, END, &events), Some(3500.0));
    // further away the bar's own mapping applies: x 200 -> 1000 + 0.4 * 10000 = 5000
    assert_eq!(seek_time_at_x(200.0, W, START, END, &events), Some(5000.0));
}

#[test]
fn kinds_get_their_colours() {
    // bytes / 255: Miss #ed1121, SliderBreak #ff7f00 (orange), Meh #ffcc22, Ok #88b300
    let bytes = |k: TimelineKind| {
        let c = k.colour();
        [(c.r * 255.0).round(), (c.g * 255.0).round(), (c.b * 255.0).round(), (c.a * 255.0).round()]
    };
    assert_eq!(bytes(TimelineKind::Miss), [237.0, 17.0, 33.0, 255.0]);
    assert_eq!(bytes(TimelineKind::SliderBreak), [255.0, 127.0, 0.0, 255.0]);
    assert_eq!(bytes(TimelineKind::Meh), [255.0, 204.0, 34.0, 255.0]);
    assert_eq!(bytes(TimelineKind::Ok), [136.0, 179.0, 0.0, 255.0]);
}

#[test]
fn three_graph_points_give_this_polygon() {
    // by hand (bar above, height 40): y = 40 * (1 - value)
    //   (1000, 0.25) -> x 0,   y 30
    //   (6000, 1.00) -> x 250, y 0
    //   (11000, 0.5) -> x 500, y 20
    // then the bottom corners (500, 40) and (0, 40) to close the filled polygon.
    let poly = graph_polygon(&data().graph, START, END, W, H);
    let got: Vec<(f32, f32)> = poly.iter().map(|p| (p.x, p.y)).collect();
    assert_eq!(got, vec![(0.0, 30.0), (250.0, 0.0), (500.0, 20.0), (500.0, 40.0), (0.0, 40.0)]);
    assert!(graph_polygon(&[], START, END, W, H).is_empty());
    assert!(graph_polygon(&[(500.0, 1.0)], START, END, W, H).is_empty(), "a point before the bar is out");
}

/// Builds the marks on a 500x40 bar at the origin and lays them out.
fn built() -> (Tree, ReplayTimeline) {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(W, H));
    let bar = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(bar, Axes::BOTH);
    let mut tl = ReplayTimeline::add(&mut tree, bar, &data(), START, END, 0.0, None).expect("marks on the bar");
    tree.update();
    tl.layout(&mut tree);
    (tree, tl)
}

#[test]
fn ticks_sit_at_their_times_with_their_colours() {
    let (tree, tl) = built();
    let ticks: Vec<(f64, TimelineKind, f32, Color4)> = tl
        .tick_nodes()
        .iter()
        .map(|&(t, k, n)| (t, k, tree.node(n).position.x, tree.node(n).colour.tl.0))
        .collect();
    // the two events outside the bar (500, 11500) are left out; the rest sit at 0, 125, 250, 500
    assert_eq!(
        ticks,
        vec![
            (1000.0, TimelineKind::Miss, 0.0, TimelineKind::Miss.colour()),
            (3500.0, TimelineKind::SliderBreak, 125.0, TimelineKind::SliderBreak.colour()),
            (6000.0, TimelineKind::Meh, 250.0, TimelineKind::Meh.colour()),
            (11000.0, TimelineKind::Ok, 500.0, TimelineKind::Ok.colour()),
        ]
    );
    for &(_, _, n) in tl.tick_nodes() {
        assert_eq!(tree.node(n).size, v2(2.0, H), "a tick fills the bar's height");
    }
}

#[test]
fn the_graph_is_the_polygon_filled_to_the_bottom() {
    let (tree, tl) = built();
    let gn = tl.graph_node().expect("a graph node");
    let quads = &tree.node(gn).quads;
    // one trapezoid per pair of top vertices, from the hand polygon in `three_graph_points...`:
    // (0,30)-(250,0) and (250,0)-(500,20), each filled down to y 40.
    type QuadCorners = ([f32; 2], [f32; 2], [f32; 2], [f32; 2]);
    let corners = |q: &osu_render::UiQuad| (q.quad.tl, q.quad.tr, q.quad.bl, q.quad.br);
    let got: Vec<QuadCorners> = quads.iter().map(corners).collect();
    assert_eq!(
        got,
        vec![
            ([0.0, 30.0], [250.0, 0.0], [0.0, 40.0], [250.0, 40.0]),
            ([250.0, 0.0], [500.0, 20.0], [250.0, 40.0], [500.0, 40.0]),
        ]
    );
    assert_eq!(quads[0].colour.tl, GRAPH_COLOUR.to_array());
    assert_eq!(quads[0].colour.tl[3], 0.35, "the graph behind the ticks is muted (alpha 0.35)");
}

#[test]
fn a_click_on_a_tick_seeks_to_its_time() {
    let (tree, tl) = built();
    assert_eq!(tl.seek_time_at(&tree, v2(125.0, 20.0)), Some(3500.0), "on the slider-break tick");
    assert_eq!(tl.seek_time_at(&tree, v2(200.0, 20.0)), Some(5000.0), "on the bar between ticks");
    assert_eq!(tl.seek_time_at(&tree, v2(600.0, 20.0)), None, "past the bar's end");
    assert_eq!(tl.seek_time_at(&tree, v2(200.0, 50.0)), None, "below the bar");
}

#[test]
fn no_data_builds_no_nodes() {
    // the setting off (or an unanalysable replay) reaches here as no data: nothing is built.
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(W, H));
    let bar = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(bar, Axes::BOTH);
    assert!(ReplayTimeline::add(&mut tree, bar, &ReplayTimelineData::default(), START, END, 0.0, None).is_none());
    assert!(tree.node(bar).children.is_empty(), "no marks, no nodes");
    // events that all fall outside the bar (and no graph) are likewise no marks
    let outside = ReplayTimelineData { events: vec![(0.0, TimelineKind::Miss), (99999.0, TimelineKind::Ok)], graph: Vec::new() };
    assert!(ReplayTimeline::add(&mut tree, bar, &outside, START, END, 0.0, None).is_none());
    assert!(tree.node(bar).children.is_empty());
}
