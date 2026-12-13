//! `GridContainer`.
//!
//! framework: osu.Framework/Graphics/Containers/GridContainer.cs (and `Dimension`, `GridSizeMode`)
//!
//! A grid has one internal `CellContainer` per non-empty cell, added in row-major order, each holding one content drawable. The
//! caller builds the cells with `Tree::add_grid_cell` (row-major order is the C# `layoutContent` order) and sets the dimensions
//! with `Tree::set_grid_dimensions`. The layout (`layoutCells`) runs in the grid's own update, before its children update, when
//! the grid's size changed or a cell's content changed its required size or presence (`Tree::update`).

use crate::math::*;
use crate::node::*;
use crate::tree::Tree;

/// framework: GridSizeMode
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GridSizeMode {
    Distributed,
    Relative,
    Absolute,
    AutoSize,
}

/// framework: Dimension
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Dimension {
    pub mode: GridSizeMode,
    pub size: f32,
    pub min_size: f32,
    pub max_size: f32,
}

impl Dimension {
    /// `new Dimension(mode, size, minSize, maxSize)`
    pub const fn new(mode: GridSizeMode, size: f32, min_size: f32, max_size: f32) -> Dimension {
        Dimension { mode, size, min_size, max_size }
    }

    /// `new Dimension()`
    pub const DISTRIBUTED: Dimension = Dimension::new(GridSizeMode::Distributed, 0.0, 0.0, f32::MAX);

    /// `new Dimension(GridSizeMode.AutoSize)`
    pub const AUTO_SIZE: Dimension = Dimension::new(GridSizeMode::AutoSize, 0.0, 0.0, f32::MAX);

    pub const fn with_mode(mode: GridSizeMode, size: f32) -> Dimension {
        Dimension::new(mode, size, 0.0, f32::MAX)
    }

    fn range(&self) -> f32 {
        self.max_size - self.min_size
    }
}

/// A grid's dimensions and its cells: `content[row][col]` is the content drawable, `cells[row][col]` its `CellContainer`.
#[derive(Clone, Debug, Default)]
pub struct GridState {
    pub rows: Vec<Dimension>,
    pub columns: Vec<Dimension>,
    pub content: Vec<Vec<Option<NodeId>>>,
    pub cells: Vec<Vec<Option<NodeId>>>,
    /// `cellColumns`: the widest row.
    n_cols: usize,
    measure_once: bool,
    last_measured: Option<f64>,
}

impl Tree {
    /// `GridContainer.RowDimensions` / `ColumnDimensions`
    pub fn set_grid_dimensions(&mut self, id: NodeId, rows: &[Dimension], columns: &[Dimension]) {
        let g = self.grid_mut(id);
        g.rows = rows.to_vec();
        g.columns = columns.to_vec();
        self.mark_layout(id);
    }

    fn grid_mut(&mut self, id: NodeId) -> &mut GridState {
        let n = self.n(id);
        assert!(n.kind == Kind::Grid, "not a GridContainer");
        n.grid.get_or_insert_with(Default::default)
    }

    /// Puts a drawable of `kind` into cell (`row`, `column`) of the grid: a new `CellContainer` is added to the grid and the content
    /// to the cell. Call in row-major order (framework `layoutContent` adds the non-empty cells that way). Returns the content.
    pub fn add_grid_cell(&mut self, grid: NodeId, row: usize, column: usize, kind: Kind) -> NodeId {
        let cell = self.add(grid, Kind::Container);
        self.n(cell).grid_cell = true;
        self.set_type_name(cell, "CellContainer");
        let content = self.add(cell, kind);
        let g = self.grid_mut(grid);
        while g.content.len() <= row {
            g.content.push(Vec::new());
            g.cells.push(Vec::new());
        }
        // The rectangular cells array grows to the widest row.
        g.n_cols = g.n_cols.max(column + 1);
        for row in g.content.iter_mut().chain(&mut g.cells) {
            row.resize(g.n_cols, None);
        }
        g.content[row][column] = Some(content);
        g.cells[row][column] = Some(cell);
        self.mark_layout(grid);
        content
    }

    /// A framework grid measures before its children update. For nested auto sizes,
    /// defer a second measurement on the same clock tick, but keep updating children.
    pub fn measure_grid_once_per_frame(&mut self, id: NodeId) {
        self.grid_mut(id).measure_once = true;
    }

    pub(crate) fn grid_due(&mut self, id: NodeId, clock: ClockId) -> bool {
        let now = self.clock_time(clock);
        let Some(grid) = self.n(id).grid.as_mut() else { return true };
        !grid.measure_once || grid.last_measured.replace(now) != Some(now)
    }

