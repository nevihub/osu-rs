//! Turns a playable beatmap and a time into the shapes on screen, the way lazer shows them in watch mode:
//! every object is hit exactly on time. Appearance maths is in `anim`; which objects are alive in
//! `visible`.
//!
//! JUDGING GOES HERE: the places that assume "hit exactly at `start_time`" are `draw_circle`, `draw_slider`
//! and `draw_spinner`. When osu-judge lands, they take the hit time (or miss) of each object from the
//! judge instead of `start_time`.

use crate::anim::{self, OBJECT_RADIUS};
use crate::visible::VisibleIndex;
use osu_core::{HitObject, HitObjectKind, NestedKind, PlayableBeatmap, Slider, Spinner};
use osu_render::{rgb8, Color, Scene, SliderId};

/// lazer: ArgonSkin.SetDefaultConfiguration combo colours (used when the map defines none).
const DEFAULT_COMBO: [[u8; 3]; 6] = [[241, 116, 0], [0, 241, 53], [0, 82, 241], [241, 0, 0], [232, 235, 0], [92, 0, 241]];

/// Auto spinner angular speed limit in revolutions per ms (480 rpm).
const MAX_SPIN_REV_PER_MS: f64 = 8.0 / 1000.0;

struct Item {
    /// Stacked position of the object.
    pos: [f32; 2],
    radius: f32,
    colour: Color,
    /// Number shown on the circle (1-based index in combo).
    number: u32,
    /// Slider path in playfield coordinates (stacked); empty for other objects.
    points: Vec<[f32; 2]>,
    /// Largest `time_preempt` among the nested objects of a slider.
    nested_preempt: f64,
    /// Frame number this slider was last drawn in; the renderer keeps its mesh only while it is drawn.
    last_drawn: u64,
}

pub struct Playfield {
    pub map: PlayableBeatmap,
    index: VisibleIndex,
    items: Vec<Item>,
    scratch: Vec<u32>,
    frame: u64,
}

