//! Slider paths: control points, approximated curve, lengths and position lookup.
//!
//! lazer: osu.Game/Rulesets/Objects/SliderPath.cs, PathControlPoint.cs and Types/PathType.cs.
//! The path is computed once at construction (lazer computes it lazily and caches it), so
//! [`SliderPath::position_at`] never allocates.

use crate::approx::{
    almost_equals_f64, b_spline_to_piecewise_linear, catmull_to_piecewise_linear,
    circular_arc_to_piecewise_linear, linear_to_piecewise_linear, CircularArcProperties,
};
use crate::vec2::Vec2;
use std::sync::Arc;

/// lazer: PathType (spline type plus optional B-spline degree).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathType {
    Catmull,
    /// `PathType.BEZIER`: a B-spline whose degree is the number of control points minus one.
    Bezier,
    /// `PathType.BSpline(degree)`, degree at least 1.
    BSpline(i32),
    Linear,
    PerfectCurve,
}

/// lazer: PathControlPoint. `path_type` is the type of the segment starting here; `None`
/// means the point belongs to the previous segment.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PathControlPoint {
    pub position: Vec2,
    pub path_type: Option<PathType>,
}

impl PathControlPoint {
    pub const fn new(position: Vec2, path_type: Option<PathType>) -> Self {
        Self { position, path_type }
    }
}

/// The path's data, shared between clones: a `SliderPath` is immutable after construction (lazer caches its calculated path
/// the same way), so cloning one (a drawable taking its slider's path when it is created during play) is a refcount bump, not
/// four Vec copies.
#[derive(Debug)]
struct SliderPathInner {
    control_points: Vec<PathControlPoint>,
    expected_distance: Option<f64>,
    optimise_catmull: bool,
    calculated_path: Vec<Vec2>,
    cumulative_length: Vec<f64>,
    calculated_length: f64,
    segment_end_distances: Vec<f64>,
}

/// lazer: SliderPath.
#[derive(Clone, Debug)]
pub struct SliderPath {
    inner: Arc<SliderPathInner>,
}

impl SliderPath {
    /// Builds and measures a path. The slider of the osu! ruleset uses `optimise_catmull = true`.
    pub fn new(control_points: Vec<PathControlPoint>, expected_distance: Option<f64>, optimise_catmull: bool) -> Self {
        let mut inner = SliderPathInner {
            control_points,
            expected_distance,
            optimise_catmull,
            calculated_path: Vec::new(),
            cumulative_length: Vec::new(),
            calculated_length: 0.0,
            segment_end_distances: Vec::new(),
        };
        let segment_ends = inner.calculate_path();
        inner.calculate_length(&segment_ends);
        SliderPath { inner: Arc::new(inner) }
    }

    pub fn control_points(&self) -> &[PathControlPoint] {
        &self.inner.control_points
    }

    pub fn expected_distance(&self) -> Option<f64> {
        self.inner.expected_distance
    }

    /// lazer: Distance. Length after lengthening or shortening to the expected distance.
    pub fn distance(&self) -> f64 {
        self.inner.cumulative_length.last().copied().unwrap_or(0.0)
    }

    /// lazer: CalculatedDistance. Length before applying the expected distance.
    pub fn calculated_distance(&self) -> f64 {
        self.inner.calculated_length
    }

    /// lazer: CalculatedPath. Vertices after lengthening or shortening.
    ///
    /// shortcut: lazer's path is empty when there are no control points (zero-length slider, `position_at` = zero).
    /// We return one zero vertex then, which draws and plays the same, so consumers never see an empty path.
    /// Upgrade if a consumer needs the exact lazer vertex list.
    pub fn calculated_path(&self) -> &[Vec2] {
        if self.inner.calculated_path.is_empty() {
            return &[Vec2::ZERO];
        }
        &self.inner.calculated_path
    }

    /// lazer: GetSegmentEnds. Progress values at which control point segments end.
    pub fn segment_ends(&self) -> Vec<f64> {
        let d = self.distance();
        self.inner.segment_end_distances.iter().map(|e| e / d).collect()
    }

    /// Returns a new path with every control point mapped by `f` (same expected distance).
    pub fn map_control_points(&self, f: impl Fn(PathControlPoint) -> PathControlPoint) -> SliderPath {
        let pts = self.inner.control_points.iter().copied().map(f).collect();
        SliderPath::new(pts, self.inner.expected_distance, self.inner.optimise_catmull)
    }

    /// lazer: PositionAt. Position along the path for `progress` in 0..=1 (clamped), relative to
    /// the slider's start. Does not allocate.
    pub fn position_at(&self, progress: f64) -> Vec2 {
        let d = self.progress_to_distance(progress);
        self.interpolate_vertices(self.index_of_distance(d), d)
    }

