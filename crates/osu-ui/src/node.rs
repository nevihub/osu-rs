//! One drawable of the tree. A node is a `Drawable`, and for containers also a `CompositeDrawable` / `FillFlowContainer`.
//! Write properties through the `Tree` setters (they keep framework's side effects); fields are public to read.

use crate::easing::Easing;
use crate::colour::{BlendingParameters, Color4, ColourInfo};
use crate::input::KeyBindingSet;
use crate::math::{v2, Anchor, Axes, FillMode, MarginPadding, RectF, Vec2};
use crate::text::TextState;
use crate::texture::Texture;
use crate::transform::Tracker;
use osu_render::{CompositeMasking, SpriteTextPart};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NodeId(pub u32);

/// A clock of the tree (for example the UI clock and the gameplay clock). Its time is set by the owner each frame.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ClockId(pub u32);

/// What a node is. Containers have children and padding; `Box` is a filled rectangle (a `Sprite` with the white pixel), `Sprite`
/// draws a texture, `Text` is a `SpriteText`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Container,
    Box,
    Sprite,
    FillFlow,
    Text,
    /// `GridContainer` (`grid.rs`).
    Grid,
    /// lazer's `TrianglesV2` (`triangles.rs`).
    Triangles,
    /// osu-framework's `Path` (a slider body's `DrawableSliderPath`, `path.rs`).
    Path,
    /// osu-framework's `CircularProgress` (a `Sprite` with the white pixel that draws a ring arc; `Node::circular`).
    CircularProgress,
    /// A leaf whose owner fills its quads each frame in window pixels (`Node::quads`; `Tree::quads_mut`): drawn in tree order with the
    /// node's place in the paint order, like `Triangles`, but with no logic of its own. For drawables with a custom draw node
    /// (lazer's `CursorTrail`).
    Quads,
}

impl Kind {
    pub fn is_composite(self) -> bool {
        matches!(self, Kind::Container | Kind::FillFlow | Kind::Grid)
    }

    /// The C# class name the oracle writes.
    pub fn type_name(self) -> &'static str {
        match self {
            Kind::Container => "Container",
            Kind::Box => "Box",
            Kind::Sprite => "Sprite",
            Kind::FillFlow => "FillFlowContainer",
            Kind::Text => "SpriteText",
            Kind::Grid => "GridContainer",
            Kind::Triangles => "TrianglesV2",
            Kind::Path => "Path",
            Kind::CircularProgress => "CircularProgress",
            Kind::Quads => "Drawable",
        }
    }
}

/// framework: osu.Framework/Graphics/LoadState.cs. `Drawable.LoadState`: `NotLoaded` until `Load` (a drawable attached to a loaded
/// parent is loaded at once; a detached one on `Tree::load_now`), `Ready` once loaded (it can be added to a parent and its
/// invalidations count), `Loaded` once `UpdateSubTree` first reached it (`LoadComplete` ran). `Loading` (inside `Load`) is not
/// observable here.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, PartialOrd, Ord)]
pub enum LoadState {
    #[default]
    NotLoaded,
    Ready,
    Loaded,
}

