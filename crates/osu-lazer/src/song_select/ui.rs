//! Node builders and shared state of the song select drawables.

use crate::colour::from_hex;
use crate::hud::util::{box_node, composite, osu_text};
use osu_ui::icons::{fa, IconStore};
use osu_ui::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

pub use crate::hud::util::{col, hex, with_alpha};

/// The glyphs song select draws (`SpriteIcon`s). A glyph that cannot be loaded is `None`: the icon keeps its place and size but draws nothing.
#[derive(Clone, Default)]
pub struct Glyphs {
    pub star: Option<Texture>,
    pub chevron_right: Option<Texture>,
    pub eye: Option<Texture>,
    pub question_circle: Option<Texture>,
    pub chevron_down: Option<Texture>,
    pub search: Option<Texture>,
    pub chevron_left: Option<Texture>,
    pub exchange_alt: Option<Texture>,
    pub random: Option<Texture>,
    pub cog: Option<Texture>,
    pub book: Option<Texture>,
    pub trash: Option<Texture>,
    pub check: Option<Texture>,
    /// `FontAwesome.Solid.DotCircle` (a ternary menu item's indeterminate state)
    pub dot_circle: Option<Texture>,
    pub pencil_alt: Option<Texture>,
    pub times_circle: Option<Texture>,
    /// `FontAwesome.Solid.Times` (the manage-collections close button)
    pub times: Option<Texture>,
    /// `FontAwesome.Solid.Bars` (a rearrangeable list item's drag handle)
    pub bars: Option<Texture>,
    pub eraser: Option<Texture>,
    /// `OsuIcon.RulesetOsu` (`OsuRuleset.CreateIcon`)
    pub ruleset_osu: Option<Texture>,
    /// `OsuIcon.Play`, `OsuIcon.Clock`, `OsuIcon.Metronome` (the title wedge's statistics)
    pub play: Option<Texture>,
    pub clock: Option<Texture>,
    pub metronome: Option<Texture>,
    /// `FontAwesome.Regular.Heart` (the favourite button)
    pub heart_regular: Option<Texture>,
    /// `FontAwesome.Solid.PlusSquare`, `MinusSquare` (the collection rows' add/remove buttons)
    pub plus_square: Option<Texture>,
    pub minus_square: Option<Texture>,
}

impl Glyphs {
    /// FontAwesome from the extracted resources in `assets` (`.assets/lazer`); with no fonts there every glyph is missing.
    pub fn load(assets: &Path) -> Glyphs {
        let Ok(mut store) = IconStore::load(assets) else { return Glyphs::default() };
        Glyphs {
            star: store.solid(fa::STAR),
            chevron_right: store.solid(fa::CHEVRON_RIGHT),
            eye: store.solid('\u{f06e}'),
            question_circle: store.font_awesome("FontAwesome-Regular", '\u{f059}'),
            chevron_down: store.solid('\u{f078}'),
            search: store.solid('\u{f002}'),
            chevron_left: store.solid(fa::CHEVRON_LEFT),
            exchange_alt: store.solid('\u{f362}'),
            random: store.solid('\u{f074}'),
            cog: store.solid(fa::COG),
            book: store.solid('\u{f02d}'),
            trash: store.solid('\u{f1f8}'),
            check: store.solid('\u{f00c}'),
            dot_circle: store.solid('\u{f192}'),
            pencil_alt: store.solid('\u{f303}'),
            times_circle: store.solid('\u{f057}'),
            times: store.solid('\u{f00d}'),
            bars: store.solid('\u{f0c9}'),
            eraser: store.solid('\u{f12d}'),
            ruleset_osu: store.osu_icon("RulesetOsu"),
            play: store.osu_icon("play"),
            clock: store.osu_icon("clock"),
            metronome: store.osu_icon("metronome"),
            heart_regular: store.font_awesome("FontAwesome-Regular", '\u{f004}'),
            plus_square: store.solid('\u{f0fe}'),
            minus_square: store.solid('\u{f146}'),
        }
    }
}

/// `CircularContainer`s whose `CornerRadius` follows their size (`CircularContainer.Update`). One registry per screen.
#[derive(Clone, Default)]
pub struct Circulars(Rc<RefCell<CircularsState>>);

#[derive(Default)]
struct CircularsState {
    list: Vec<NodeId>,
    /// `Tree::size_epoch` of the last `update` walk that reached every registered node.
    epoch: u64,
    /// Whether that walk reached every node (a masked-away node keeps the walk alive).
    complete: bool,
}

impl Circulars {
    pub fn add(&self, n: NodeId) {
        let mut s = self.0.borrow_mut();
        s.list.push(n);
        // the new node has no correct radius yet: the next `update` must visit it
        s.complete = false;
    }

