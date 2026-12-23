//! `OsuResumeOverlay`: after Continue, the play waits until the player clicks the orange cursor that stands where the gameplay cursor was.
//!
//! lazer: osu.Game/Screens/Play/ResumeOverlay.cs ResumeOverlay (the message, `PopIn` / `PopOut`)
//! lazer: osu.Game.Rulesets.Osu/UI/OsuResumeOverlay.cs OsuResumeOverlay, OsuResumeOverlay.OsuClickToResumeCursor
//!
//! Labels: PROVEN against `reference/golden/resume/resume.json` (`tests/it/resume_oracle.rs`: the whole subtree at 12 times).
//!
//! shortcut: `OsuResumeOverlayInputBlocker` (the click that resumes must not hit a circle behind) is the host's: it swallows the press.

use crate::button::ButtonAction;
use crate::colour::OsuColour;
use crate::playfield::cursor::{Cursor, ResumeCursor};
use crate::text::init_osu_sprite_text;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: ResumeOverlay.TRANSITION_TIME
const TRANSITION_TIME: f64 = 500.0;
/// lazer: OsuClickToResumeCursor.updateColour
const COLOUR_DURATION: f64 = 400.0;

struct Inner {
    node: NodeId,
    /// `cursorScaleContainer`
    scale_container: NodeId,
    cursor: ResumeCursor,
    /// `localCursorContainer` (`OsuCursorContainer`)
    local_cursor: RefCell<Cursor>,
    visible: Cell<bool>,
    /// `OsuClickToResumeCursor.Appear` is a `Schedule`: it runs in the cursor's update after the one that follows `Show` (2, then 1, then done)
    appear_in: Cell<u8>,
    /// the frame `Appear` ran: its cursors' circles have not had their `Update` yet when the oracle dumps it
    skip_circulars: Cell<bool>,
    hovered: Cell<bool>,
    /// `ResumeAction`
    on_resume: RefCell<ButtonAction>,
}

/// Skin parameters for `OsuResumeOverlay`'s cursors (`OsuClickToResumeCursor` and `localCursorContainer`).
pub struct ResumeSkin<'a> {
    pub triangles: bool,
    pub trail_texture: Texture,
    pub legacy: Option<&'a crate::legacy::LegacyFieldSkin>,
}

/// An `OsuResumeOverlay` in the tree. Cloning gives another handle to the same overlay.
#[derive(Clone)]
pub struct ResumeOverlay {
    i: Rc<Inner>,
}

fn orange() -> Color4 {
    Color4::new(1.0, 165.0 / 255.0, 0.0, 1.0)
}

impl ResumeOverlay {
    pub fn node(&self) -> NodeId {
        self.i.node
    }

    pub fn click_cursor_node(&self) -> NodeId {
        self.i.cursor.cursor
    }

    pub fn resume_transition_node(&self) -> NodeId {
        self.i.cursor.resume_transition
    }

    pub fn local_cursor_root(&self) -> NodeId {
        self.i.local_cursor.borrow().root
    }

    pub fn local_cursor_node(&self) -> NodeId {
        self.i.local_cursor.borrow().cursor
    }

    pub fn local_cursor_pos(&self, tree: &Tree) -> Vec2 {
        tree.node(self.i.local_cursor.borrow().cursor).position
    }

    /// `State.Value == Visible`
    pub fn is_visible(&self) -> bool {
        self.i.visible.get()
    }

    /// `CircularContainer.Update` of the cursor's circles; call after `Tree::update` each frame the overlay is up.
    pub fn update_circulars(&self, tree: &mut Tree) {
        // a cursor that has just appeared has not run its first `Update` (hidden until now)
        if self.i.appear_in.get() > 0 || self.i.skip_circulars.replace(false) {
            return;
        }
        self.i.cursor.update_circulars(tree);
        if self.i.visible.get() {
            let local = self.i.local_cursor.borrow();
            local.update_circulars(tree);
            local.build_trail(tree);
        }
    }

    /// `OsuCursorContainer.Update` and `CursorTrail.Update` for `localCursorContainer`; call before `Tree::update`.
    pub fn pre_update(&self, tree: &mut Tree, t: f64) {
        match self.i.appear_in.get() {
            0 => {}
            1 => {
                self.i.appear_in.set(0);
                self.i.skip_circulars.set(true);
                if self.i.visible.get() {
                    self.appear(tree);
                }
            }
            n => self.i.appear_in.set(n - 1),
        }
        if self.i.visible.get() {
            self.i.local_cursor.borrow_mut().pre_update(tree, t, t);
        }
    }