impl LoadState {
    /// The name the oracle's dump writes as `load_state`.
    pub fn name(self) -> &'static str {
        match self {
            LoadState::NotLoaded => "NotLoaded",
            LoadState::Ready => "Ready",
            LoadState::Loaded => "Loaded",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FillDirection {
    #[default]
    Full,
    Horizontal,
    Vertical,
}

impl FillDirection {
    pub fn parse(s: &str) -> FillDirection {
        match s {
            "Full" => FillDirection::Full,
            "Horizontal" => FillDirection::Horizontal,
            "Vertical" => FillDirection::Vertical,
            other => panic!("unknown FillDirection {other:?}"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EdgeEffectType {
    #[default]
    None,
    Shadow,
    Glow,
}

/// framework: osu.Framework/Graphics/Effects/EdgeEffectParameters.cs
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EdgeEffect {
    pub kind: EdgeEffectType,
    pub radius: f32,
    pub roundness: f32,
    pub offset: Vec2,
    pub colour: Color4,
    pub hollow: bool,
}

impl Default for EdgeEffect {
    fn default() -> Self {
        EdgeEffect { kind: EdgeEffectType::None, radius: 0.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(0.0, 0.0, 0.0, 0.0), hollow: false }
    }
}

/// Rarely-set masking border colour and edge effect, boxed out of [`Node`] (-96 bytes per node).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MaskStyle {
    pub border_colour: ColourInfo,
    pub edge_effect: EdgeEffect,
}

impl Default for MaskStyle {
    fn default() -> Self {
        MaskStyle { border_colour: ColourInfo::from_color4(Color4::BLACK), edge_effect: EdgeEffect::default() }
    }
}

/// framework: osu.Framework/Graphics/Containers/BufferedContainer.cs (`BlurSigma`, `GrayscaleStrength`)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Buffered {
    pub blur_sigma: Vec2,
    pub grayscale: f32,
    /// A `GlowingDrawable` (osu.Game/Graphics/Sprites/GlowingDrawable.cs): its draw quad is inflated by the blur kernel size so the glow is not cut.
    pub glow: bool,
    /// `BlurRotation` in degrees
    pub blur_rotation: f32,
    /// `UsingCachedFrameBuffer` (the `cachedFrameBuffer` constructor argument): the buffers are redrawn only when the content changes.
    pub cached: bool,
    /// `DrawOriginal`
    pub draw_original: bool,
    /// `EffectPlacement.InFront` (the default is `Behind`)
    pub effect_in_front: bool,
    /// `EffectColour`
    pub effect_colour: ColourInfo,
    /// `EffectBlending` (`Inherit` by default)
    pub effect_blending: BlendingParameters,
    /// `BackgroundColour` (transparent black by default)
    pub background_colour: Color4,
    /// `FrameBufferScale`
    pub frame_buffer_scale: Vec2,
}

impl Default for Buffered {
    fn default() -> Self {
        Buffered {
            blur_sigma: Vec2::ZERO,
            grayscale: 0.0,
            glow: false,
            blur_rotation: 0.0,
            cached: false,
            draw_original: false,
            effect_in_front: false,
            effect_colour: ColourInfo::WHITE,
            effect_blending: BlendingParameters::INHERIT,
            background_colour: Color4::new(0.0, 0.0, 0.0, 0.0),
            frame_buffer_scale: Vec2::ONE,
        }
    }
}

/// The properties of a `Sprite` (and of a `Box`, whose texture is the white pixel).
#[derive(Clone, Debug, PartialEq)]
pub struct SpriteState {
    /// `Sprite.Texture`; `None` on a `Box` is the white pixel, on a `Sprite` it draws nothing.
    pub texture: Option<Texture>,
    /// `Sprite.TextureRectangle`
    pub texture_rectangle: RectF,
    /// `Sprite.TextureRelativeSizeAxes`
    pub texture_relative_size_axes: Axes,
    /// `Sprite.EdgeSmoothness`
    pub edge_smoothness: Vec2,
    /// A `SpriteIcon`: the texture is scaled to fit the draw rectangle and centred in it (`SpriteIconDrawNode.ApplyState`).
    pub icon: bool,
    /// `SpriteIcon.Shadow`: a second, offset quad of the glyph in `icon_shadow_colour` behind it.
    pub icon_shadow: bool,
    /// `SpriteIcon.ShadowColour` (default `(0, 0, 0, 0.2)`)
    pub icon_shadow_colour: Color4,
    /// `SpriteIcon.ShadowOffset` (default `(0, 2)`)
    pub icon_shadow_offset: Vec2,
    /// framework `Triangle` (a `Sprite` drawn as the triangle top-centre, bottom-left, bottom-right through `IRenderer.DrawTriangle`).
    pub triangle: bool,
    /// osu.Game `LogoAnimation.AnimationProgress`: the sprite draws through `sh_LogoAnimation` (`None`: the plain texture shader).
    pub logo_progress: Option<f32>,
}

impl Default for SpriteState {
    fn default() -> Self {
        SpriteState {
            texture: None,
            texture_rectangle: RectF::new(0.0, 0.0, 1.0, 1.0),
            texture_relative_size_axes: Axes::BOTH,
            edge_smoothness: Vec2::ZERO,
            icon: false,
            icon_shadow: false,
            icon_shadow_colour: Color4::new(0.0, 0.0, 0.0, 0.2),
            icon_shadow_offset: v2(0.0, 2.0),
            triangle: false,
            logo_progress: None,
        }
    }
}

/// framework: osu.Framework/Graphics/UserInterface/CircularProgress.cs (`Progress`, `InnerRadius`, `RoundedCaps`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ProgressState {
    pub progress: f64,
    /// relative to the draw size, 0 to 1 (1: a whole disc)
    pub inner_radius: f32,
    pub rounded_caps: bool,
}

impl Default for ProgressState {
    fn default() -> Self {
        ProgressState { progress: 0.0, inner_radius: 1.0, rounded_caps: false }
    }
}

/// lazer: `ArgonSpinnerProgressArc.ProgressFill` (a `CircularProgress` that also draws a glow of its arc with the `SpinnerGlow` shader):
/// the glow texture (`Gameplay/osu/spinner-glow`), `GlowColour` and `glowSize` (`Blur.KernelSize(50)`, in the node's own units).
#[derive(Clone, PartialEq, Debug)]
pub struct ProgressGlow {
    pub texture: Texture,
    pub colour: Color4,
    pub size: f32,
}

/// What the input managers read from a node: which events it takes part in and its input state.
/// framework: Drawable.HandlePositionalInput, HandleNonPositionalInput, RequestsFocus, AcceptsFocus, ChangeFocusOnClick, DragBlocksClick,
/// IsHovered, HasFocus, IsDragged. The framework derives the two `Handle*` flags from which `On...` methods a class overrides; here the
/// caller says.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct InputProps {
    pub handle_positional_input: bool,
    pub handle_non_positional_input: bool,
    /// The drawable implements `IKeyBindingHandler<T>`: key binding containers above it offer it their actions.
    pub key_binding_handler: bool,
    pub requests_focus: bool,
    pub accepts_focus: bool,
    pub change_focus_on_click: bool,
    pub drag_blocks_click: bool,
    /// `ReceivePositionalInputAt` is overridden to return `true` (`GameplayMenuOverlay`): the node takes positional input anywhere.
    pub receive_positional_everywhere: bool,
    /// `PropagatePositionalInputSubTree` / `PropagateNonPositionalInputSubTree`: `false` hides the node and its subtree from both
    /// input queues (`VisibilityContainer` while its state is hidden).
    pub propagate_input: bool,
    /// The node's `ReceivePositionalInputAtSubTree` returns `false` (framework: `CompositeDrawable.BuildPositionalInputQueue`):
    /// the node itself may still be queued, but its children are not considered for positional input. Non-positional input is
    /// unaffected (lazer's `ModSelectColumn` while inactive).
    pub block_positional_subtree: bool,
    pub is_hovered: bool,
    pub has_focus: bool,
    pub is_dragged: bool,
}

impl InputProps {
    pub const DEFAULT: InputProps = InputProps {
        handle_positional_input: false,
        handle_non_positional_input: false,
        key_binding_handler: false,
        requests_focus: false,
        accepts_focus: false,
        change_focus_on_click: true,
        drag_blocks_click: true,
        receive_positional_everywhere: false,
        propagate_input: true,
        block_positional_subtree: false,
        is_hovered: false,
        has_focus: false,
        is_dragged: false,
    };
}

/// An owner-supplied `ReceivePositionalInputAt` (`Tree::register_hit_fn`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HitFnId(pub u32);

/// What a node's `ReceivePositionalInputAt` does (the C# method is overridden per class; here the node says which).
/// `InputProps::receive_positional_everywhere` is checked first.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum HitTest {
    /// `Drawable.ReceivePositionalInputAt`: `Contains(screenSpacePos)` (a masking container's rounded corners count).
    #[default]
    Contains,
    /// `return other.ReceivePositionalInputAt(pos)`: the answer of another node (lazer's `Panel` with no item: `TopLevelContent`).
    Delegate(NodeId),
    /// `target.DrawRectangle.Inflate(margin).Contains(target.ToLocalSpace(pos))`: a rectangle grown by a margin, of `target` (the
    /// node itself when `None`). lazer's `Panel.ReceivePositionalInputAt` (`TopLevelContent`, the carousel's input lenience above and
    /// below) and `BeatmapLeaderboardScore.ReceivePositionalInputAt`.
    Inflated { target: Option<NodeId>, margin: MarginPadding },
    /// A function the owner registered (`Tree::register_hit_fn`), given the tree, the node and the screen position.
    Custom(HitFnId),
}

/// The semantic identity of a `DrawableHitObject` (what the oracle writes as `hit_object`), for matching nodes across implementations.
#[derive(Clone, Debug, PartialEq)]
pub struct HitObjectInfo {
    /// The hit object's class: `HitCircle`, `Slider`, ...
    pub kind: &'static str,
    pub start_time: f64,
    pub combo_index: i32,
    pub index_in_combo: i32,
    /// `DrawableHitObject.State.Value`: `Idle`, `Hit`, `Miss`, ...
    pub state: &'static str,
    /// `Result.Type`: `None`, `Great`, `Miss`, ...
    pub result: &'static str,
}

pub struct Node {
    /// The tree's input generation when this slot was allocated.
    pub(crate) input_birth: u64,
    pub kind: Kind,
    pub name: String,
    /// The C# class name the oracle writes as `type` when it is not the one of `kind` (`OsuSpriteText`, `GridContainer`, ...). Set it
    /// with `Tree::set_type_name`; it changes nothing about behaviour.
    pub type_name: Option<&'static str>,
    /// Set on a `DrawableHitObject`; written to the dump as `hit_object`.
    pub hit_object: Option<Box<HitObjectInfo>>,
    pub parent: Option<NodeId>,
    /// All children, in draw order (`Depth` descending, then insertion order).
    pub children: Vec<NodeId>,
    /// The children whose lifetime has started and not ended, in the same order.
    pub alive: Vec<NodeId>,
    /// 0 while not in a parent (`Drawable.ChildID`).
    pub child_id: u64,
    pub next_child_id: u64,
    pub is_alive: bool,
    /// `Drawable.RemoveWhenNotAlive` (false for every `DrawableHitObject`: a dead nested object stays a child).
    pub remove_when_not_alive: bool,
    /// Has been alive at some time (the framework runs `LoadComplete` on the first `UpdateSubTree`, which only an alive child gets).
    pub ever_alive: bool,
    /// `Drawable.LoadState`. A node added under a loaded parent is `Ready` from the next `Tree::update` (or `Tree::load_now`) and
    /// `Loaded` once an update frame reaches it (alive, parent loaded and present). A subtree built with `Tree::new_detached` is
    /// `NotLoaded` until `Tree::load_now` or until it is attached to a loaded parent.
    pub load_state: LoadState,
    pub(crate) defer_child_updates: bool,
    /// `PoolableDrawable`: the pool this node belongs to (`Tree::create_pool`), 0 for none. See `pool.rs`.
    pub pool: u32,
    /// `PoolableDrawable.IsInUse`
    pub in_use: bool,
    /// `PoolableDrawable.waitingForPrepare`: present until the next update has run `PrepareForUse`.
    pub waiting_prepare: bool,
    pub depth: f32,
    /// This node is a `ProxyDrawable` of the given drawable (`Drawable.CreateProxy`, see `proxy.rs`): it draws that drawable's
    /// subtree where it stands, and is never present itself (`ProxyDrawable.IsPresent` is false).
    pub proxy_of: Option<NodeId>,
    /// `Drawable.HasProxy`: this node is drawn by its proxy, not where it stands.
    pub proxied: bool,
    /// `Drawable.IsMaskedAway` as of the last masking pass (`mask.rs`). Only composites are tracked: nothing in the tree reads a leaf's.
    pub masked_away: bool,
    // `Drawable.maskingBacking.IsValid` (`mask_valid`) lives in `Tree::hot` and `CompositeDrawable.childMaskingBoundsBacking`
    // (`child_mask_bounds`) in `Tree::mask_bounds` (see `cache.rs`/`mask.rs`): the invalidation walks touch those dense
    // arrays instead of this big struct for every descendant.
    /// `Drawable.lastMaskingBounds`
    pub mask_last: Option<RectF>,
    /// The `ChildMaskingBounds` the composite children were last checked against (`mask_visit`).
    pub children_mask_last: Option<RectF>,
    /// `!CompositeDrawable.childrenSizeDependencies.IsValid` of a composite without `AutoSizeAxes` (with them `autosize_dirty` says it).
    pub csd_invalid: bool,
    /// `protected override bool RequiresChildrenUpdate => true` (`DrawableHitObject`, `CompositeComponent`, ...).
    pub always_update_children: bool,
    /// `protected override bool ComputeIsMaskedAway(RectangleF) => false` (`SettingsPanel`'s sidebar, `ShearAligningWrapper`, ...).
    pub never_masked_away: bool,
    /// `UpdateSubTreeMasking() => false`: the masking pass skips the node and everything below it
    pub skip_masking: bool,

