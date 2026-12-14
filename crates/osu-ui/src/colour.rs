//! `Color4` / `SRGBColour` / `ColourInfo` (per-corner colours) and `BlendingParameters`.

use crate::math::Vec2;

/// osuTK `Color4`: straight sRGB components, 0..1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color4 {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color4 {
    pub const WHITE: Color4 = Color4 { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const BLACK: Color4 = Color4 { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Color4 {
        Color4 { r, g, b, a }
    }

    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    /// framework: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs Color4Extensions.ToLinear
    pub fn to_linear(self) -> Color4 {
        Color4::new(to_linear(self.r), to_linear(self.g), to_linear(self.b), self.a)
    }

    /// framework: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs Color4Extensions.ToSRGB
    pub fn to_srgb(self) -> Color4 {
        Color4::new(to_srgb(self.r), to_srgb(self.g), to_srgb(self.b), self.a)
    }
}

const GAMMA: f32 = 2.4;

fn to_linear(c: f32) -> f32 {
    if c == 1.0 {
        return 1.0;
    }
    if c <= 0.04045 { c / 12.92 } else { pow_cached(&TO_LINEAR_CACHE, (c + 0.055) / 1.055, GAMMA) }
}

fn to_srgb(c: f32) -> f32 {
    if c == 1.0 {
        return 1.0;
    }
    if c < 0.0031308 { 12.92 * c } else { 1.055 * pow_cached(&TO_SRGB_CACHE, c, 1.0 / GAMMA) - 0.055 }
}

/// A memo of one component's sRGB <-> linear `powf`, keyed by its exact bit pattern, so a hit returns the
/// very bits the `powf` computes. Skin colours are constants seen at every node of every frame; an
/// interpolated component misses and overwrites its slot. One atomic word per entry (key in the high half,
/// value in the low half) publishes a result with no lock; the all-ones word is empty.
const POW_CACHE_EMPTY: u64 = u64::MAX;
static TO_LINEAR_CACHE: [std::sync::atomic::AtomicU64; 512] = [const { std::sync::atomic::AtomicU64::new(POW_CACHE_EMPTY) }; 512];
static TO_SRGB_CACHE: [std::sync::atomic::AtomicU64; 512] = [const { std::sync::atomic::AtomicU64::new(POW_CACHE_EMPTY) }; 512];

fn pow_cached(cache: &[std::sync::atomic::AtomicU64; 512], c: f32, exponent: f32) -> f32 {
    use std::sync::atomic::Ordering::Relaxed;
    let key = c.to_bits();
    if key == u32::MAX {
        return c.powf(exponent);
    }
    let slot = &cache[(key.wrapping_mul(0x9E37_79B1) >> 23) as usize];
    let packed = slot.load(Relaxed);
    if (packed >> 32) as u32 == key {
        return f32::from_bits(packed as u32);
    }
    let v = c.powf(exponent);
    slot.store(((key as u64) << 32) | v.to_bits() as u64, Relaxed);
    v
}

/// framework: osu.Framework/Graphics/Colour/SRGBColour.cs SRGBColour
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SrgbColour(pub Color4);

impl SrgbColour {
    pub const WHITE: SrgbColour = SrgbColour(Color4::WHITE);

    pub fn alpha(&self) -> f32 {
        self.0.a
    }
    fn is_white(&self) -> bool {
        self.0.r == 1.0 && self.0.g == 1.0 && self.0.b == 1.0
    }
    pub fn to_vector(&self) -> [f32; 4] {
        self.0.to_array()
    }
    pub fn from_vector(v: [f32; 4]) -> SrgbColour {
        SrgbColour(Color4::new(v[0], v[1], v[2], v[3]))
    }
    pub fn multiply_alpha(&mut self, alpha: f32) {
        self.0.a *= alpha;
    }

    /// framework: SRGBColour.operator *(SRGBColour, SRGBColour)
    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, second: SrgbColour) -> SrgbColour {
        let first = self;
        if first.is_white() {
            if first.alpha() == 1.0 {
                return second;
            }
            return SrgbColour(Color4::new(second.0.r, second.0.g, second.0.b, first.alpha() * second.alpha()));
        }
        if second.is_white() {
            if second.alpha() == 1.0 {
                return first;
            }
            return SrgbColour(Color4::new(first.0.r, first.0.g, first.0.b, first.alpha() * second.alpha()));
        }
        let a = first.0.to_linear();
        let b = second.0.to_linear();
        SrgbColour(Color4::new(a.r * b.r, a.g * b.g, a.b * b.b, a.a * b.a).to_srgb())
    }
}

/// framework: osu.Framework/Graphics/Colour/ColourInfo.cs ColourInfo
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ColourInfo {
    pub tl: SrgbColour,
    pub bl: SrgbColour,
    pub tr: SrgbColour,
    pub br: SrgbColour,
    pub has_single_colour: bool,
}

impl ColourInfo {
    pub const WHITE: ColourInfo = ColourInfo::single(SrgbColour::WHITE);

    pub const fn single(c: SrgbColour) -> ColourInfo {
        ColourInfo { tl: c, bl: c, tr: c, br: c, has_single_colour: true }
    }