    /// Updates `localCursorContainer` position (in the overlay's space) and button state (`left`, `right`).
    pub fn set_local_cursor_input(&self, tree: &mut Tree, pos: Vec2, left: bool, right: bool) {
        // a new `OsuCursorContainer` takes its first position from the update after the next (the oracle has it at the origin until then)
        if self.i.visible.get() && self.i.appear_in.get() == 0 {
            self.i.local_cursor.borrow_mut().set_input(tree, pos.x, pos.y, left, right);
        }
    }

    /// Updates the cursor scale for `OsuClickToResumeCursor` (`Math.Max(1f, scale)`) and `localCursorContainer` (`scale`).
    /// lazer: OsuResumeOverlay.cs OsuClickToResumeCursor.CalculateCursorScale
    pub fn set_cursor_scale(&self, tree: &mut Tree, scale: f32) {
        self.set_cursor_sizes(tree, scale, scale);
    }

    /// The local trail uses the configured size before circle-size adjustment.
    pub fn set_cursor_sizes(&self, tree: &mut Tree, scale: f32, user_size: f32) {
        self.i.cursor.set_scale(tree, scale.max(1.0));
        self.i.local_cursor.borrow_mut().set_scale(tree, scale, user_size);
    }

    /// `RequestResume` + `Show()`: `PopIn` fades the overlay in, puts the orange cursor at `at` (the gameplay cursor's centre, in the overlay's
    /// space), runs `Appear` (scale 4, then 1 over a second) and shows `localCursorContainer`.
    pub fn show(&self, tree: &mut Tree, at: Vec2) {
        let i = &self.i;
        if i.visible.get() {
            return;
        }
        i.visible.set(true);
        i.hovered.set(false);
        let mut input = tree.node(i.node).input;
        input.propagate_input = true;
        tree.set_input(i.node, input);
        // a faded-out overlay (alpha 0) must be present for its fade-in to run, and starts it at alpha 0 exactly as lazer's does
        tree.set_presence_override(i.node, Some(true));
        tree.apply_op(i.node, Op::FadeIn { duration: TRANSITION_TIME, easing: Easing::OutQuint });
        tree.set_position(i.scale_container, at);
        i.appear_in.set(2);
        // lazer: OsuResumeOverlay.PopIn adds `localCursorContainer = new OsuCursorContainer()`
        let mut local = i.local_cursor.borrow_mut();
        tree.set_alpha(local.root, 1.0);
        local.set_trail_enabled(true);
    }

    /// lazer: OsuResumeOverlay.cs OsuClickToResumeCursor.Appear (run from its `Schedule`)
    fn appear(&self, tree: &mut Tree) {
        let cursor = &self.i.cursor;
        tree.apply_op(cursor.cursor, Op::FadeColour { colour: ColourInfo::from_color4(orange()), duration: COLOUR_DURATION, easing: Easing::OutQuint });
        let s = tree.apply_op(cursor.resume_transition, Op::ScaleTo { scale: v2(4.0, 4.0), duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutQuint });
    }

    /// lazer: OsuResumeOverlay.cs OsuClickToResumeCursor.OnPressed
    pub fn press(&self, tree: &mut Tree, reporter: &mut dyn crate::report::Reporter) -> bool {
        if !self.i.visible.get() || !self.i.hovered.get() {
            return false;
        }
        let target = self.i.cursor.resume_transition;
        tree.apply_op(target, Op::ScaleTo { scale: v2(2.0, 2.0), duration: TRANSITION_TIME, easing: Easing::OutQuint });
        (self.i.on_resume.borrow_mut())(tree, reporter);
        self.hide(tree);
        true
    }

    /// `CancelResume` / `Hide()`: `PopOut`.
    pub fn hide(&self, tree: &mut Tree) {
        let i = &self.i;
        if !i.visible.get() {
            return;
        }
        i.visible.set(false);
        let mut input = tree.node(i.node).input;
        input.propagate_input = false;
        tree.set_input(i.node, input);
        tree.set_presence_override(i.node, None);
        tree.apply_op(i.node, Op::FadeOut { duration: TRANSITION_TIME, easing: Easing::OutQuint });
        // lazer: OsuResumeOverlay.PopOut expires `localCursorContainer`
        let mut local = i.local_cursor.borrow_mut();
        tree.set_alpha(local.root, 0.0);
        local.set_trail_enabled(false);
    }
}

/// The blank 1x1 picture of the resume cursor's trail, made once for the whole session (a play makes the overlay again, and a
/// picture per play would stay in the atlas for good).
pub fn resume_no_trail() -> Texture {
    static BLANK: std::sync::OnceLock<Texture> = std::sync::OnceLock::new();
    BLANK.get_or_init(|| Texture::from_rgba("resume-no-trail", "Textures", vec![0; 4], 1, 1, 1.0).expect("a 1x1 picture fits a UI page")).clone()
}