    pub position: Vec2,
    pub size: Vec2,
    pub relative_position_axes: Axes,
    pub relative_size_axes: Axes,
    pub fill_mode: FillMode,
    pub fill_aspect_ratio: f32,
    pub scale: Vec2,
    pub shear: Vec2,
    pub rotation: f32,
    pub origin: Anchor,
    pub custom_origin: Vec2,
    pub anchor: Anchor,
    pub custom_relative_anchor: Vec2,
    pub margin: MarginPadding,
    pub bypass_auto_size_additional: Axes,

    pub colour: ColourInfo,
    pub alpha: f32,
    pub always_present: bool,
    /// A subclass's `IsPresent` override that ignores alpha (`AccuracyHeatmap.GridPoint`: `Count > 0`): when set, it is the node's presence.
    pub presence_override: Option<bool>,
    pub blending: BlendingParameters,

    pub lifetime_start: f64,
    pub lifetime_end: f64,
    /// A clock of its own; `None` uses the parent's.
    pub clock: Option<ClockId>,

    // CompositeDrawable
    pub padding: MarginPadding,
    pub relative_child_size: Vec2,
    pub relative_child_offset: Vec2,
    pub auto_size_axes: Axes,
    pub auto_size_duration: f32,
    pub auto_size_easing: Easing,
    pub masking: bool,
    pub masking_smoothness: f32,
    pub corner_radius: f32,
    /// `BoundingBox` is the first child's own (an override such as lazer's `Notification.DragContainer`): the parent's auto size and flow ignore this node's padding.
    pub bounds_of_first_child: bool,
    pub corner_exponent: f32,
    pub border_thickness: f32,
    pub mask_style: Option<Box<MaskStyle>>,
    /// `IHasTooltip.TooltipText` / `IHasCustomTooltip.TooltipContent`: what the tooltip container shows while the node is hovered.
    pub tooltip: Option<crate::tooltip::TooltipProvider>,
    /// A `BufferedContainer`'s `BlurSigma` and `GrayscaleStrength` (`None` on every other container). It is a container as far as the
    /// tree goes; the buffer itself is not drawn (the children are, straight to the target).
    pub buffered: Option<Box<Buffered>>,