    /// Drops the registered nodes under `root` (call before `Tree::remove(root)`: freed ids are reused).
    pub fn forget_subtree(&self, tree: &Tree, root: NodeId) {
        let mut gone = Vec::new();
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            gone.push(n);
            stack.extend(tree.node(n).children.iter().copied());
        }
        self.0.borrow_mut().list.retain(|c| !gone.contains(c));
    }

    /// `CornerRadius = Math.Min(DrawSize.X, DrawSize.Y) / 2f` (`Update`) of every registered node still in the tree that the update reaches.
    pub fn update(&self, tree: &mut Tree) {
        // Skip the walk entirely when no draw size changed since a walk that reached every
        // registered node (`Tree::size_epoch` equality means no draw size changed in between, and
        // every node's radius was set from its current size then). A node the last walk did not
        // reach (masked away) keeps the walk alive until it is reached once. The epoch state
        // lives with the shared list, so `add` through any clone is seen by `update`.
        let epoch = tree.size_epoch();
        if self.0.borrow().complete && self.0.borrow().epoch == epoch {
            return;
        }
        let mut all = true;
        {
            let list = self.0.borrow();
            for &c in list.list.iter() {
                // `Update` runs only where `UpdateSubTree` reaches: not under a composite that is masked away (osu-framework: CompositeDrawable.RequiresChildrenUpdate)
                if !tree.is_updated(c) {
                    all = false;
                    continue;
                }
                let ds = tree.draw_size(c);
                tree.set_corner_radius(c, ds.x.min(ds.y) / 2.0);
            }
        }
        let mut s = self.0.borrow_mut();
        s.epoch = epoch;
        s.complete = all;
    }
}

/// `new Container { RelativeSizeAxes = Both }`
pub fn fill_container(tree: &mut Tree, parent: NodeId) -> NodeId {
    let c = tree.add(parent, Kind::Container);
    tree.set_relative_size_axes(c, Axes::BOTH);
    c
}

/// `new Box { RelativeSizeAxes = Both }`
pub fn fill_box(tree: &mut Tree, parent: NodeId) -> NodeId {
    let b = box_node(tree, parent);
    tree.set_relative_size_axes(b, Axes::BOTH);
    // a `Box` is created with a size of one and made relative before it has a parent (the setter converts nothing); here it has one already
    tree.set_size(b, v2(1.0, 1.0));
    b
}

pub fn named(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    composite(tree, parent, type_name)
}

/// `new Circle`: a `CircularContainer` with a relative box, registered with `circulars`.
pub fn circle(tree: &mut Tree, parent: NodeId, circulars: &Circulars) -> NodeId {
    let c = tree.add(parent, Kind::Container);
    tree.set_type_name(c, "Circle");
    tree.set_masking(c, true);
    let b = fill_box(tree, c);
    let _ = b;
    circulars.add(c);
    c
}

/// `new SpriteIcon { Size = size }` with a glyph.
pub fn sprite_icon(tree: &mut Tree, parent: NodeId, glyph: Option<Texture>, size: f32) -> NodeId {
    let n = osu_ui::icons::add_sprite_icon(tree, parent, glyph);
    tree.set_size(n, v2(size, size));
    n
}

pub fn text(tree: &mut Tree, parent: NodeId, s: &str, font: FontUsage) -> NodeId {
    // lazer: a LocalisableString draws its translation in the current language, falling back to the English
    // text per string (`crate::lang`); dynamic text (map titles, numbers) is not in the table and draws itself.
    osu_text(tree, parent, crate::lang::tr_current(s), font)
}

pub fn font(typeface: Typeface, size: f32, weight: FontWeight) -> FontUsage {
    OsuFont::get_font(typeface, size, weight, false, false)
}

/// `OsuFont.Style.Body` (Torus 16, Regular)
pub fn style_body() -> FontUsage {
    font(Typeface::Torus, 16.0, FontWeight::Regular)
}

/// `OsuFont.Style.Caption1`
pub fn style_caption1() -> FontUsage {
    font(Typeface::Torus, 14.0, FontWeight::Regular)
}

/// `OsuFont.Style.Caption2`
pub fn style_caption2() -> FontUsage {
    font(Typeface::Torus, 12.0, FontWeight::Regular)
}

pub fn white_a(a: f32) -> Color4 {
    Color4::new(1.0, 1.0, 1.0, a)
}

pub fn black_a(a: f32) -> Color4 {
    Color4::new(0.0, 0.0, 0.0, a)
}

pub fn hex_colour(s: &str) -> Color4 {
    from_hex(s)
}

/// `ColourInfo.GradientHorizontal(a, b)`
pub fn gradient_h(a: Color4, b: Color4) -> ColourInfo {
    ColourInfo::gradient_horizontal(SrgbColour(a), SrgbColour(b))
}

/// `ColourInfo.GradientVertical(a, b)`
pub fn gradient_v(a: Color4, b: Color4) -> ColourInfo {
    ColourInfo::gradient_vertical(SrgbColour(a), SrgbColour(b))
}

/// `Drawable.FadeTo(alpha, duration, easing)` (a sequence handle is not needed by the callers).
pub fn fade_to(tree: &mut Tree, n: NodeId, alpha: f32, duration: f64, easing: Easing) -> SeqId {
    tree.apply_op(n, Op::FadeTo { alpha, duration, easing })
}