    /// lazer: GetPathToProgress. Path vertices between two progress values (allocates).
    pub fn path_to_progress(&self, p0: f64, p1: f64) -> Vec<Vec2> {
        let mut path = Vec::new();
        self.path_to_progress_into(&mut path, p0, p1);
        path
    }

    /// lazer: GetPathToProgress. [`SliderPath::path_to_progress`] into the caller's buffer (cleared first); allocates only
    /// while the buffer's capacity grows.
    pub fn path_to_progress_into(&self, path: &mut Vec<Vec2>, p0: f64, p1: f64) {
        let (start, range, end) = self.progress_slice(p0, p1);
        path.clear();
        path.push(start);
        path.extend_from_slice(&self.inner.calculated_path[range]);
        path.push(end);
    }

    /// Exact representation of [`SliderPath::path_to_progress`] as `(start, lo..hi, end)` indexing `calculated_path()`.
    pub fn progress_slice(&self, p0: f64, p1: f64) -> (Vec2, std::ops::Range<usize>, Vec2) {
        let d0 = self.progress_to_distance(p0);
        let d1 = self.progress_to_distance(p1);
        let len = self.inner.calculated_path.len();
        let lo = self.inner.cumulative_length.partition_point(|&x| x < d0).min(len);
        let start = self.interpolate_vertices(lo as i32, d0);
        let hi = lo + self.inner.cumulative_length[lo..len].partition_point(|&x| x <= d1);
        let end = self.interpolate_vertices(hi as i32, d1);
        (start, lo..hi, end)
    }

    fn progress_to_distance(&self, progress: f64) -> f64 {
        progress.clamp(0.0, 1.0) * self.distance()
    }

    /// lazer: indexOfDistance, i.e. `List<double>.BinarySearch` with the complement on a miss.
    /// The loop is .NET's, so equal neighbours resolve to the same index as in lazer.
    fn index_of_distance(&self, d: f64) -> i32 {
        let a = &self.inner.cumulative_length;
        let mut lo: i32 = 0;
        let mut hi: i32 = a.len() as i32 - 1;
        while lo <= hi {
            let i = lo + ((hi - lo) >> 1);
            let c = a[i as usize].total_cmp(&d);
            match c {
                std::cmp::Ordering::Equal => return i,
                std::cmp::Ordering::Less => lo = i + 1,
                std::cmp::Ordering::Greater => hi = i - 1,
            }
        }
        lo
    }

    /// lazer: interpolateVertices.
    fn interpolate_vertices(&self, i: i32, d: f64) -> Vec2 {
        let path = &self.inner.calculated_path;
        if path.is_empty() {
            return Vec2::ZERO;
        }

        if i <= 0 {
            return path[0];
        }
        if i as usize >= path.len() {
            return path[path.len() - 1];
        }

        let i = i as usize;
        let p0 = path[i - 1];
        let p1 = path[i];

        let d0 = self.inner.cumulative_length[i - 1];
        let d1 = self.inner.cumulative_length[i];

        // Avoid division by an almost-zero number in case two points are extremely close.
        if almost_equals_f64(d0, d1) {
            return p0;
        }

        let w = (d - d0) / (d1 - d0);
        p0 + (p1 - p0) * (w as f32)
    }

}

impl SliderPathInner {
    /// lazer: calculatePath. Returns the segment end indices.
    fn calculate_path(&mut self) -> Vec<usize> {
        self.calculated_path.clear();
        let mut segment_ends = Vec::new();

        if self.control_points.is_empty() {
            return segment_ends;
        }

        let vertices: Vec<Vec2> = self.control_points.iter().map(|c| c.position).collect();
        let n = self.control_points.len();
        let mut start = 0usize;
        let mut optimised_length = 0.0f64;

        for i in 0..n {
            if self.control_points[i].path_type.is_none() && i < n - 1 {
                continue;
            }

            // The current vertex ends the segment.
            let segment_vertices = &vertices[start..=i];
            let segment_type = self.control_points[start].path_type.unwrap_or(PathType::Linear);

            if segment_vertices.len() == 1 {
                self.calculated_path.push(segment_vertices[0]);
            } else if segment_vertices.len() > 1 {
                let sub_path = calculate_sub_path(segment_vertices, segment_type, self.optimise_catmull, &mut optimised_length);

                // Skip the first vertex if it equals the last vertex of the previous segment.
                let skip_first = !self.calculated_path.is_empty()
                    && !sub_path.is_empty()
                    && *self.calculated_path.last().unwrap() == sub_path[0];

                for p in sub_path.iter().skip(usize::from(skip_first)) {
                    self.calculated_path.push(*p);
                }
            }

            if i > 0 {
                segment_ends.push(self.calculated_path.len() - 1);
            }

            start = i;
        }

        self.calculated_length = optimised_length;
        segment_ends
    }