    // FillFlowContainer
    pub direction: FillDirection,
    pub spacing: Vec2,
    pub maximum_size: Vec2,
    /// `FlowContainer.layoutChildren[this]`, kept on the child.
    pub layout_position: f32,

    /// `Sprite` / `Box` state; absent means the defaults.
    pub sprite: Option<Box<SpriteState>>,
    /// `SpriteText` state (always present on `Kind::Text`).
    pub text: Option<Box<TextState>>,
    pub input: InputProps,
    /// `ReceivePositionalInputAt`, see `HitTest`.
    pub hit_test: HitTest,
    /// A `KeyBindingContainer`'s bindings (`input.rs`).
    pub key_bindings: Option<Box<KeyBindingSet>>,
    /// A `GridContainer`'s dimensions and cells (`grid.rs`).
    pub grid: Option<Box<crate::grid::GridState>>,
    /// This node is a `GridContainer` cell: what changes below it invalidates the grid (`CellContainer.OnInvalidate`).
    pub grid_cell: bool,
    /// A `TrianglesV2`'s properties and particles (`triangles.rs`).
    pub triangles: Option<Box<crate::triangles::TrianglesState>>,
    /// A `Path`'s vertices and drawing parameters (`path.rs`).
    pub path: Option<Box<crate::path::PathState>>,
    /// The quads of a `Kind::Quads` leaf, in window pixels, put by its owner each frame.
    pub quads: Vec<osu_render::UiQuad>,
    /// A run of sprites of a `Kind::Quads` leaf, drawn after its quads (`Tree::sprite_run_mut`).
    pub sprite_run: Option<Box<osu_render::UiSpriteRun>>,
    /// A `CircularProgress`'s arc (`Kind::CircularProgress`).
    pub circular: Option<ProgressState>,
    /// The glow a `CircularProgress` draws behind its arc (see [`ProgressGlow`]).
    pub progress_glow: Option<Box<ProgressGlow>>,
    /// A `SegmentedGraph`'s segments (a childless container; `segmented.rs`).
    pub segmented: Option<Box<crate::segmented::SegmentedState>>,
    /// `TextFlowContainer.InnerFlow`: the text layout of a `FillFlow` (`textflow.rs`).
    pub text_flow: Option<Box<crate::textflow::TextFlowState>>,
    /// `TextFlowContainer.NewLineContainer`: `Some(IndicatesNewParagraph)`.
    pub new_line: Option<bool>,

