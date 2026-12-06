//! `TextFlowContainer`.
//!
//! framework: osu.Framework/Graphics/Containers/{TextFlowContainer, TextChunk, TextNewLine}.cs
//!
//! A text flow is an outer `Container` holding one `InnerFlow` (a `FillFlow` with the text layout of `TextFlowContainer.InnerFlow.
//! ComputeLayoutPositions`) whose children are one `SpriteText` per word and a `NewLineContainer` per line break. The parts are
//! created at once (the framework recreates them when the container loads, with the same result). `TextFlow` is the handle.

use crate::math::*;
use crate::node::*;
use crate::tree::Tree;

/// The class name of the wrapper `OsuTextFlowContainer.AddArbitraryDrawable` makes.
pub const ARBITRARY_DRAWABLE_WRAPPER: &str = "ArbitraryDrawableWrapper";

/// `TextFlowContainer.InnerFlow`'s own properties.
#[derive(Clone, Copy, Debug)]
pub struct TextFlowState {
    pub first_line_indent: f32,
    pub content_indent: f32,
    pub paragraph_spacing: f32,
    pub line_spacing: f32,
    pub text_anchor: Anchor,
}

impl Default for TextFlowState {
    fn default() -> Self {
        TextFlowState { first_line_indent: 0.0, content_indent: 0.0, paragraph_spacing: 0.5, line_spacing: 0.0, text_anchor: Anchor::TOP_LEFT }
    }
}

/// A `TextFlowContainer` in the tree.
#[derive(Clone, Copy, Debug)]
pub struct TextFlow {
    /// The `TextFlowContainer` itself.
    pub outer: NodeId,
    /// Its `InnerFlow`.
    pub inner: NodeId,
}

impl Tree {
    /// `new TextFlowContainer()` (`outer_type` is the class name the dump shows, e.g. `OsuTextFlowContainer`). Its flow is
    /// `AutoSizeAxes = Both`, as the constructor sets it.
    pub fn add_text_flow(&mut self, parent: NodeId, outer_type: &'static str) -> TextFlow {
        let outer = self.add(parent, Kind::Container);
        self.make_text_flow(outer, outer_type)
    }

    /// The constructor of a `TextFlowContainer` on a container that is already in the tree (a `GridContainer` cell's content).
    pub fn make_text_flow(&mut self, outer: NodeId, outer_type: &'static str) -> TextFlow {
        self.set_type_name(outer, outer_type);
        let inner = self.add(outer, Kind::FillFlow);
        self.set_type_name(inner, "InnerFlow");
        self.n(inner).text_flow = Some(Box::default());
        self.set_auto_size_axes(inner, Axes::BOTH);
        TextFlow { outer, inner }
    }

    /// `TextFlowContainer.AutoSizeAxes = ...` (also runs `setFlowSizing`)
    pub fn set_text_flow_auto_size_axes(&mut self, f: TextFlow, axes: Axes) {
        self.set_auto_size_axes(f.outer, axes);
        self.set_text_flow_sizing(f);
    }

    /// framework: TextFlowContainer.setFlowSizing
    pub fn set_text_flow_sizing(&mut self, f: TextFlow) {
        if self.node(f.outer).auto_size_axes.has(Axes::X) {
            self.set_relative_size_axes(f.inner, Axes::NONE);
            self.set_auto_size_axes(f.inner, Axes::BOTH);
        } else {
            self.set_auto_size_axes(f.inner, Axes::Y);
            self.set_relative_size_axes(f.inner, Axes::X);
        }
    }

    /// `TextFlowContainer.TextAnchor`
    pub fn set_text_anchor(&mut self, f: TextFlow, a: Anchor) {
        let st = self.n(f.inner).text_flow.as_deref_mut().expect("InnerFlow");
        if st.text_anchor == a {
            return;
        }
        st.text_anchor = a;
        self.set_anchor(f.inner, a);
        self.set_origin(f.inner, a);
        self.mark_layout(f.inner);
    }

    /// `TextFlowContainer.LineSpacing`, `ParagraphSpacing`, `FirstLineIndent`, `ContentIndent`.
    pub fn set_text_flow_spacing(&mut self, f: TextFlow, line_spacing: f32, paragraph_spacing: f32, first_line_indent: f32, content_indent: f32) {
        let st = self.n(f.inner).text_flow.as_deref_mut().expect("InnerFlow");
        st.line_spacing = line_spacing;
        st.paragraph_spacing = paragraph_spacing;
        st.first_line_indent = first_line_indent;
        st.content_indent = content_indent;
        self.mark_layout(f.inner);
    }