    /// lazer: calculateLength.
    fn calculate_length(&mut self, segment_ends: &[usize]) {
        // `calculated_length` holds the optimised (removed catmull) length from calculate_path.
        let mut calculated_length = self.calculated_length;
        self.cumulative_length.clear();
        self.cumulative_length.push(0.0);

        for i in 0..self.calculated_path.len().saturating_sub(1) {
            let diff = self.calculated_path[i + 1] - self.calculated_path[i];
            calculated_length += diff.length() as f64;
            self.cumulative_length.push(calculated_length);
        }
        self.calculated_length = calculated_length;

        // Store the distances of the segment ends now, because after shortening the indices may be out of range.
        self.segment_end_distances = segment_ends.iter().map(|&e| self.cumulative_length[e]).collect();

        let Some(expected_distance) = self.expected_distance else {
            return;
        };
        if self.calculated_length == expected_distance {
            return;
        }

        // In osu-stable, if the last two path points of a slider are equal, extension is not performed.
        let n = self.calculated_path.len();
        if n >= 2 && self.calculated_path[n - 1] == self.calculated_path[n - 2] && expected_distance > self.calculated_length {
            self.cumulative_length.push(self.calculated_length);
            return;
        }

        // The last length is always incorrect.
        self.cumulative_length.pop();

        let mut path_end_index = self.calculated_path.len() as i64 - 1;

        if self.calculated_length > expected_distance {
            // The path will be shortened further: trim unnecessary lengths and their path segments.
            while self.cumulative_length.last().is_some_and(|&l| l >= expected_distance) {
                self.cumulative_length.pop();
                self.calculated_path.remove(path_end_index as usize);
                path_end_index -= 1;
            }
        }

        if path_end_index <= 0 {
            // The expected distance is negative or zero.
            self.cumulative_length.push(0.0);
            return;
        }

        let pei = path_end_index as usize;
        // The direction of the segment to shorten or lengthen.
        let dir = (self.calculated_path[pei] - self.calculated_path[pei - 1]).normalized();

        let last = self.cumulative_length.last().copied().unwrap_or(0.0);
        self.calculated_path[pei] = self.calculated_path[pei - 1] + dir * ((expected_distance - last) as f32);
        self.cumulative_length.push(expected_distance);
    }
}

/// lazer: calculateSubPath. `optimised_length` accumulates the length removed by the catmull optimisation.
fn calculate_sub_path(sub_control_points: &[Vec2], path_type: PathType, optimise_catmull: bool, optimised_length: &mut f64) -> Vec<Vec2> {
    match path_type {
        PathType::Linear => return linear_to_piecewise_linear(sub_control_points),

        PathType::PerfectCurve => 'perfect: {
            if sub_control_points.len() != 3 {
                break 'perfect;
            }

            let props = CircularArcProperties::new(sub_control_points);

            // PathApproximator reverts to B-spline itself if the arc is invalid.
            if !props.is_valid {
                break 'perfect;
            }

            // 1000 subpoints requires an arc length of at least ~120 thousand.
            let sub_points = if 2.0f32 * props.radius <= 0.1f32 {
                2
            } else {
                let acos_arg = 1.0f32 - (0.1f32 / props.radius);
                ((props.theta_range / (2.0 * (acos_arg as f64).acos())).ceil() as i32).max(2)
            };
            if sub_points >= 1000 {
                break 'perfect;
            }

            let sub_path = circular_arc_to_piecewise_linear(sub_control_points);

            // If a circular arc could not be fit, fall back to a numerically stable bezier approximation.
            if sub_path.is_empty() {
                break 'perfect;
            }

            return sub_path;
        },

        PathType::Catmull => {
            let sub_path = catmull_to_piecewise_linear(sub_control_points);

            if !optimise_catmull {
                return sub_path;
            }

            // lazer: stable keeps only piecewise segments that are 6px apart; a basic form of that is applied
            // to catmull paths so "bulbs" around identical knots go away, and the removed length is remembered.
            let mut optimised_path = Vec::with_capacity(sub_path.len());

            let mut last_start: Option<Vec2> = None;
            let mut length_removed_since_start = 0.0f64;

            for i in 0..sub_path.len() {
                let Some(ls) = last_start else {
                    optimised_path.push(sub_path[i]);
                    last_start = Some(sub_path[i]);
                    continue;
                };

                let dist_from_start = Vec2::distance(ls, sub_path[i]) as f64;
                length_removed_since_start += Vec2::distance(sub_path[i - 1], sub_path[i]) as f64;

                // See PathApproximator.catmull_detail.
                const CATMULL_DETAIL: usize = 50;
                const CATMULL_SEGMENT_LENGTH: usize = CATMULL_DETAIL * 2;

                // Either 6px from the start, the last vertex at every knot, or the end of the path.
                if dist_from_start > 6.0 || (i + 1) % CATMULL_SEGMENT_LENGTH == 0 || i == sub_path.len() - 1 {
                    optimised_path.push(sub_path[i]);
                    *optimised_length += length_removed_since_start - dist_from_start;

                    last_start = None;
                    length_removed_since_start = 0.0;
                }
            }

            return optimised_path;
        }

        PathType::Bezier | PathType::BSpline(_) => {}
    }

    let degree = match path_type {
        PathType::BSpline(d) => d,
        _ => sub_control_points.len() as i32,
    };
    b_spline_to_piecewise_linear(sub_control_points, degree)
}