    // transforms
    pub trackers: Vec<Tracker>,
    pub transform_delay: f64,
    pub last_update_transforms_time: f64,
    /// `Transformable.RemoveCompletedTransforms`: inherited from the parent when added, unless `remove_completed_overridden`.
    pub remove_completed_transforms: bool,
    pub remove_completed_overridden: bool,

    // invalidation caches and per-frame work bookkeeping (see `cache.rs`: `inv`, `own_busy` live in `Tree::hot`, `di`/`ci` in `Tree::draw_cache`)
    /// `FlowContainer.layout` is invalid: the next update lays the children out again.
    pub(crate) layout_dirty: bool,
    /// `CompositeDrawable.childrenSizeDependencies` is invalid: the next update computes the auto size again.
    pub(crate) autosize_dirty: bool,
    /// Children were added: the next update checks their life.
    pub(crate) life_dirty: bool,
    /// How many children have a lifetime other than the default (their life is checked every frame).
    pub(crate) timed_children: u32,
    /// What a masking composite hands to `Scene::composite_masking_begin`, valid while the node's `INV_*` flags are clear.
    pub(crate) cmask: Option<Box<CompositeMasking>>,
    /// The glyph quads of a `Kind::Text` node (reused between frames).
    pub(crate) parts: Vec<SpriteTextPart>,
}

impl Node {
    pub fn border_colour(&self) -> ColourInfo {
        self.mask_style.as_ref().map_or_else(|| ColourInfo::from_color4(Color4::BLACK), |m| m.border_colour)
    }