fn dim(c: Color, k: f32) -> Color {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

impl Playfield {
    pub fn new(map: PlayableBeatmap) -> Self {
        let palette: Vec<Color> = if map.combo_colours.is_empty() {
            DEFAULT_COMBO.iter().map(|c| rgb8(c[0], c[1], c[2])).collect()
        } else {
            map.combo_colours.iter().map(|c| rgb8(c[0], c[1], c[2])).collect()
        };
        let items = map
            .objects
            .iter()
            .map(|o| {
                let sp = o.stacked_position();
                let points = match &o.kind {
                    HitObjectKind::Slider(s) => {
                        s.path.calculated_path().iter().map(|p| [sp.x + p.x, sp.y + p.y]).collect()
                    }
                    _ => Vec::new(),
                };
                Item {
                    pos: [sp.x, sp.y],
                    radius: o.radius() as f32,
                    colour: palette[o.combo_index_with_offsets.rem_euclid(palette.len() as i32) as usize],
                    number: (o.index_in_combo + 1).max(1) as u32,
                    points,
                    nested_preempt: match &o.kind {
                        HitObjectKind::Slider(s) => s.nested.iter().map(|n| n.time_preempt).fold(0.0, f64::max),
                        _ => 0.0,
                    },
                    last_drawn: u64::MAX,
                }
            })
            .collect();
        let index = VisibleIndex::new(&map.objects);
        Self { map, index, items, scratch: Vec::new(), frame: 0 }
    }

    pub fn index(&self) -> &VisibleIndex {
        &self.index
    }

    /// Start of playback: lazer starts 2 s before the first object, and never later than map time 0.
    /// lazer: DrawableRuleset.GameplayStartTime (`first start - 2000`).
    pub fn lead_in_ms(&self) -> f64 {
        self.map.objects.first().map_or(0.0, |o| (o.start_time - 2000.0).min(0.0))
    }

    /// Time of the last thing that ends, in ms.
    pub fn end_ms(&self) -> f64 {
        self.map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max)
    }

    /// Stacked position and the item's circle radius, for the auto cursor.
    pub fn object_pos(&self, i: usize) -> [f32; 2] {
        self.items[i].pos
    }

    /// Slider ball position at `t` (stacked).
    pub fn ball_pos(&self, i: usize, s: &Slider, t: f64) -> [f32; 2] {
        let p = s.position_at_time(t);
        let base = self.items[i].pos;
        [base[0] + p.x, base[1] + p.y]
    }

    /// Adds the shapes visible at `t` to `scene`. Order: slider bodies and spinners (later objects first),
    /// then circles and slider parts (later objects first, so an earlier object is on top), then approach
    /// circles.
    pub fn build_scene(&mut self, scene: &mut Scene, t: f64) {
        self.frame += 1;
        let mut vis = std::mem::take(&mut self.scratch);
        self.index.at(t, &mut vis);
        for &i in vis.iter().rev() {
            let i = i as usize;
            match &self.map.objects[i].kind {
                HitObjectKind::Slider(_) => self.draw_slider_body(scene, i, t),
                HitObjectKind::Spinner(_) => self.draw_spinner(scene, i, t),
                HitObjectKind::Circle => {}
            }
        }
        for &i in vis.iter().rev() {
            let i = i as usize;
            match &self.map.objects[i].kind {
                HitObjectKind::Circle => self.draw_circle(scene, i, t),
                HitObjectKind::Slider(_) => self.draw_slider_parts(scene, i, t),
                HitObjectKind::Spinner(_) => {}
            }
        }
        for &i in vis.iter().rev() {
            self.draw_approach(scene, i as usize, t);
        }
        self.scratch = vis;
    }

    fn draw_circle(&self, scene: &mut Scene, i: usize, t: f64) {
        let o = &self.map.objects[i];
        let it = &self.items[i];
        // judging: hit time is `o.start_time` in watch mode.
        let Some(look) = anim::circle_look(t, o.start_time, o.time_preempt, o.time_fade_in) else { return };
        scene.hit_circle(it.pos, it.radius, dim(it.colour, look.dim), look.alpha, it.number, None);
    }

    /// Approach circles go on top of everything, as lazer proxies them. The hit circle command carries the
    /// approach ring, so this draws an invisible disc with it.
    fn draw_approach(&self, scene: &mut Scene, i: usize, t: f64) {
        let o = &self.map.objects[i];
        if matches!(o.kind, HitObjectKind::Spinner(_)) {
            return;
        }
        let it = &self.items[i];
        if let Some(look) = anim::circle_look(t, o.start_time, o.time_preempt, o.time_fade_in)
            && let Some(ap) = look.approach
        {
            scene.hit_circle(it.pos, it.radius, [0.0; 4], 0.0, 0, Some(ap));
        }
    }

    fn draw_slider_body(&mut self, scene: &mut Scene, i: usize, t: f64) {
        let o = &self.map.objects[i];
        let HitObjectKind::Slider(s) = &o.kind else { return };
        let alpha = anim::slider_body_alpha(t, o.start_time, o.end_time, o.time_preempt, o.time_fade_in)
            * anim::slider_out_alpha(t, o.end_time);
        if alpha <= 0.0 {
            return;
        }
        let completion = s.completion_at_time(t);
        let (a, b) = anim::snake_range(
            t,
            o.start_time,
            o.time_preempt,
            s.span_count(),
            s.span_at(completion),
            s.progress_at(completion),
        );
        let it = &mut self.items[i];
        let id = SliderId(i as u64 + 1);
        if it.last_drawn.wrapping_add(1) == self.frame {
            scene.slider_body_cached(id, it.radius, it.colour, alpha, a as f32, b as f32);
        } else {
            scene.slider_body(id, &it.points, it.radius, it.colour, alpha, a as f32, b as f32);
        }
        it.last_drawn = self.frame;
    }

    fn draw_spinner(&self, scene: &mut Scene, i: usize, t: f64) {
        let o = &self.map.objects[i];
        let HitObjectKind::Spinner(sp) = &o.kind else { return };
        let alpha = anim::spinner_alpha(t, o.start_time, o.end_time, o.time_preempt);
        if alpha <= 0.0 {
            return;
        }
        let (rotation, progress) = spinner_state(o, sp, t);
        scene.spinner(self.items[i].pos, rotation as f32, progress as f32, alpha);
    }

    fn draw_slider_parts(&self, scene: &mut Scene, i: usize, t: f64) {
        let o = &self.map.objects[i];
        let HitObjectKind::Slider(s) = &o.kind else { return };
        let it = &self.items[i];
        let out = anim::slider_out_alpha(t, o.end_time);
        if out <= 0.0 {
            return;
        }
        let scale = o.scale;
        let stack = o.stack_offset();
        let completion = s.completion_at_time(t);
        let (snake_a, snake_b) = anim::snake_range(
            t,
            o.start_time,
            o.time_preempt,
            s.span_count(),
            s.span_at(completion),
            s.progress_at(completion),
        );

        // Ticks, then repeats, then the head, as in DrawableSlider's container order. Only nested objects
        // that can be on screen are visited: `nested` is sorted by start time.
        let upto = s.nested.partition_point(|n| n.start_time <= t);
        let last_tick = s.nested[..upto]
            .iter()
            .rev()
            .find(|n| matches!(n.kind, NestedKind::Tick | NestedKind::Repeat))
            .map(|n| n.start_time);
        let lo = s.nested.partition_point(|n| n.start_time < t - 300.0);
        let hi = s.nested.partition_point(|n| n.start_time <= t + it.nested_preempt);
        for n in &s.nested[lo..hi.max(lo)] {
            let appear = (n.start_time - n.time_preempt).max(o.start_time - o.time_preempt);
            match n.kind {
                NestedKind::Tick => {
                    if let Some((alpha, k)) = anim::tick_look(t, appear, n.start_time) {
                        let p = [n.position.x + stack.x, n.position.y + stack.y];
                        let r = anim::TICK_SIZE / 2.0 * scale * k;
                        scene.slider_tick(p, r, alpha * out);
                    }
                }
                NestedKind::Repeat => {
                    self.draw_repeat(scene, i, s, n.span_index, n.start_time, appear, t, snake_a, snake_b, out);
                }
                NestedKind::Head | NestedKind::Tail => {}
            }
        }

        // Head circle.
        if let Some(look) = anim::circle_look(t, o.start_time, o.time_preempt, o.time_fade_in) {
            scene.hit_circle(it.pos, it.radius, dim(it.colour, look.dim), look.alpha * out, it.number, None);
        }

        // Ball and follow circle.
        let ball = self.ball_pos(i, s, t);
        if let Some((fs, fa)) = anim::follow_look(t, o.start_time, o.end_time, last_tick) {
            scene.follow_circle(ball, OBJECT_RADIUS * scale * fs, fa * out);
        }
        let ba = anim::ball_alpha(t, o.start_time, o.end_time) * out;
        if ba > 0.0 {
            scene.slider_ball(ball, anim::BALL_DIAMETER / 2.0 * scale, ba);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_repeat(
        &self,
        scene: &mut Scene,
        i: usize,
        s: &Slider,
        repeat_index: i32,
        hit: f64,
        appear: f64,
        t: f64,
        snake_a: f64,
        snake_b: f64,
        out: f32,
    ) {
        let o = &self.map.objects[i];
        let it = &self.items[i];
        if t < appear {
            return;
        }
        let at_end = repeat_index % 2 == 0;
        let (alpha, k) = if t < hit {
            (anim::arrow_alpha(t, appear, repeat_index, o.time_preempt, s.span_duration), anim::arrow_pulse(t, appear))
        } else if let Some(h) = anim::arrow_hit(t, hit, s.span_duration) {
            h
        } else {
            return;
        };
        // lazer: DrawableSliderRepeat.UpdateSnakingPosition. Follows the snaked end of the body until hit,
        // then stays where it was.
        let frac = if t < hit { if at_end { snake_b } else { snake_a } } else if at_end { 1.0 } else { 0.0 };
        let p = s.path.position_at(frac);
        let pos = [it.pos[0] + p.x, it.pos[1] + p.y];
        // The arrow points along the path, away from the end it sits on. lazer looks for the next curve
        // vertex that differs from the position; this looks a few pixels along the path instead.
        let len = s.path.distance().max(1.0);
        let d = (6.0 / len).min(0.5);
        let q = s.path.position_at(if at_end { frac - d } else { frac + d });
        let angle = (q.y - p.y).atan2(q.x - p.x);
        scene.reverse_arrow(pos, angle, ARROW_HALF * o.scale * k, alpha * out);
    }
}

/// Half size of the reverse arrow chevron in playfield pixels at object scale 1.
/// lazer: ArgonReverseArrow draws a 40 x 20 pill with a 16 px icon; the renderer's chevron is drawn at
/// about 0.96 of this value across.
const ARROW_HALF: f32 = 16.0;

/// Auto spinner state at `t`: `(rotation in radians, progress 0..1)`.
/// `// shortcut:` stand-in for the player's spinning (and for lazer's SpinnerRotationTracker): it spins
/// fast enough to finish at 70 % of the duration, at most 480 rpm.
pub fn spinner_state(o: &HitObject, sp: &Spinner, t: f64) -> (f64, f64) {
    let dur = (o.end_time - o.start_time).max(1.0);
    let rate = (sp.spins_required.max(1) as f64 / (0.7 * dur)).min(MAX_SPIN_REV_PER_MS);
    let revs = (t.clamp(o.start_time, o.end_time) - o.start_time) * rate;
    let progress = if sp.spins_required == 0 { 1.0 } else { (revs / sp.spins_required as f64).min(1.0) };
    (revs * std::f64::consts::TAU, progress)
}