    /// framework: GridContainer.layoutCells
    pub(crate) fn grid_layout(&mut self, id: NodeId) {
        // the buffers are the tree's, so a layout allocates only when a grid has more cells than any before it
        let Some(g) = self.nodes[id.0 as usize].grid.as_deref() else { return };
        let mut sc = std::mem::take(&mut self.grid_scratch);
        let n_rows = g.content.len();
        let n_cols = g.n_cols;
        let draw = self.draw_size(id);
        let padding = self.nodes[id.0 as usize].padding;
        let width_span = draw.x - padding.total_horizontal();
        let height_span = draw.y - padding.total_vertical();
        self.grid_sizes_along_axis(id, Axes::X, width_span, &g.columns, n_cols, n_rows, &mut sc.widths);
        self.grid_sizes_along_axis(id, Axes::Y, height_span, &g.rows, n_rows, n_cols, &mut sc.heights);
        distribute(&g.columns, width_span, &mut sc.widths, &mut sc.entries);
        distribute(&g.rows, height_span, &mut sc.heights, &mut sc.entries);

        // X and Y of a cell are the previous cell's position plus its size, whether or not the previous cell exists in the tree
        sc.xs.clear();
        sc.xs.resize(n_cols, 0.0);
        sc.ys.clear();
        sc.ys.resize(n_rows, 0.0);
        for c in 1..n_cols {
            sc.xs[c] = sc.xs[c - 1] + sc.widths[c - 1];
        }
        for r in 1..n_rows {
            sc.ys[r] = sc.ys[r - 1] + sc.heights[r - 1];
        }
        for col in 0..n_cols {
            for row in 0..n_rows {
                let cell = self.nodes[id.0 as usize].grid.as_ref().and_then(|g| g.cells[row][col]);
                let Some(cell) = cell else { continue };
                self.set_size(cell, v2(sc.widths[col], sc.heights[row]));
                if col > 0 {
                    self.set_x(cell, sc.xs[col]);
                }
                if row > 0 {
                    self.set_y(cell, sc.ys[row]);
                }
            }
        }
        self.grid_scratch = sc;
    }

    /// framework: GridContainer.getCellSizesAlongAxis (`span_count` cells along the axis, `cross_count` along the other); the sizes go
    /// into `sizes`.
    #[allow(clippy::too_many_arguments)]
    fn grid_sizes_along_axis(&self, id: NodeId, axis: Axes, span_length: f32, dims: &[Dimension], span_count: usize, cross_count: usize, sizes: &mut Vec<f32>) {
        let g = self.nodes[id.0 as usize].grid.as_ref().expect("grid");
        sizes.clear();
        sizes.resize(span_count, 0.0);
        for i in 0..span_count {
            if i >= dims.len() {
                break;
            }
            let d = dims[i];
            match d.mode {
                GridSizeMode::Distributed => {}
                GridSizeMode::Relative => sizes[i] = d.size * span_length,
                GridSizeMode::Absolute => sizes[i] = d.size,
                GridSizeMode::AutoSize => {
                    let mut size = 0.0f32;
                    for j in 0..cross_count {
                        let cell = if axis == Axes::X { g.content[j][i] } else { g.content[i][j] };
                        let Some(cell) = cell else { continue };
                        if self.nodes[cell.0 as usize].relative_size_axes.has(axis) {
                            continue;
                        }
                        let n = &self.nodes[cell.0 as usize];
                        // shouldConsiderCell: IsAlive && IsPresent
                        let v = if n.is_alive && n.is_present() {
                            let b = self.bounding_box(cell);
                            if axis == Axes::X { b.w } else { b.h }
                        } else {
                            0.0
                        };
                        size = size.max(v);
                    }
                    sizes[i] = size;
                }
            }
            sizes[i] = sizes[i].clamp(d.min_size, d.max_size);
        }
    }
}

/// The buffers of `Tree::grid_layout`.
#[derive(Default)]
pub(crate) struct GridScratch {
    widths: Vec<f32>,
    heights: Vec<f32>,
    xs: Vec<f32>,
    ys: Vec<f32>,
    entries: Vec<(usize, Dimension)>,
}

/// framework: GridContainer.distribute (`cell_sizes` in, the distributed sizes out)
fn distribute(dimensions: &[Dimension], span_length: f32, cell_sizes: &mut [f32], entries: &mut Vec<(usize, Dimension)>) {
    // Indices of all distributed cells
    entries.clear();
    entries.extend((0..cell_sizes.len()).filter(|&i| i >= dimensions.len() || dimensions[i].mode == GridSizeMode::Distributed).map(|i| (i, if i >= dimensions.len() { Dimension::DISTRIBUTED } else { dimensions[i] })));
    let mut distribution_count = entries.len() as i32;
    // Non-distributed size: Enumerable.Sum(float) adds in double
    let required_size = cell_sizes.iter().fold(0.0f64, |a, v| a + *v as f64) as f32;
    // Distribution size for _each_ distributed cell
    let mut distribution_size = (span_length - required_size).max(0.0) / distribution_count as f32;
    // Ordering is important to maximize excess at every step (OrderBy is stable)
    entries.sort_by(|a, b| a.1.range().partial_cmp(&b.1.range()).expect("finite ranges"));
    for &(index, dim) in entries.iter() {
        // Cells start off at their minimum size, and the total size should not exceed their maximum size
        cell_sizes[index] = dim.max_size.min(dim.min_size + distribution_size);
        distribution_count -= 1;
        if distribution_count > 0 {
            distribution_size += (distribution_size - dim.range()).max(0.0) / distribution_count as f32;
        }
    }
}