    pub fn edge_effect(&self) -> EdgeEffect {
        self.mask_style.as_ref().map_or_else(EdgeEffect::default, |m| m.edge_effect)
    }

    pub(crate) fn new(kind: Kind) -> Node {
        Node {
            input_birth: 0,
            kind,
            name: String::new(),
            type_name: None,
            hit_object: None,
            parent: None,
            children: Vec::new(),
            alive: Vec::new(),
            child_id: 0,
            next_child_id: 0,
            is_alive: false,
            remove_when_not_alive: true,
            ever_alive: false,
            load_state: LoadState::NotLoaded,
            defer_child_updates: false,
            pool: 0,
            in_use: false,
            waiting_prepare: false,
            depth: 0.0,
            position: Vec2::ZERO,
            size: if kind == Kind::Box { Vec2::ONE } else { Vec2::ZERO },
            relative_position_axes: Axes::NONE,
            relative_size_axes: Axes::NONE,
            fill_mode: FillMode::Stretch,
            fill_aspect_ratio: 1.0,
            scale: Vec2::ONE,
            shear: Vec2::ZERO,
            rotation: 0.0,
            origin: Anchor::TOP_LEFT,
            custom_origin: Vec2::ZERO,
            anchor: Anchor::TOP_LEFT,
            custom_relative_anchor: Vec2::ZERO,
            margin: MarginPadding::ZERO,
            bypass_auto_size_additional: Axes::NONE,
            colour: ColourInfo::WHITE,
            alpha: 1.0,
            always_present: false,
            presence_override: None,
            blending: BlendingParameters::INHERIT,
            lifetime_start: f64::MIN,
            lifetime_end: f64::MAX,
            clock: None,
            padding: MarginPadding::ZERO,
            relative_child_size: Vec2::ONE,
            relative_child_offset: Vec2::ZERO,
            auto_size_axes: Axes::NONE,
            auto_size_duration: 0.0,
            auto_size_easing: Easing::None,
            masking: false,
            masking_smoothness: 1.0,
            corner_radius: 0.0,
            bounds_of_first_child: false,
            corner_exponent: 2.0,
            border_thickness: 0.0,
            mask_style: None,
            tooltip: None,
            buffered: None,
            direction: FillDirection::Full,
            spacing: Vec2::ZERO,
            maximum_size: Vec2::ZERO,
            layout_position: 0.0,
            sprite: None,
            text: if kind == Kind::Text { Some(Box::default()) } else { None },
            input: InputProps::DEFAULT,
            hit_test: HitTest::Contains,
            key_bindings: None,
            grid: None,
            grid_cell: false,
            triangles: None,
            path: None,
            quads: Vec::new(),
            sprite_run: None,
            circular: if kind == Kind::CircularProgress { Some(ProgressState::default()) } else { None },
            progress_glow: None,
            segmented: None,
            text_flow: None,
            new_line: None,
            trackers: Vec::new(),
            transform_delay: 0.0,
            last_update_transforms_time: 0.0,
            remove_completed_transforms: true,
            remove_completed_overridden: false,
            layout_dirty: false,
            autosize_dirty: false,
            life_dirty: false,
            timed_children: 0,
            cmask: None,
            parts: Vec::new(),
            proxy_of: None,
            proxied: false,
            masked_away: false,
            mask_last: None,
            children_mask_last: None,
            csd_invalid: false,
            always_update_children: false,
            never_masked_away: false,
            skip_masking: false,
        }
    }

    /// `Drawable.BypassAutoSizeAxes`
    pub fn bypass_auto_size_axes(&self) -> Axes {
        self.relative_position_axes | self.relative_size_axes | self.bypass_auto_size_additional
    }

    /// `Drawable.LoadState == Loaded`
    pub fn loaded(&self) -> bool {
        self.load_state == LoadState::Loaded
    }

    /// `Drawable.IsPresent` (`PoolableDrawable.IsPresent`: also while it waits for `PrepareForUse`).
    /// A `SpriteText` is only present while it has text (`SpriteText.IsPresent`).
    pub fn is_present(&self) -> bool {
        if let Some(v) = self.presence_override {
            return self.proxy_of.is_none() && v;
        }
        self.proxy_of.is_none()
            && (self.always_present
            || self.waiting_prepare
            || (self.alpha > 0.0001 && self.scale.x != 0.0 && self.scale.y != 0.0 && self.text.as_ref().is_none_or(|t| !t.text.is_empty())))
    }
}