    /// `TextFlowContainer.AddText(text, creationParameters)`: one `SpriteText` (class name `sprite_type`) per word, each given to
    /// `init` after the container's default parameters are in (`init` plays the role of both `defaultCreationParameters` and
    /// `creationParameters`). Returns the new nodes in order.
    pub fn text_flow_add_text(&mut self, f: TextFlow, sprite_type: &'static str, text: &str, init: &mut dyn FnMut(&mut Tree, NodeId)) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut first = true;
        for line in text.split('\n') {
            if !first {
                // a new line is only added after something
                if !self.node(f.inner).children.is_empty() || !out.is_empty() {
                    out.push(self.text_flow_new_line_node(f, false));
                }
            }
            for word in split_words(line) {
                if word.is_empty() {
                    continue;
                }
                let t = self.add(f.inner, Kind::Text);
                self.set_type_name(t, sprite_type);
                init(self, t);
                self.set_text(t, &word);
                out.push(t);
            }
            first = false;
        }
        out
    }

    /// `OsuTextFlowContainer.AddArbitraryDrawable(drawable)`: the drawable is wrapped in an `ArbitraryDrawableWrapper` (a container
    /// with `AutoSizeAxes = Both`) that is one part of the flow. Returns the wrapper; the caller adds the drawable to it.
    /// lazer: OsuTextFlowContainer.AddArbitraryDrawable
    pub fn text_flow_add_arbitrary_drawable(&mut self, f: TextFlow) -> NodeId {
        let w = self.add(f.inner, Kind::Container);
        self.set_type_name(w, ARBITRARY_DRAWABLE_WRAPPER);
        self.set_auto_size_axes(w, Axes::BOTH);
        w
    }

    /// `TextFlowContainer.NewLine()` / `NewParagraph()`
    pub fn text_flow_new_line(&mut self, f: TextFlow, new_paragraph: bool) -> NodeId {
        self.text_flow_new_line_node(f, new_paragraph)
    }

    fn text_flow_new_line_node(&mut self, f: TextFlow, paragraph: bool) -> NodeId {
        let n = self.add(f.inner, Kind::Container);
        self.set_type_name(n, "NewLineContainer");
        self.n(n).new_line = Some(paragraph);
        n
    }

    /// `TextFlowContainer.Clear()`: removes every part.
    pub fn text_flow_clear(&mut self, f: TextFlow) {
        let kids: Vec<NodeId> = self.node(f.inner).children.clone();
        for k in kids {
            self.remove(k);
        }
    }

    /// framework: TextFlowContainer.InnerFlow.ComputeLayoutPositions
    pub(crate) fn compute_text_flow_positions(&mut self, id: NodeId, children: &[NodeId], out: &mut Vec<Vec2>) {
        out.clear();
        if children.is_empty() {
            return;
        }
        let (st, direction, spacing, auto, maximum, relative_child_size) = {
            let n = &self.nodes[id.0 as usize];
            (*n.text_flow.as_deref().expect("text flow"), n.direction, n.spacing, n.auto_size_axes, n.maximum_size, n.relative_child_size)
        };
        assert!(!st.text_anchor.has(Anchor::X2), "todo!(TextFlowContainer with a right TextAnchor: FlowContainer.Compare is reversed)");
        let mut max = maximum;
        if max == Vec2::ZERO {
            let s = self.child_size(id);
            max.x = if auto.has(Axes::X) { f32::INFINITY } else { s.x };
            max.y = if auto.has(Axes::Y) { f32::INFINITY } else { s.y };
        }
        let count = children.len();
        let mut layout = vec![Vec2::ZERO; count];
        let mut row_indices = vec![0usize; count];
        let mut row_widths: Vec<f32> = vec![0.0];
        let mut line_base_heights: Vec<f32> = vec![0.0];
        let mut row_height = 0.0f32;
        let mut current = Vec2::ZERO;
        let mut size = Vec2::ZERO;

        for i in 0..count {
            let c = children[i];
            let (crel, cfill, csize, cnew) = {
                let n = &self.nodes[c.0 as usize];
                (n.relative_size_axes, n.fill_mode, n.size, n.new_line)
            };
            let flow_axes = match direction {
                FillDirection::Full => Axes::BOTH,
                FillDirection::Horizontal => Axes::X,
                FillDirection::Vertical => Axes::Y,
            };
            if (crel.0 & auto.0 & flow_axes.0) != 0 && (cfill != FillMode::Fit || crel != Axes::BOTH || csize.x > relative_child_size.x || csize.y > relative_child_size.y || auto == Axes::BOTH) {
                panic!("Drawables inside a fill flow container may not have a relative size axis that the fill flow container is filling in and auto sizing for.");
            }
            assert!(self.relative_anchor_position(c) == Vec2::ZERO, "All drawables in a TextFlowContainer must not specify custom RelativeAnchorPositions. Only (0,0) is supported.");
            assert!(self.relative_origin_position(c) == Vec2::ZERO, "All drawables in a TextFlowContainer must not specify custom RelativeOriginPositions. Only (0,0) is supported.");

            if i == 0 {
                size = self.bounding_box(c).size();
                current.x = st.content_indent + st.first_line_indent;
            }
            let row_width = current.x + size.x;

            // Precision.DefinitelyBigger(rowWidth, max.X)
            if direction != FillDirection::Horizontal && (row_width - 1e-3 > max.x || direction == FillDirection::Vertical || cnew.is_some()) {
                current.x = st.content_indent;
                current.y += row_height * (1.0 + st.line_spacing);
                if let Some(paragraph) = cnew {
                    current.y += if paragraph { row_height * st.paragraph_spacing } else { 0.0 };
                }
                layout[i] = current;
                row_widths.push(current.x + size.x);
                line_base_heights.push(self.text_line_base_height(c).unwrap_or(0.0));
                row_height = 0.0;
            } else {
                layout[i] = current;
                *row_widths.last_mut().expect("row") = row_width;
                let last = line_base_heights.len() - 1;
                line_base_heights[last] = line_base_heights[last].max(self.text_line_base_height(c).unwrap_or(0.0));
            }
            row_indices[i] = row_widths.len() - 1;

            let mut stride = Vec2::ZERO;
            if i < count - 1 {
                stride = size;
                size = self.bounding_box(children[i + 1]).size();
            }
            stride = stride + spacing;
            if stride.y > row_height {
                row_height = stride.y;
            }
            current.x += stride.x;
        }

        if !max.x.is_finite() {
            let mut new_max = 0.0f32;
            for w in &row_widths {
                new_max = new_max.max(*w);
            }
            max.x = new_max;
        }
        out.reserve(count);
        for i in 0..count {
            let c = children[i];
            let mut p = layout[i];
            let row_offset_to_end = max.x - row_widths[row_indices[i]];
            if st.text_anchor.has(Anchor::X1) {
                p.x += row_offset_to_end / 2.0;
            } else if st.text_anchor.has(Anchor::X2) {
                p.x += row_offset_to_end;
            }
            if let Some(h) = self.text_line_base_height(c) {
                p.y += line_base_heights[row_indices[i]] - h;
            }
            out.push(p);
        }
    }