    pub fn from_color4(c: Color4) -> ColourInfo {
        ColourInfo::single(SrgbColour(c))
    }

    pub fn gradient_horizontal(c1: SrgbColour, c2: SrgbColour) -> ColourInfo {
        ColourInfo { tl: c1, bl: c1, tr: c2, br: c2, has_single_colour: false }
    }

    pub fn gradient_vertical(c1: SrgbColour, c2: SrgbColour) -> ColourInfo {
        ColourInfo { tl: c1, tr: c1, bl: c2, br: c2, has_single_colour: false }
    }

    /// framework: ColourInfo.Interpolate(Vector2)
    pub fn interpolate_at(&self, i: Vec2) -> SrgbColour {
        let (tl, tr, bl, br) = (self.tl.to_vector(), self.tr.to_vector(), self.bl.to_vector(), self.br.to_vector());
        let mut o = [0.0f32; 4];
        for k in 0..4 {
            o[k] = (1.0 - i.y) * ((1.0 - i.x) * tl[k] + i.x * tr[k]) + i.y * ((1.0 - i.x) * bl[k] + i.x * br[k]);
        }
        SrgbColour::from_vector(o)
    }

    /// framework: ColourInfo.ApplyChild(ColourInfo)
    pub fn apply_child(&mut self, child: ColourInfo) {
        if !self.has_single_colour {
            self.apply_child_quad(child, [v2z(0.0, 0.0), v2z(1.0, 0.0), v2z(0.0, 1.0), v2z(1.0, 1.0)]);
            return;
        }
        if child.has_single_colour {
            self.tl = self.tl.mul(child.tl);
            self.bl = self.tl;
            self.tr = self.tl;
            self.br = self.tl;
        } else {
            self.has_single_colour = false;
            let t = self.tl;
            self.bl = child.bl.mul(t);
            self.tr = child.tr.mul(t);
            self.br = child.br.mul(t);
            self.tl = child.tl.mul(t);
        }
    }

    /// framework: ColourInfo.ApplyChild(ColourInfo, Quad); `interp` is the child's corners in the parent's
    /// 0..1 space in the order TL, TR, BL, BR.
    pub fn apply_child_quad(&mut self, child: ColourInfo, interp: [Vec2; 4]) {
        assert!(!self.has_single_colour, "ApplyChild(quad) needs a gradient parent");
        let ntl = self.interpolate_at(interp[0]).mul(child.tl);
        let ntr = self.interpolate_at(interp[1]).mul(child.tr);
        let nbl = self.interpolate_at(interp[2]).mul(child.bl);
        let nbr = self.interpolate_at(interp[3]).mul(child.br);
        self.tl = ntl;
        self.tr = ntr;
        self.bl = nbl;
        self.br = nbr;
    }

    /// framework: ColourInfo.MultiplyAlpha
    pub fn multiply_alpha(&self, alpha: f32) -> ColourInfo {
        if alpha == 1.0 {
            return *self;
        }
        if self.has_single_colour {
            let mut s = self.tl;
            s.multiply_alpha(alpha);
            return ColourInfo::single(s);
        }
        let mut r = *self;
        r.tl.multiply_alpha(alpha);
        r.bl.multiply_alpha(alpha);
        r.tr.multiply_alpha(alpha);
        r.br.multiply_alpha(alpha);
        r
    }

    /// framework: ColourInfo.Equals
    pub fn equals(&self, o: &ColourInfo) -> bool {
        if !self.has_single_colour {
            return !o.has_single_colour && self.tl == o.tl && self.tr == o.tr && self.bl == o.bl && self.br == o.br;
        }
        o.has_single_colour && self.tl == o.tl
    }
}

fn v2z(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

/// Interpolation of two sRGB colours through linear space.
/// framework: osu.Framework/Utils/Interpolation.cs GenericInterpolation.ValueAt(Color4)
pub fn lerp_color4(time: f64, start: Color4, end: Color4, start_time: f64, end_time: f64, ease: impl Fn(f64) -> f64) -> Color4 {
    if start == end {
        return start;
    }
    let current = time - start_time;
    let duration = end_time - start_time;
    if duration == 0.0 || current == 0.0 {
        return start;
    }
    let s = start.to_linear();
    let e = end.to_linear();
    let t = 0.0f32.max(1.0f32.min(ease(current / duration) as f32));
    Color4::new(s.r + t * (e.r - s.r), s.g + t * (e.g - s.g), s.b + t * (e.b - s.b), s.a + t * (e.a - s.a)).to_srgb()
}

/// framework: Interpolation GenericInterpolation.ValueAt(ColourInfo)
pub fn lerp_colour_info(time: f64, start: ColourInfo, end: ColourInfo, start_time: f64, end_time: f64, ease: impl Fn(f64) -> f64 + Copy) -> ColourInfo {
    if start.has_single_colour && end.has_single_colour {
        return ColourInfo::from_color4(lerp_color4(time, start.tl.0, end.tl.0, start_time, end_time, ease));
    }
    ColourInfo {
        tl: SrgbColour(lerp_color4(time, start.tl.0, end.tl.0, start_time, end_time, ease)),
        bl: SrgbColour(lerp_color4(time, start.bl.0, end.bl.0, start_time, end_time, ease)),
        tr: SrgbColour(lerp_color4(time, start.tr.0, end.tr.0, start_time, end_time, ease)),
        br: SrgbColour(lerp_color4(time, start.br.0, end.br.0, start_time, end_time, ease)),
        // the C# object initialiser leaves HasSingleColour false
        has_single_colour: false,
    }
}

/// `BlendingType` (the members lazer's trees use).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlendFactor {
    Inherit,
    Zero,
    One,
    SrcAlpha,
    OneMinusSrcAlpha,
}

