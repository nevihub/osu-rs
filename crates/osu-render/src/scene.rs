//! The `Scene`: a plain, ordered list of shapes for one frame. No game rules live here.
//!
//! Gameplay shapes take osu! pixels (playfield 512 x 384, origin top-left). HUD shapes (`text`, `rect`)
//! take window pixels. Shapes are drawn in the order they were pushed.

/// Straight (non-premultiplied) RGBA, each channel 0..1.
pub type Color = [f32; 4];

/// Build a colour from 0..255 channels.
pub const fn rgb8(r: u8, g: u8, b: u8) -> Color {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// Stable identity of a slider path. Its mesh is built the first time the id is drawn and reused after.
/// The id must change if the path points change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SliderId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Result mark shown at a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judgement {
    Miss,
    /// 50
    Meh,
    /// 100
    Ok,
    /// 300
    Great,
}

impl Judgement {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Judgement::Miss => "X",
            Judgement::Meh => "50",
            Judgement::Ok => "100",
            Judgement::Great => "300",
        }
    }

    pub(crate) fn color(self) -> Color {
        match self {
            Judgement::Miss => rgb8(0xED, 0x11, 0x21),
            Judgement::Meh => rgb8(0xFF, 0xCC, 0x22),
            Judgement::Ok => rgb8(0xB3, 0xD9, 0x44),
            Judgement::Great => rgb8(0x66, 0xCC, 0xFF),
        }
    }
}

/// Approach circle of a hit circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Approach {
    /// Radius relative to the hit circle; 1.0 touches it.
    pub scale: f32,
    pub alpha: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Cmd {
    HitCircle { pos: [f32; 2], radius: f32, color: Color, alpha: f32, number: u32, approach: Option<Approach> },
    Slider { id: SliderId, pts: u32, pts_len: u32, radius: f32, color: Color, alpha: f32, start: f32, end: f32 },
    SliderBall { pos: [f32; 2], radius: f32, alpha: f32 },
    FollowCircle { pos: [f32; 2], radius: f32, alpha: f32 },
    Tick { pos: [f32; 2], radius: f32, alpha: f32 },
    Arrow { pos: [f32; 2], angle: f32, radius: f32, alpha: f32 },
    Spinner { pos: [f32; 2], rotation: f32, progress: f32, alpha: f32 },
    Cursor { pos: [f32; 2], radius: f32 },
    TrailPoint { pos: [f32; 2], radius: f32, alpha: f32 },
    Judgement { pos: [f32; 2], kind: Judgement, alpha: f32 },
    Text { pos: [f32; 2], size: f32, color: Color, align: Align, text: u32, len: u32 },
    Rect { pos: [f32; 2], size: [f32; 2], color: Color },
}

/// One frame's shapes. Keep one around and `clear()` it each frame: it reuses its memory.
#[derive(Default)]
pub struct Scene {
    pub(crate) cmds: Vec<Cmd>,
    pub(crate) text: String,
    pub(crate) points: Vec<[f32; 2]>,
    pub(crate) slider_count: u32,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Remove all shapes, keeping the allocated memory.
    pub fn clear(&mut self) {
        self.cmds.clear();
        self.text.clear();
        self.points.clear();
        self.slider_count = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.cmds.is_empty()
    }

    pub fn len(&self) -> usize {
        self.cmds.len()
    }

    /// Hit circle, drawn as: circle, then its number, then its approach circle.
    /// `number` 0 means no number; larger numbers draw all their digits.
    pub fn hit_circle(
        &mut self,
        center: [f32; 2],
        radius: f32,
        color: Color,
        alpha: f32,
        number: u32,
        approach: Option<Approach>,
    ) {
        self.cmds.push(Cmd::HitCircle { pos: center, radius, color, alpha, number, approach });
    }

