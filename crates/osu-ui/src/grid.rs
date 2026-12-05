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
        for r in 0..g.content.len() {
            while g.content[r].len() <= column {
                g.content[r].push(None);
                g.cells[r].push(None);
            }
        }
        g.n_cols = g.n_cols.max(column + 1);
        // every row is padded to the widest one (the framework's `cells[r, c]` array is rectangular)
        let n_cols = g.n_cols;
        for r in 0..g.content.len() {
            while g.content[r].len() < n_cols {
                g.content[r].push(None);
                g.cells[r].push(None);
            }
        }
        g.content[row][column] = Some(content);
        g.cells[row][column] = Some(cell);
        self.mark_layout(grid);
        content
    }

    /// framework: GridContainer.layoutCells
    pub(crate) fn grid_layout(&mut self, id: NodeId) {
        let Some(g) = self.nodes[id.0 as usize].grid.as_deref() else { return };
        let (rows, columns) = (g.rows.clone(), g.columns.clone());
        let n_rows = g.content.len();
        let n_cols = g.n_cols;
        let draw = self.draw_size(id);
        let padding = self.nodes[id.0 as usize].padding;
        let width_span = draw.x - padding.total_horizontal();
        let height_span = draw.y - padding.total_vertical();
        let col_sizes = self.grid_sizes_along_axis(id, Axes::X, width_span, &columns, n_cols, n_rows);
        let row_sizes = self.grid_sizes_along_axis(id, Axes::Y, height_span, &rows, n_rows, n_cols);
        let widths = distribute(&columns, width_span, col_sizes);
        let heights = distribute(&rows, height_span, row_sizes);

        // X and Y of a cell are the previous cell's position plus its size, whether or not the previous cell exists in the tree
        let mut xs = vec![0.0f32; n_cols];
        let mut ys = vec![0.0f32; n_rows];
        for c in 1..n_cols {
            xs[c] = xs[c - 1] + widths[c - 1];
        }
        for r in 1..n_rows {
            ys[r] = ys[r - 1] + heights[r - 1];
        }
        for col in 0..n_cols {
            for row in 0..n_rows {
                let cell = self.nodes[id.0 as usize].grid.as_ref().and_then(|g| g.cells[row][col]);
                let Some(cell) = cell else { continue };
                self.set_size(cell, v2(widths[col], heights[row]));
                if col > 0 {
                    self.set_x(cell, xs[col]);
                }
                if row > 0 {
                    self.set_y(cell, ys[row]);
                }
            }
        }
    }

    /// framework: GridContainer.getCellSizesAlongAxis (`span_count` cells along the axis, `cross_count` along the other)
    fn grid_sizes_along_axis(&self, id: NodeId, axis: Axes, span_length: f32, dims: &[Dimension], span_count: usize, cross_count: usize) -> Vec<f32> {
        let g = self.nodes[id.0 as usize].grid.as_ref().expect("grid");
        let mut sizes = vec![0.0f32; span_count];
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
        sizes
    }
}

/// framework: GridContainer.distribute
fn distribute(dimensions: &[Dimension], span_length: f32, mut cell_sizes: Vec<f32>) -> Vec<f32> {
    // Indices of all distributed cells
    let distributed: Vec<usize> = (0..cell_sizes.len()).filter(|&i| i >= dimensions.len() || dimensions[i].mode == GridSizeMode::Distributed).collect();
    let mut entries: Vec<(usize, Dimension)> = distributed.iter().map(|&i| (i, if i >= dimensions.len() { Dimension::DISTRIBUTED } else { dimensions[i] })).collect();
    let mut distribution_count = distributed.len() as i32;
    // Non-distributed size: Enumerable.Sum(float) adds in double
    let required_size = cell_sizes.iter().fold(0.0f64, |a, v| a + *v as f64) as f32;
    // Distribution size for _each_ distributed cell
    let mut distribution_size = (span_length - required_size).max(0.0) / distribution_count as f32;
    // Ordering is important to maximize excess at every step (OrderBy is stable)
    entries.sort_by(|a, b| a.1.range().partial_cmp(&b.1.range()).expect("finite ranges"));
    for (index, dim) in entries {
        // Cells start off at their minimum size, and the total size should not exceed their maximum size
        cell_sizes[index] = dim.max_size.min(dim.min_size + distribution_size);
        distribution_count -= 1;
        if distribution_count > 0 {
            distribution_size += (distribution_size - dim.range()).max(0.0) / distribution_count as f32;
        }
    }
    cell_sizes
}