/// Exposed for tests of the curve approximation: the control-point-only approximation with no length handling.
pub fn approximate_segment(points: &[Vec2], path_type: PathType, optimise_catmull: bool) -> Vec<Vec2> {
    let mut removed = 0.0;
    calculate_sub_path(points, path_type, optimise_catmull, &mut removed)
}


#[cfg(test)]
mod tests {
    use super::*;

    /// The function as it was before `path_to_progress_into` (a fresh Vec per call).
    fn old_path_to_progress(path: &SliderPath, p0: f64, p1: f64) -> Vec<Vec2> {
        let d0 = path.progress_to_distance(p0);
        let d1 = path.progress_to_distance(p1);
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < path.inner.calculated_path.len() && path.inner.cumulative_length[i] < d0 {
            i += 1;
        }
        out.push(path.interpolate_vertices(i as i32, d0));
        while i < path.inner.calculated_path.len() && path.inner.cumulative_length[i] <= d1 {
            out.push(path.inner.calculated_path[i]);
            i += 1;
        }
        out.push(path.interpolate_vertices(i as i32, d1));
        out
    }

    #[test]
    fn path_to_progress_into_matches_the_allocating_version_on_every_reference_map() {
        let dir = crate::manifest_dir().join("../../reference/maps");
        let mut sliders = 0;
        let mut buf = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("reference/maps") {
            let p = entry.expect("entry").path();
            if p.extension().and_then(|e| e.to_str()) != Some("osu") {
                continue;
            }
            let map = crate::load_playable(&std::fs::read(&p).expect("map"), &crate::Mods::none()).expect("map loads");
            for o in &map.objects {
                let crate::HitObjectKind::Slider(s) = &o.kind else { continue };
                sliders += 1;
                for (p0, p1) in [(0.0, 1.0), (0.0, 0.3), (0.25, 0.75), (0.9, 1.0), (0.5, 0.5), (-0.2, 1.4)] {
                    let old = old_path_to_progress(&s.path, p0, p1);
                    s.path.path_to_progress_into(&mut buf, p0, p1);
                    assert_eq!(buf, old, "{} {p0}..{p1}", p.display());
                    assert_eq!(s.path.path_to_progress(p0, p1), old);
                }
            }
        }
        assert!(sliders > 100, "only {sliders} sliders compared");
    }

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    fn linear(points: &[(f32, f32)], expected: Option<f64>) -> SliderPath {
        let cps = points
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| PathControlPoint::new(v(x, y), if i == 0 { Some(PathType::Linear) } else { None }))
            .collect();
        SliderPath::new(cps, expected, true)
    }

    #[test]
    fn linear_length_and_position() {
        let p = linear(&[(0.0, 0.0), (30.0, 40.0), (30.0, 140.0)], None);
        assert_eq!(p.distance(), 150.0);
        assert_eq!(p.position_at(0.0), v(0.0, 0.0));
        assert_eq!(p.position_at(1.0), v(30.0, 140.0));
        // 75 px along = 25 px past the first vertex (50 px away) on the second leg: (30, 40 + 25).
        assert_eq!(p.position_at(0.5), v(30.0, 65.0));
        // Progress is clamped.
        assert_eq!(p.position_at(-3.0), v(0.0, 0.0));
        assert_eq!(p.position_at(7.0), v(30.0, 140.0));
    }

    #[test]
    fn expected_distance_shortens_the_path() {
        let p = linear(&[(0.0, 0.0), (100.0, 0.0)], Some(60.0));
        assert_eq!(p.distance(), 60.0);
        assert_eq!(p.calculated_distance(), 100.0);
        assert_eq!(p.position_at(1.0), v(60.0, 0.0));
        assert_eq!(p.calculated_path().last().copied(), Some(v(60.0, 0.0)));
    }

    #[test]
    fn expected_distance_lengthens_the_path() {
        let p = linear(&[(0.0, 0.0), (100.0, 0.0)], Some(130.0));
        assert_eq!(p.distance(), 130.0);
        assert_eq!(p.position_at(1.0), v(130.0, 0.0));
    }

    #[test]
    fn duplicate_final_points_block_extension() {
        // lazer: stable does not extend when the last two path points are equal.
        let p = linear(&[(0.0, 0.0), (100.0, 0.0), (100.0, 0.0)], Some(130.0));
        assert_eq!(p.distance(), 100.0);
    }

    #[test]
    fn shortening_drops_whole_segments() {
        let p = linear(&[(0.0, 0.0), (50.0, 0.0), (50.0, 50.0), (0.0, 50.0)], Some(70.0));
        assert_eq!(p.distance(), 70.0);
        assert_eq!(p.calculated_path().len(), 3);
        assert_eq!(p.position_at(1.0), v(50.0, 20.0));
    }

    #[test]
    fn empty_path_has_zero_distance() {
        let p = SliderPath::new(vec![], None, true);
        assert_eq!(p.distance(), 0.0);
        assert_eq!(p.position_at(0.5), Vec2::ZERO);
    }

    #[test]
    fn perfect_curve_arc_length() {
        // Quarter circle of radius 100: arc length = 100 * pi / 2.
        let h = 100.0 * std::f32::consts::FRAC_1_SQRT_2;
        let cps = vec![
            PathControlPoint::new(v(100.0, 0.0), Some(PathType::PerfectCurve)),
            PathControlPoint::new(v(h, h), None),
            PathControlPoint::new(v(0.0, 100.0), None),
        ];
        let p = SliderPath::new(cps, None, true);
        let exact = 100.0 * std::f64::consts::FRAC_PI_2;
        // Chord approximation is slightly shorter than the arc: within 0.05%.
        assert!(p.distance() < exact && p.distance() > exact * 0.9995, "distance {}", p.distance());
    }

    #[test]
    fn perfect_curve_with_wrong_count_is_a_bezier() {
        // Four points on a perfect curve segment fall back to the B-spline approximation.
        let cps = vec![
            PathControlPoint::new(v(0.0, 0.0), Some(PathType::PerfectCurve)),
            PathControlPoint::new(v(10.0, 10.0), None),
            PathControlPoint::new(v(20.0, 10.0), None),
            PathControlPoint::new(v(30.0, 0.0), None),
        ];
        let p = SliderPath::new(cps.clone(), None, true);
        let bez: Vec<_> = cps
            .iter()
            .enumerate()
            .map(|(i, c)| PathControlPoint::new(c.position, if i == 0 { Some(PathType::Bezier) } else { None }))
            .collect();
        let q = SliderPath::new(bez, None, true);
        assert_eq!(p.calculated_path(), q.calculated_path());
    }

    #[test]
    fn catmull_optimisation_drops_bulbs_but_keeps_length() {
        let pts = [v(0.0, 0.0), v(0.0, 0.0), v(100.0, 0.0), v(100.0, 0.0)];
        let raw = approximate_segment(&pts, PathType::Catmull, false);
        let opt = approximate_segment(&pts, PathType::Catmull, true);
        assert!(opt.len() < raw.len());
        assert_eq!(opt[0], raw[0]);
        assert_eq!(opt.last(), raw.last());

        let mk = |optimise| {
            let cps = pts
                .iter()
                .enumerate()
                .map(|(i, &p)| PathControlPoint::new(p, if i == 0 { Some(PathType::Catmull) } else { None }))
                .collect();
            SliderPath::new(cps, None, optimise)
        };
        // The optimised path remembers the removed length: both report the same total distance
        // to within the zigzag error of the dropped vertices.
        assert!((mk(true).calculated_distance() - mk(false).calculated_distance()).abs() < 1e-3);
    }

    #[test]
    fn binary_search_returns_dotnet_index_for_duplicates() {
        // cumulative = [0, 0, 10]: .NET BinarySearch for 0 probes the middle (index 1) first.
        let p = linear(&[(0.0, 0.0), (0.0, 0.0), (10.0, 0.0)], None);
        assert_eq!(p.index_of_distance(0.0), 1);
        assert_eq!(p.index_of_distance(10.0), 2);
        assert_eq!(p.index_of_distance(5.0), 2);
    }
}