impl BlendFactor {
    pub fn name(self) -> &'static str {
        match self {
            BlendFactor::Inherit => "Inherit",
            BlendFactor::Zero => "Zero",
            BlendFactor::One => "One",
            BlendFactor::SrcAlpha => "SrcAlpha",
            BlendFactor::OneMinusSrcAlpha => "OneMinusSrcAlpha",
        }
    }
}

/// `BlendingEquation`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlendEquation {
    Inherit,
    Add,
}

impl BlendEquation {
    pub fn name(self) -> &'static str {
        match self {
            BlendEquation::Inherit => "Inherit",
            BlendEquation::Add => "Add",
        }
    }
}

/// framework: osu.Framework/Graphics/BlendingParameters.cs BlendingParameters
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BlendingParameters {
    pub source: BlendFactor,
    pub destination: BlendFactor,
    pub source_alpha: BlendFactor,
    pub destination_alpha: BlendFactor,
    pub rgb_equation: BlendEquation,
    pub alpha_equation: BlendEquation,
}

impl BlendingParameters {
    pub const INHERIT: BlendingParameters = BlendingParameters {
        source: BlendFactor::Inherit,
        destination: BlendFactor::Inherit,
        source_alpha: BlendFactor::Inherit,
        destination_alpha: BlendFactor::Inherit,
        rgb_equation: BlendEquation::Inherit,
        alpha_equation: BlendEquation::Inherit,
    };
    pub const MIXTURE: BlendingParameters = BlendingParameters {
        source: BlendFactor::SrcAlpha,
        destination: BlendFactor::OneMinusSrcAlpha,
        source_alpha: BlendFactor::One,
        destination_alpha: BlendFactor::One,
        rgb_equation: BlendEquation::Add,
        alpha_equation: BlendEquation::Add,
    };
    pub const ADDITIVE: BlendingParameters = BlendingParameters {
        source: BlendFactor::SrcAlpha,
        destination: BlendFactor::One,
        source_alpha: BlendFactor::One,
        destination_alpha: BlendFactor::One,
        rgb_equation: BlendEquation::Add,
        alpha_equation: BlendEquation::Add,
    };
    pub const NONE: BlendingParameters = BlendingParameters {
        source: BlendFactor::One,
        destination: BlendFactor::Zero,
        source_alpha: BlendFactor::One,
        destination_alpha: BlendFactor::Zero,
        rgb_equation: BlendEquation::Add,
        alpha_equation: BlendEquation::Add,
    };

    pub fn copy_from_parent(&mut self, parent: &BlendingParameters) {
        if self.source == BlendFactor::Inherit {
            self.source = parent.source;
        }
        if self.destination == BlendFactor::Inherit {
            self.destination = parent.destination;
        }
        if self.source_alpha == BlendFactor::Inherit {
            self.source_alpha = parent.source_alpha;
        }
        if self.destination_alpha == BlendFactor::Inherit {
            self.destination_alpha = parent.destination_alpha;
        }
        if self.rgb_equation == BlendEquation::Inherit {
            self.rgb_equation = parent.rgb_equation;
        }
        if self.alpha_equation == BlendEquation::Inherit {
            self.alpha_equation = parent.alpha_equation;
        }
    }

    pub fn apply_default_to_inherited(&mut self) {
        if self.source == BlendFactor::Inherit {
            self.source = BlendFactor::SrcAlpha;
        }
        if self.destination == BlendFactor::Inherit {
            self.destination = BlendFactor::OneMinusSrcAlpha;
        }
        if self.source_alpha == BlendFactor::Inherit {
            self.source_alpha = BlendFactor::One;
        }
        if self.destination_alpha == BlendFactor::Inherit {
            self.destination_alpha = BlendFactor::One;
        }
        if self.rgb_equation == BlendEquation::Inherit {
            self.rgb_equation = BlendEquation::Add;
        }
        if self.alpha_equation == BlendEquation::Inherit {
            self.alpha_equation = BlendEquation::Add;
        }
    }
}

/// `DrawColourInfo`: the colour and the blending a drawable draws with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawColourInfo {
    pub colour: ColourInfo,
    pub blending: BlendingParameters,
}

impl DrawColourInfo {
    pub const ROOT: DrawColourInfo = DrawColourInfo { colour: ColourInfo::WHITE, blending: BlendingParameters::INHERIT };
}