/// `new OsuResumeOverlay()` added to `parent` with the default Argon cursor; `on_resume` is the `ResumeAction` (it runs before the
/// overlay hides, as `Resume()` does). The overlay starts hidden.
pub fn add_resume_overlay(tree: &mut Tree, input: &mut InputManager, parent: NodeId, on_resume: ButtonAction) -> ResumeOverlay {
    let blank = resume_no_trail();
    add_resume_overlay_with_skin(tree, input, parent, on_resume, ResumeSkin { triangles: false, trail_texture: blank, legacy: None })
}

/// `new OsuResumeOverlay()` added to `parent` with the active skin's cursor and trail.
pub fn add_resume_overlay_with_skin(tree: &mut Tree, input: &mut InputManager, parent: NodeId, on_resume: ButtonAction, skin: ResumeSkin<'_>) -> ResumeOverlay {
    let colours = OsuColour::new();
    let node = tree.add(parent, Kind::Container);
    tree.set_type_name(node, "OsuResumeOverlay");
    tree.set_relative_size_axes(node, Axes::BOTH);
    tree.set_width(node, 1.0);
    tree.set_height(node, 1.0);
    tree.set_alpha(node, 0.0);

    // ResumeOverlay.load: the message
    let text = tree.add(node, Kind::Text);
    init_osu_sprite_text(tree, text);
    tree.set_text(text, "Click the orange cursor to resume");
    tree.set_font(text, OsuFont::get_font(Typeface::Torus, 30.0, FontWeight::Regular, false, false));
    tree.set_relative_position_axes(text, Axes::BOTH);
    tree.set_y(text, 0.4);
    tree.set_spacing(text, v2(5.0, 0.0));
    tree.set_origin(text, Anchor::TOP_CENTRE);
    tree.set_anchor(text, Anchor::TOP_CENTRE);
    tree.set_colour(text, ColourInfo::from_color4(colours.yellow));
    tree.set_shadow_colour(text, Color4::new(0.0, 0.0, 0.0, 0.25));

    // OsuResumeOverlay.load: Add(cursorScaleContainer = new Container { Child = clickToResumeCursor })
    let scale_container = tree.add(node, Kind::Container);
    // lazer: OsuResumeOverlay.OsuClickToResumeCursor is an `OsuCursor` alone, with no trail: the reused cursor's trail is turned off and
    // given a blank 1x1 picture
    let cursor = ResumeCursor::add(tree, scale_container, skin.triangles, skin.legacy);
    let cursor_node = cursor.cursor;

    // lazer: OsuResumeOverlay.PopIn adds `localCursorContainer = new OsuCursorContainer()` over the overlay
    let mut local_cursor = Cursor::add(tree, node, skin.triangles, skin.trail_texture, skin.legacy);
    tree.set_alpha(local_cursor.root, 0.0);
    local_cursor.set_trail_enabled(false);

    let overlay = ResumeOverlay {
        i: Rc::new(Inner {
            node,
            scale_container,
            cursor,
            local_cursor: RefCell::new(local_cursor),
            visible: Cell::new(false),
            appear_in: Cell::new(0),
            skip_circulars: Cell::new(false),
            hovered: Cell::new(false),
            on_resume: RefCell::new(on_resume),
        }),
    };

    // ReceivePositionalInputAt => true, OnHover => true (the overlay takes the pointer), VisibilityContainer: no input while hidden
    tree.set_input(node, InputProps { handle_positional_input: true, receive_positional_everywhere: true, propagate_input: false, ..InputProps::DEFAULT });
    input.set_handler(
        node,
        Box::new(move |_, _, ev| matches!(ev.kind, EventKind::Hover | EventKind::MouseDown { .. } | EventKind::MouseUp { .. })),
    );

    // OsuClickToResumeCursor: HandlePositionalInput => true; hover colours it, a press while hovered requests the resume
    tree.set_input(cursor_node, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let o = overlay.clone();
    input.set_handler(
        cursor_node,
        Box::new(move |tree, ctx, ev| match &ev.kind {
            EventKind::Hover => {
                o.i.hovered.set(true);
                tree.apply_op(cursor_node, Op::FadeColour { colour: ColourInfo::from_color4(Color4::WHITE), duration: COLOUR_DURATION, easing: Easing::OutQuint });
                false
            }
            EventKind::HoverLost => {
                o.i.hovered.set(false);
                tree.apply_op(cursor_node, Op::FadeColour { colour: ColourInfo::from_color4(orange()), duration: COLOUR_DURATION, easing: Easing::OutQuint });
                false
            }
            EventKind::MouseDown { button: MouseButton::Left | MouseButton::Right, .. } => {
                o.press(tree, ctx)
            }
            _ => false,
        }),
    );
    overlay
}
