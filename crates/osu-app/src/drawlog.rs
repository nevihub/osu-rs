//! A record of what the legacy drawing put on screen, for the gameplay fixture (`--fixture`, see `fixture.rs`).
//!
//! The playfield is immediate mode: it has no node tree to dump. So the drawing code names what it is drawing
//! (`object`: which hit object, `layer`: which skin element) and every picture it pushes is noted with its
//! quad, tint and blend. Off by default: a drawing call then costs one thread-local flag read. The note is in the
//! space the shape was pushed in (playfield units or window pixels, see [`Space`]); the fixture turns it into window
//! pixels with the renderer's own playfield layout.

use std::cell::{Cell, RefCell};

/// The coordinate space of a drawn quad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    /// osu! playfield units (512 x 384, scaled and centred by `osu_render::Layout`).
    Playfield,
    /// Window pixels.
    Window,
}

/// One picture or text the drawing code pushed.
#[derive(Clone, Debug)]
pub struct Drawn {
    /// lazer's hit object type the picture belongs to (`HitCircle`, `Slider`, `SliderHeadCircle`, `SliderTailCircle`,
    /// `SliderRepeat`, `SliderTick`, `Spinner`) and its start time; `None` for pieces that belong to no object
    /// (cursor, follow points) or whose object lazer does not nest them under (judgements).
    pub object: Option<(&'static str, f64)>,
    /// The hit object the picture is about, for pieces lazer does not nest under it (judgement of object `n`).
    pub about: Option<f64>,
    /// The skin element, in lazer's names without frame numbers: `circle`, `overlay`, `number`, `approach`, ...
    pub layer: &'static str,
    pub space: Space,
    /// Centre and size (width, height) in `space`, and the turn in radians.
    pub centre: [f32; 2],
    pub size: [f32; 2],
    pub angle: f32,
    /// The tint as drawn (straight RGBA).
    pub colour: [f32; 4],
    pub additive: bool,
    /// The text of a number or counter.
    pub text: Option<String>,
}

/// A slider body as drawn: the path and how much of it shows.
#[derive(Clone, Debug)]
pub struct Body {
    pub object: (&'static str, f64),
    /// Path radius in playfield units.
    pub radius: f32,
    pub alpha: f32,
    /// The visible part of the path as path fractions.
    pub range: (f32, f32),
    /// The visible vertices in playfield units.
    pub vertices: Vec<[f32; 2]>,
}

#[derive(Default)]
struct State {
    object: Option<(&'static str, f64)>,
    about: Option<f64>,
    layer: Option<&'static str>,
    space: Option<Space>,
    drawn: Vec<Drawn>,
    bodies: Vec<Body>,
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Whether a recording is running on this thread.
#[inline]
pub fn on() -> bool {
    ON.with(Cell::get)
}

/// Starts a recording (the previous one is dropped).
pub fn begin() {
    STATE.with(|s| *s.borrow_mut() = State::default());
    ON.with(|o| o.set(true));
}

/// Stops the recording and hands over what it noted.
pub fn end() -> (Vec<Drawn>, Vec<Body>) {
    ON.with(|o| o.set(false));
    STATE.with(|s| {
        let s = std::mem::take(&mut *s.borrow_mut());
        (s.drawn, s.bodies)
    })
}

fn with(f: impl FnOnce(&mut State)) {
    if on() {
        STATE.with(|s| f(&mut s.borrow_mut()));
    }
}

/// The pictures from here on belong to this hit object (`None`: no object).
pub fn object(kind: &'static str, start: f64) {
    with(|s| {
        s.object = Some((kind, start));
        s.about = None;
    });
}

/// The pictures from here on belong to no hit object in lazer's tree but are about the object starting at `start`.
pub fn about(start: f64) {
    with(|s| {
        s.object = None;
        s.about = Some(start);
    });
}

/// Names the skin element of the pictures that follow.
pub fn layer(name: &'static str) {
    with(|s| s.layer = Some(name));
}

/// Forgets the object and the element (the pictures drawn next are not noted until they are named).
pub fn clear() {
    with(|s| {
        s.object = None;
        s.about = None;
        s.layer = None;
    });
}

/// The space the next shapes are pushed in.
pub fn space(sp: Space) {
    with(|s| s.space = Some(sp));
}

fn current_space(s: &State) -> Space {
    s.space.unwrap_or(Space::Playfield)
}

/// A picture `size` big centred on `centre`, as `Scene::image` takes it.
pub fn image(centre: [f32; 2], size: [f32; 2], angle: f32, colour: [f32; 4], additive: bool) {
    with(|s| {
        let Some(layer) = s.layer else { return };
        let space = current_space(s);
        s.drawn.push(Drawn { object: s.object, about: s.about, layer, space, centre, size, angle, colour, additive, text: None });
    });
}

/// A text or number centred on `centre`, `scale` times its font size.
pub fn text(centre: [f32; 2], scale: f32, colour: [f32; 4], additive: bool, text: &str) {
    with(|s| {
        let Some(layer) = s.layer else { return };
        let space = current_space(s);
        s.drawn.push(Drawn { object: s.object, about: s.about, layer, space, centre, size: [scale, scale], angle: 0.0, colour, additive, text: Some(text.to_string()) });
    });
}

/// A slider body.
pub fn body(b: Body) {
    with(|s| s.bodies.push(b));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_noting_needs_a_layer() {
        assert!(!on());
        image([1.0, 2.0], [3.0, 4.0], 0.0, [1.0; 4], false);
        begin();
        image([1.0, 2.0], [3.0, 4.0], 0.0, [1.0; 4], false); // no layer named: not noted
        object("HitCircle", 100.0);
        layer("circle");
        image([1.0, 2.0], [3.0, 4.0], 0.5, [1.0, 0.0, 0.0, 0.5], true);
        about(100.0);
        layer("judgement");
        text([5.0, 6.0], 2.0, [1.0; 4], false, "7");
        clear();
        image([0.0; 2], [1.0; 2], 0.0, [1.0; 4], false); // cleared: not noted
        let (drawn, bodies) = end();
        assert!(!on());
        assert!(bodies.is_empty());
        assert_eq!(drawn.len(), 2);
        assert_eq!(drawn[0].object, Some(("HitCircle", 100.0)));
        assert_eq!((drawn[0].layer, drawn[0].additive, drawn[0].space), ("circle", true, Space::Playfield));
        assert_eq!((drawn[1].object, drawn[1].about, drawn[1].text.as_deref()), (None, Some(100.0), Some("7")));
    }

    #[test]
    fn space_applies_to_what_follows() {
        begin();
        layer("cursor");
        space(Space::Window);
        image([0.0; 2], [1.0; 2], 0.0, [1.0; 4], false);
        let (drawn, _) = end();
        assert_eq!(drawn[0].space, Space::Window);
    }
}
