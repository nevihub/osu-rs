//! Slider body meshes, built once per slider id.
//!
//! A mesh does not depend on the slider radius: vertices store the path point, an offset direction and a
//! local coordinate `q` (length of `q` = distance from the centre line in radii). The vertex shader
//! inflates the offset by the radius and an anti-aliasing margin. The mesh is a list of chunks, one per
//! path vertex (a join) followed by the segment quad that starts there, so any arc range maps to a
//! contiguous index range. The index list is `[cap discs][chunks][cap discs again]`: a range that starts at the
//! first chunk or ends at the last one can include the caps and still be one draw call.

use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct SliderVertex {
    pub p: [f32; 2],
    pub a: [f32; 2],
    pub q: [f32; 2],
    pub arc: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct SliderInst {
    /// Border colour (straight RGBA, alpha already multiplied by the slider alpha).
    pub color: [f32; 4],
    pub head: [f32; 2],
    pub tail: [f32; 2],
    pub arcs: [f32; 2],
    /// radius, depth base, depth scale, border fraction of the radius
    pub misc: [f32; 4],
    /// Body colour (same convention as `color`). Last, to match the attribute order in the pipeline.
    pub body: [f32; 4],
    /// Legacy ramp: colour at the centre line (alpha already multiplied by the slider alpha).
    pub inner: [f32; 4],
    /// Legacy ramp: shadow portion, border portion, shadow alpha, mode (1 = legacy ramp, 0 = two colours).
    pub ramp: [f32; 4],
}

/// Hasher for integer keys (ids are already well spread).
#[derive(Default)]
pub(crate) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (v ^ (v >> 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

pub(crate) type IdMap<V> = HashMap<u64, V, BuildHasherDefault<IdHasher>>;

/// Turns below this angle (radians) are filled with a wedge instead of a full disc.
const WEDGE_MAX_ANGLE: f32 = 0.2;
/// How far (in radii) a wedge's corners reach into the neighbouring segment quads.
const WEDGE_OVERLAP: f32 = 0.15;
/// Indices of the two cap discs (12), at the start of a mesh and repeated at its end.
pub(crate) const CAP_INDICES: u32 = 12;
/// Arc sentinels read by slider.wgsl.
const CAP_HEAD_ARC: f32 = 3e30;
const CAP_TAIL_ARC: f32 = -3e30;

pub(crate) struct MeshData {
    pub verts: Vec<SliderVertex>,
    pub indices: Vec<u32>,
    /// `chunk_start[i]..chunk_start[i + 1]` are the indices of chunk i; length = chunks + 1. The first chunk
    /// starts behind the leading cap discs.
    pub chunk_start: Vec<u32>,
    /// Cumulative arc length at each path vertex.
    pub arcs: Vec<f32>,
    pub pts: Vec<[f32; 2]>,
}

fn disc(m: &mut MeshData, p: [f32; 2], arc: f32) {
    let base = m.verts.len() as u32;
    for (cx, cy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        m.verts.push(SliderVertex { p, a: [cx, cy], q: [cx, cy], arc });
    }
    m.indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
}

/// Fills the gap on the outer side of a gentle turn. `d1` and `d2` are the unit directions of the two
/// segments, `side` is +1 or -1 so that `side * left normal` points to the outside of the turn.
///
/// The triangle is a little bigger than the gap: its two outer corners lie `WEDGE_OVERLAP` (in radii)
/// inside the neighbouring segment quads. Corners that touch exactly would leave a T-junction (the wedge's
/// short edge is half of a quad's long edge) and the rasteriser can drop single pixels along it. In the
/// overlap the quads' own distance is always smaller, so the overlap changes nothing visible. `q` is the
/// offset from the joint in a frame where its length is the offset in radii, so the wedge shades as a
/// round join.
fn wedge(m: &mut MeshData, p: [f32; 2], arc: f32, d1: [f32; 2], d2: [f32; 2], side: f32) {
    let n1 = [-d1[1] * side, d1[0] * side];
    let n2 = [-d2[1] * side, d2[0] * side];
    let a1 = [n1[0] - d1[0] * WEDGE_OVERLAP, n1[1] - d1[1] * WEDGE_OVERLAP];
    let a2 = [n2[0] + d2[0] * WEDGE_OVERLAP, n2[1] + d2[1] * WEDGE_OVERLAP];
    // Frame: x along n1, y along d1 (n2 has a non-negative d1 component on the outer side).
    let q = |a: [f32; 2]| [a[0] * n1[0] + a[1] * n1[1], a[0] * d1[0] + a[1] * d1[1]];
    let base = m.verts.len() as u32;
    m.verts.push(SliderVertex { p, a: [0.0, 0.0], q: [0.0, 0.0], arc });
    m.verts.push(SliderVertex { p, a: a1, q: q(a1), arc });
    m.verts.push(SliderVertex { p, a: a2, q: q(a2), arc });
    m.indices.extend_from_slice(&[base, base + 1, base + 2]);
}

fn quad(m: &mut MeshData, p0: [f32; 2], a0: f32, p1: [f32; 2], a1: f32, n: [f32; 2]) {
    let base = m.verts.len() as u32;
    let neg = [-n[0], -n[1]];
    m.verts.push(SliderVertex { p: p0, a: n, q: [0.0, 1.0], arc: a0 });
    m.verts.push(SliderVertex { p: p0, a: neg, q: [0.0, -1.0], arc: a0 });
    m.verts.push(SliderVertex { p: p1, a: n, q: [0.0, 1.0], arc: a1 });
    m.verts.push(SliderVertex { p: p1, a: neg, q: [0.0, -1.0], arc: a1 });
    m.indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
}

/// A slider body mesh made by [`tessellate_slider`], not yet in a renderer. It is `Send`: tessellate on a worker thread,
/// then hand it to [`Renderer::add_slider_meshes`](crate::Renderer::add_slider_meshes).
pub struct SliderMesh(pub(crate) MeshData);

/// Tessellates a slider path into a body mesh. Needs no renderer, so it can run on any thread. The mesh does not
/// depend on the slider radius.
pub fn tessellate_slider(points: &[[f32; 2]]) -> SliderMesh {
    SliderMesh(build_mesh(points))
}

pub(crate) fn build_mesh(points: &[[f32; 2]]) -> MeshData {
    let mut pts: Vec<[f32; 2]> = Vec::with_capacity(points.len());
    for &p in points {
        match pts.last() {
            Some(l) if (l[0] - p[0]).hypot(l[1] - p[1]) < 1e-4 => {}
            _ => pts.push(p),
        }
    }
    let mut arcs = Vec::with_capacity(pts.len());
    let mut dirs = Vec::with_capacity(pts.len());
    let mut acc = 0.0f32;
    for (i, p) in pts.iter().enumerate() {
        arcs.push(acc);
        if let Some(n) = pts.get(i + 1) {
            let (dx, dy) = (n[0] - p[0], n[1] - p[1]);
            let l = dx.hypot(dy);
            dirs.push([dx / l, dy / l]);
            acc += l;
        }
    }
    let mut m = MeshData {
        verts: Vec::new(),
        indices: Vec::new(),
        chunk_start: Vec::with_capacity(pts.len() + 1),
        arcs,
        pts,
    };
    let n = m.pts.len();
    // Two cap discs whose centres the vertex shader moves to the slider's head and tail points (the arc
    // value is a sentinel). Drawn only while the body is snaking, so the round caps are complete even when
    // the path curls back near the head.
    if n > 0 {
        disc(&mut m, [0.0, 0.0], CAP_HEAD_ARC);
        disc(&mut m, [0.0, 0.0], CAP_TAIL_ARC);
    }
    for i in 0..n {
        m.chunk_start.push(m.indices.len() as u32);
        let p = m.pts[i];
        let arc = m.arcs[i];
        if i == 0 || i == n - 1 {
            disc(&mut m, p, arc);
        } else {
            let (d1, d2) = (dirs[i - 1], dirs[i]);
            let cross = d1[0] * d2[1] - d1[1] * d2[0];
            let dot = d1[0] * d2[0] + d1[1] * d2[1];
            let angle = cross.abs().atan2(dot);
            if angle > WEDGE_MAX_ANGLE {
                disc(&mut m, p, arc);
            } else if angle > 1e-5 {
                // Left normal is (-dy, dx); the outer side of the turn is opposite to the turn direction.
                let side = if cross > 0.0 { -1.0 } else { 1.0 };
                wedge(&mut m, p, arc, d1, d2, side);
            }
        }
        if i + 1 < n {
            let d = dirs[i];
            let (p1, a1) = (m.pts[i + 1], m.arcs[i + 1]);
            quad(&mut m, p, arc, p1, a1, [-d[1], d[0]]);
        }
    }
    m.chunk_start.push(m.indices.len() as u32);
    if n > 0 {
        // The same two discs again behind the chunks (the vertices are shared).
        m.indices.extend_from_within(..CAP_INDICES as usize);
    }
    m
}

pub(crate) struct MeshEntry {
    pub vstart: u32,
    pub vcount: u32,
    pub istart: u32,
    pub icount: u32,
    pub chunk_start: Vec<u32>,
    pub arcs: Vec<f32>,
    pub pts: Vec<[f32; 2]>,
    /// Bounding box of the path points: min x, min y, max x, max y.
    pub bounds: [f32; 4],
    pub last_used: u64,
}

impl MeshEntry {
    pub fn total_len(&self) -> f32 {
        self.arcs.last().copied().unwrap_or(0.0)
    }

    pub fn point_at(&self, arc: f32) -> [f32; 2] {
        let n = self.pts.len();
        if n == 0 {
            return [0.0, 0.0];
        }
        // NaN (e.g. completion of a zero-duration slider at its start) is treated like 0.
        if arc.is_nan() || arc <= 0.0 {
            return self.pts[0];
        }
        let hi = self.arcs.partition_point(|&a| a < arc);
        if hi >= n {
            return self.pts[n - 1];
        }
        let lo = hi - 1;
        let span = self.arcs[hi] - self.arcs[lo];
        let t = if span > 0.0 { (arc - self.arcs[lo]) / span } else { 0.0 };
        let (a, b) = (self.pts[lo], self.pts[hi]);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }

    /// Index ranges (relative to the mesh) to draw for body range `i0..i1` (from `index_range`). With `caps` the two
    /// cap discs are included: in the same range when `i0..i1` starts at the first chunk or ends at the last
    /// one, else as a second range. A range of 0 length is unused.
    pub fn draw_ranges(&self, (i0, i1): (u32, u32), caps: bool) -> [(u32, u32); 2] {
        let Some(&chunks_end) = self.chunk_start.last() else { return [(0, 0); 2] };
        if !caps || self.icount <= chunks_end {
            return [(i0, i1), (0, 0)];
        }
        if i0 == CAP_INDICES {
            [(0, i1), (0, 0)]
        } else if i1 == chunks_end {
            [(i0, self.icount), (0, 0)]
        } else {
            [(i0, i1), (0, CAP_INDICES)]
        }
    }

    /// Index range (relative to the mesh) covering arc range `s0..s1` plus a margin of `r`.
    pub fn index_range(&self, s0: f32, s1: f32, r: f32) -> (u32, u32) {
        let n = self.arcs.len();
        if n == 0 {
            return (0, 0);
        }
        let lo = self.arcs[1..].partition_point(|&a| a < s0 - r);
        let hi = self.arcs.partition_point(|&a| a <= s1 + r).min(n);
        if lo >= hi {
            return (0, 0);
        }
        (self.chunk_start[lo], self.chunk_start[hi])
    }
}

/// All slider meshes in one vertex and one index buffer. CPU copy is the master; the renderer uploads
/// the part the GPU has not seen yet.
///
/// Meshes are dropped only when the arena grows past its byte budget, least recently used first, so a
/// seek or a section loop back to earlier sliders does not tessellate them again.
#[derive(Default)]
pub(crate) struct MeshArena {
    pub verts: Vec<SliderVertex>,
    pub indices: Vec<u32>,
    pub entries: IdMap<MeshEntry>,
    pub uploaded_verts: usize,
    pub uploaded_indices: usize,
    /// Meshes tessellated so far (for tests and statistics).
    pub built: u64,
    /// Bytes held by the arena: vertices, indices and the per-mesh tables.
    pub bytes: usize,
    by_age: Vec<(u64, u64)>,
    by_position: Vec<(u32, u64)>,
}

impl MeshEntry {
    fn bytes(&self) -> usize {
        self.vcount as usize * std::mem::size_of::<SliderVertex>()
            + self.icount as usize * 4
            + self.chunk_start.len() * 4
            + self.arcs.len() * 4
            + self.pts.len() * 8
    }
}

impl MeshArena {
    pub fn insert(&mut self, id: u64, points: &[[f32; 2]], frame: u64) {
        self.insert_built(id, build_mesh(points), frame);
    }

    /// Adds a mesh made by `build_mesh` (possibly on another thread).
    pub fn insert_built(&mut self, id: u64, m: MeshData, frame: u64) {
        let entry = MeshEntry {
            vstart: self.verts.len() as u32,
            vcount: m.verts.len() as u32,
            istart: self.indices.len() as u32,
            icount: m.indices.len() as u32,
            chunk_start: m.chunk_start,
            arcs: m.arcs,
            bounds: m.pts.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
                [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
            }),
            pts: m.pts,
            last_used: frame,
        };
        self.verts.extend_from_slice(&m.verts);
        self.indices.extend_from_slice(&m.indices);
        self.bytes += entry.bytes();
        self.built += 1;
        if let Some(old) = self.entries.insert(id, entry) {
            // Same id again (cannot happen through the builder): its old slot stays as dead space until compaction.
            self.bytes = self.bytes.saturating_sub(old.bytes());
        }
    }

    /// Drops every mesh. The vectors keep their capacity; the GPU buffers are rewritten from the start by the next upload.
    pub fn clear(&mut self) {
        self.verts.clear();
        self.indices.clear();
        self.entries.clear();
        self.bytes = 0;
        self.uploaded_verts = 0;
        self.uploaded_indices = 0;
    }

    /// When the arena holds more than `budget` bytes, drops least recently used meshes until it holds at most
    /// half of that, and compacts the buffers in place (no allocation once the scratch list has grown). Meshes
    /// used in frame `keep_from` or later are kept: callers draw a slider by id alone when it was drawn in the
    /// previous frame. Returns true if anything was dropped.
    pub fn evict_over_budget(&mut self, keep_from: u64, budget: usize) -> bool {
        if self.bytes <= budget {
            return false;
        }
        let target = budget / 2;
        // Oldest first.
        let mut order = std::mem::take(&mut self.by_age);
        order.clear();
        order.extend(self.entries.iter().filter(|(_, e)| e.last_used < keep_from).map(|(&id, e)| (e.last_used, id)));
        order.sort_unstable();
        let mut dropped = false;
        for &(_, id) in &order {
            if self.bytes <= target {
                break;
            }
            if let Some(e) = self.entries.remove(&id) {
                self.bytes -= e.bytes();
                dropped = true;
            }
        }
        self.by_age = order;
        if dropped {
            self.compact();
        }
        dropped
    }

    /// Moves the surviving meshes down, keeping their order, and rewinds the upload marks to the first change.
    fn compact(&mut self) {
        let mut order = std::mem::take(&mut self.by_position);
        order.clear();
        order.extend(self.entries.iter().map(|(&id, e)| (e.vstart, id)));
        order.sort_unstable();
        let (mut v, mut i) = (0usize, 0usize);
        let (mut first_v, mut first_i) = (usize::MAX, usize::MAX);
        for &(_, id) in &order {
            let e = self.entries.get_mut(&id).expect("listed entry");
            let (vs, vc, is, ic) = (e.vstart as usize, e.vcount as usize, e.istart as usize, e.icount as usize);
            if vs != v {
                first_v = first_v.min(v);
                self.verts.copy_within(vs..vs + vc, v);
                e.vstart = v as u32;
            }
            if is != i {
                first_i = first_i.min(i);
                self.indices.copy_within(is..is + ic, i);
                e.istart = i as u32;
            }
            v += vc;
            i += ic;
        }
        self.by_position = order;
        self.verts.truncate(v);
        self.indices.truncate(i);
        self.uploaded_verts = self.uploaded_verts.min(first_v);
        self.uploaded_indices = self.uploaded_indices.min(first_i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize, x0: f32) -> Vec<[f32; 2]> {
        (0..n).map(|i| [x0 + i as f32 * 10.0, 0.0]).collect()
    }

    #[test]
    fn point_at_nan_is_start() {
        let e = MeshEntry {
            vstart: 0,
            vcount: 0,
            istart: 0,
            icount: 0,
            chunk_start: vec![],
            arcs: vec![0.0, 10.0, 20.0],
            pts: vec![[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]],
            bounds: [0.0; 4],
            last_used: 0,
        };
        assert_eq!(e.point_at(f32::NAN), [0.0, 0.0]);
        assert_eq!(e.point_at(15.0), [15.0, 0.0]);
    }

    #[test]
    fn mesh_chunks_cover_all_indices() {
        let m = build_mesh(&[[0.0, 0.0], [10.0, 0.0], [20.0, 5.0], [20.0, 30.0]]);
        assert_eq!(m.chunk_start.len(), 5);
        assert_eq!(m.chunk_start[0], CAP_INDICES);
        // Cap discs in front, repeated behind the chunks.
        assert_eq!(*m.chunk_start.last().unwrap() as usize + 12, m.indices.len());
        assert_eq!(m.indices[..12], m.indices[m.indices.len() - 12..]);
        assert!((m.arcs[3] - (10.0 + 125f32.sqrt() + 25.0)).abs() < 1e-4);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.verts.len()));
    }

    #[test]
    fn single_point_is_a_disc() {
        let m = build_mesh(&[[5.0, 5.0], [5.0, 5.0]]);
        assert_eq!(m.chunk_start, vec![12, 18]);
        assert_eq!(m.indices.len(), 12 + 6 + 12);
    }

    #[test]
    fn index_range_trims_to_arc_range() {
        let mut arena = MeshArena::default();
        arena.insert(1, &line(11, 0.0), 0);
        let e = &arena.entries[&1];
        let all = e.index_range(-1e30, 1e30, 0.0);
        assert_eq!(all, (CAP_INDICES, e.icount - CAP_INDICES));
        let part = e.index_range(0.0, 35.0, 5.0);
        assert!(part.1 < e.icount - CAP_INDICES);
        assert_eq!(e.point_at(25.0), [25.0, 0.0]);
    }

    #[test]
    fn caps_join_the_body_draw_when_they_touch_an_end() {
        let mut arena = MeshArena::default();
        arena.insert(1, &line(11, 0.0), 0);
        let e = &arena.entries[&1];
        let end = e.icount - CAP_INDICES;
        // Snaking in (start at the path start): one range from the front caps to the last visible chunk.
        let head = e.index_range(-1e30, 35.0, 5.0);
        assert_eq!(e.draw_ranges(head, true), [(0, head.1), (0, 0)]);
        // Snaking out (end at the path end): one range up to the repeated caps.
        let tail = e.index_range(35.0, 1e30, 5.0);
        assert_eq!(e.draw_ranges(tail, true), [(tail.0, e.icount), (0, 0)]);
        // A piece in the middle needs the caps as a second range.
        let mid = e.index_range(30.0, 60.0, 5.0);
        assert_eq!(e.draw_ranges(mid, true), [mid, (0, CAP_INDICES)]);
        // No caps: the body range as it is.
        assert_eq!(e.draw_ranges(mid, false), [mid, (0, 0)]);
        assert_eq!(e.draw_ranges((CAP_INDICES, end), false), [(CAP_INDICES, end), (0, 0)]);
    }

    #[test]
    fn eviction_waits_for_the_budget_and_drops_the_oldest_first() {
        let mut arena = MeshArena::default();
        for id in 0..10u64 {
            arena.insert(id, &line(20, id as f32), id + 1);
        }
        let one = arena.entries[&0].bytes();
        assert_eq!(arena.bytes, one * 10);
        // Under budget: nothing happens, however old the meshes are.
        assert!(!arena.evict_over_budget(1_000_000, one * 10));
        assert_eq!(arena.entries.len(), 10);
        assert_eq!(arena.built, 10);
        // Over budget: dropped down to half, oldest (smallest last_used) first.
        let before = arena.verts.clone();
        assert!(arena.evict_over_budget(1_000_000, one * 10 - 1));
        assert_eq!(arena.entries.len(), 4);
        assert!(arena.entries.keys().all(|&id| id >= 6), "kept {:?}", arena.entries.keys().collect::<Vec<_>>());
        assert_eq!(arena.bytes, one * 4);
        assert_eq!(arena.verts.len(), before.len() * 4 / 10);
        // Survivors still point at their own vertices and indices after the move.
        for (&id, e) in &arena.entries {
            let fresh = build_mesh(&line(20, id as f32));
            assert_eq!(bytemuck::cast_slice::<_, u8>(&arena.verts[e.vstart as usize..(e.vstart + e.vcount) as usize]), bytemuck::cast_slice::<_, u8>(&fresh.verts));
            assert_eq!(&arena.indices[e.istart as usize..(e.istart + e.icount) as usize], &fresh.indices[..]);
        }
        // Uploads restart at the first moved mesh.
        assert_eq!(arena.uploaded_verts, 0);
    }

    #[test]
    fn eviction_keeps_meshes_used_this_frame() {
        let mut arena = MeshArena::default();
        arena.insert(1, &line(20, 0.0), 7);
        arena.insert(2, &line(20, 1.0), 7);
        // Both are used in frame 7 (the newest to keep): nothing may go, even over budget.
        assert!(!arena.evict_over_budget(7, 1));
        assert_eq!(arena.entries.len(), 2);
    }
}