    /// `(c as IHasLineBaseHeight)?.LineBaseHeight`: a `SpriteText` has one (the framework throws for more than one line).
    fn text_line_base_height(&self, c: NodeId) -> Option<f32> {
        // lazer: OsuTextFlowContainer.ArbitraryDrawableWrapper.LineBaseHeight (`lineBaseHeightSource?.LineBaseHeight ?? DrawHeight`; the
        // wrapped drawables used here, `SpriteIcon`, have no `IHasLineBaseHeight`)
        if self.node(c).type_name == Some(ARBITRARY_DRAWABLE_WRAPPER) {
            return Some(self.draw_size(c).y);
        }
        let t = self.node(c).text.as_deref()?;
        Some(t.line_base_height.expect("Cannot return a LineBaseHeight from a text with more than one line."))
    }
}

/// framework: TextChunk.SplitWords
pub fn split_words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut words = Vec::new();
    let mut builder = String::new();
    for i in 0..chars.len() {
        let prev = if i > 0 { chars[i - 1] } else { ' ' };
        if i == 0
            || is_separator(prev)
            || prev.is_control()
            || is_dash_punctuation(prev)
            || prev == '/'
            || prev == '\\'
            || (is_cjk(prev) && !is_punctuation(chars[i]))
        {
            words.push(std::mem::take(&mut builder));
        }
        builder.push(chars[i]);
    }
    if !builder.is_empty() {
        words.push(builder);
    }
    words
}

fn is_cjk(c: char) -> bool {
    ('\u{2E80}'..='\u{9FFF}').contains(&c)
}

/// `char.IsSeparator`: space, line and paragraph separators (Unicode Zs, Zl, Zp).
fn is_separator(c: char) -> bool {
    matches!(c, ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

fn is_dash_punctuation(c: char) -> bool {
    matches!(c, '-' | '\u{058A}' | '\u{05BE}' | '\u{1400}' | '\u{1806}' | '\u{2010}'..='\u{2015}' | '\u{2E17}' | '\u{2E1A}' | '\u{2E3A}' | '\u{2E3B}' | '\u{2E40}' | '\u{301C}' | '\u{3030}' | '\u{30A0}' | '\u{FE31}' | '\u{FE32}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}')
}

/// `char.IsPunctuation` (ASCII punctuation and the general punctuation block; `shortcut:` other scripts' punctuation counts as not punctuation, extend when CJK text is shown)
fn is_punctuation(c: char) -> bool {
    matches!(c, '!'..='#' | '%'..='*' | ','..='/' | ':' | ';' | '?' | '@' | '['..=']' | '_' | '{' | '}' | '\u{00A1}' | '\u{00A7}' | '\u{00AB}' | '\u{00B6}' | '\u{00B7}' | '\u{00BB}' | '\u{00BF}' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{205E}' | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}' | '\u{FF01}'..='\u{FF0F}')
}