    /// Slider body from a polyline in playfield pixels. `start`/`end` are the visible fractions of the
    /// path length (0..1) for snaking in and out. The mesh is built the first time `id` is seen; on later
    /// frames prefer [`Scene::slider_body_cached`], which skips copying the points.
    #[allow(clippy::too_many_arguments)]
    pub fn slider_body(
        &mut self,
        id: SliderId,
        points: &[[f32; 2]],
        radius: f32,
        color: Color,
        alpha: f32,
        start: f32,
        end: f32,
    ) {
        let pts = self.points.len() as u32;
        self.points.extend_from_slice(points);
        self.slider_count += 1;
        self.cmds.push(Cmd::Slider { id, pts, pts_len: points.len() as u32, radius, color, alpha, start, end });
    }

    /// Slider body whose id was drawn before. Rendering fails with `RenderError::UnknownSlider` if the
    /// renderer does not hold a mesh for `id` (never drawn with points, or evicted after long disuse).
    pub fn slider_body_cached(&mut self, id: SliderId, radius: f32, color: Color, alpha: f32, start: f32, end: f32) {
        self.slider_count += 1;
        self.cmds.push(Cmd::Slider { id, pts: 0, pts_len: 0, radius, color, alpha, start, end });
    }

    pub fn slider_ball(&mut self, center: [f32; 2], radius: f32, alpha: f32) {
        self.cmds.push(Cmd::SliderBall { pos: center, radius, alpha });
    }

    pub fn follow_circle(&mut self, center: [f32; 2], radius: f32, alpha: f32) {
        self.cmds.push(Cmd::FollowCircle { pos: center, radius, alpha });
    }

    /// Small dot; `radius` is the dot's own radius in playfield pixels.
    pub fn slider_tick(&mut self, center: [f32; 2], radius: f32, alpha: f32) {
        self.cmds.push(Cmd::Tick { pos: center, radius, alpha });
    }

    /// Reverse arrow pointing along `angle` (radians, 0 = +x, y grows downward). `radius` is the arrow's
    /// half-size in playfield pixels.
    pub fn reverse_arrow(&mut self, center: [f32; 2], angle: f32, radius: f32, alpha: f32) {
        self.cmds.push(Cmd::Arrow { pos: center, angle, radius, alpha });
    }

    /// Spinner disc at `center` (normally the playfield centre). `progress` 0..1 fills it.
    pub fn spinner(&mut self, center: [f32; 2], rotation: f32, progress: f32, alpha: f32) {
        self.cmds.push(Cmd::Spinner { pos: center, rotation, progress, alpha });
    }

    /// Cursor at a playfield position; `radius` in playfield pixels (about 12 looks right).
    pub fn cursor(&mut self, pos: [f32; 2], radius: f32) {
        self.cmds.push(Cmd::Cursor { pos, radius });
    }

    /// One fading trail dot. Push the oldest first.
    pub fn cursor_trail_point(&mut self, pos: [f32; 2], radius: f32, alpha: f32) {
        self.cmds.push(Cmd::TrailPoint { pos, radius, alpha });
    }

    /// Trail from `(x, y, alpha)` entries, oldest first.
    pub fn cursor_trail(&mut self, points: &[[f32; 3]], radius: f32) {
        for p in points {
            self.cursor_trail_point([p[0], p[1]], radius, p[2]);
        }
    }

    /// Result mark centred on a playfield position.
    pub fn judgement(&mut self, pos: [f32; 2], kind: Judgement, alpha: f32) {
        self.cmds.push(Cmd::Judgement { pos, kind, alpha });
    }

    /// HUD text in window pixels. `pos` is the top of the line; x is the left, centre or right edge
    /// depending on `align`. `size` is the font size in pixels.
    pub fn text(&mut self, pos: [f32; 2], size: f32, color: Color, align: Align, s: &str) {
        let text = self.text.len() as u32;
        self.text.push_str(s);
        self.cmds.push(Cmd::Text { pos, size, color, align, text, len: s.len() as u32 });
    }

    /// HUD rectangle in window pixels (hit error bar, progress bar). `pos` is the top-left corner.
    pub fn rect(&mut self, pos: [f32; 2], size: [f32; 2], color: Color) {
        self.cmds.push(Cmd::Rect { pos, size, color });
    }
}
