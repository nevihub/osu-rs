//! Slider body meshes, built once per slider id.
//!
//! A mesh does not depend on the slider radius: vertices store the path point, an offset direction and a
//! local coordinate `q` (length of `q` = distance from the centre line in radii). The vertex shader
//! inflates the offset by the radius and an anti-aliasing margin. The mesh is a list of chunks, one per
//! path vertex (a join) followed by the segment quad that starts there, so any arc range maps to a
//! contiguous index range.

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
/// Arc sentinels read by slider.wgsl.
const CAP_HEAD_ARC: f32 = 3e30;
const CAP_TAIL_ARC: f32 = -3e30;

pub(crate) struct MeshData {
    pub verts: Vec<SliderVertex>,
    pub indices: Vec<u32>,
    /// `chunk_start[i]..chunk_start[i + 1]` are the indices of chunk i; length = chunks + 1.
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
    // Two cap discs whose centres the vertex shader moves to the slider's head and tail points (the arc
    // value is a sentinel). Drawn only while the body is snaking, so the round caps are complete even when
    // the path curls back near the head.
    if n > 0 {
        disc(&mut m, [0.0, 0.0], CAP_HEAD_ARC);
        disc(&mut m, [0.0, 0.0], CAP_TAIL_ARC);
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
        if arc <= 0.0 {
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

    /// Index range (relative to the mesh) of the two cap discs; empty for an empty mesh.
    pub fn cap_range(&self) -> (u32, u32) {
        match self.chunk_start.last() {
            Some(&start) if self.icount > start => (start, self.icount),
            _ => (0, 0),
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
#[derive(Default)]
pub(crate) struct MeshArena {
    pub verts: Vec<SliderVertex>,
    pub indices: Vec<u32>,
    pub entries: IdMap<MeshEntry>,
    pub uploaded_verts: usize,
    pub uploaded_indices: usize,
}

impl MeshArena {
    pub fn insert(&mut self, id: u64, points: &[[f32; 2]], frame: u64) {
        let m = build_mesh(points);
        let entry = MeshEntry {
            vstart: self.verts.len() as u32,
            vcount: m.verts.len() as u32,
            istart: self.indices.len() as u32,
            icount: m.indices.len() as u32,
            chunk_start: m.chunk_start,
            arcs: m.arcs,
            pts: m.pts,
            last_used: frame,
        };
        self.verts.extend_from_slice(&m.verts);
        self.indices.extend_from_slice(&m.indices);
        self.entries.insert(id, entry);
    }

    /// Drop meshes unused for `max_age` frames and compact the arena. Returns true if anything was dropped.
    pub fn evict(&mut self, frame: u64, max_age: u64) -> bool {
        if self.entries.values().all(|e| frame.saturating_sub(e.last_used) <= max_age) {
            return false;
        }
        self.entries.retain(|_, e| frame.saturating_sub(e.last_used) <= max_age);
        let mut verts = Vec::with_capacity(self.verts.len());
        let mut indices = Vec::with_capacity(self.indices.len());
        for e in self.entries.values_mut() {
            let v = &self.verts[e.vstart as usize..(e.vstart + e.vcount) as usize];
            let i = &self.indices[e.istart as usize..(e.istart + e.icount) as usize];
            e.vstart = verts.len() as u32;
            e.istart = indices.len() as u32;
            verts.extend_from_slice(v);
            indices.extend_from_slice(i);
        }
        self.verts = verts;
        self.indices = indices;
        self.uploaded_verts = 0;
        self.uploaded_indices = 0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_chunks_cover_all_indices() {
        let m = build_mesh(&[[0.0, 0.0], [10.0, 0.0], [20.0, 5.0], [20.0, 30.0]]);
        assert_eq!(m.chunk_start.len(), 5);
        assert_eq!(*m.chunk_start.last().unwrap() as usize + 12, m.indices.len()); // 12 = two cap discs
        assert!((m.arcs[3] - (10.0 + 125f32.sqrt() + 25.0)).abs() < 1e-4);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.verts.len()));
    }

    #[test]
    fn single_point_is_a_disc() {
        let m = build_mesh(&[[5.0, 5.0], [5.0, 5.0]]);
        assert_eq!(m.chunk_start, vec![0, 6]);
        assert_eq!(m.indices.len(), 6 + 12);
    }

    #[test]
    fn index_range_trims_to_arc_range() {
        let mut arena = MeshArena::default();
        let pts: Vec<[f32; 2]> = (0..11).map(|i| [i as f32 * 10.0, 0.0]).collect();
        arena.insert(1, &pts, 0);
        let e = &arena.entries[&1];
        let all = e.index_range(-1e30, 1e30, 0.0);
        assert_eq!(all, (0, e.cap_range().0));
        assert_eq!(e.cap_range(), (e.cap_range().0, e.icount));
        let part = e.index_range(0.0, 35.0, 5.0);
        assert!(part.1 < e.icount);
        assert_eq!(e.point_at(25.0), [25.0, 0.0]);
    }
}
