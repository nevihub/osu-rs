//! Piecewise-linear approximation of slider curves.
//!
//! lazer: osu-framework `osu.Framework/Utils/PathApproximator.cs` and
//! `CircularArcProperties.cs` (tag 2026.1124.0). The order of float operations
//! follows the C# source so results match to the last digit.

use crate::vec2::Vec2;

const BEZIER_TOLERANCE: f32 = 0.25;
const CATMULL_DETAIL: i32 = 50;
const CIRCULAR_ARC_TOLERANCE: f32 = 0.1;

/// lazer: Precision.AlmostEquals(float, float) with FLOAT_EPSILON.
pub(crate) fn almost_equals_f32(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-3
}

/// lazer: Precision.AlmostEquals(double, double) with DOUBLE_EPSILON.
pub(crate) fn almost_equals_f64(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7
}

/// lazer: CircularArcProperties.
#[derive(Clone, Copy, Debug)]
pub struct CircularArcProperties {
    pub is_valid: bool,
    pub theta_start: f64,
    pub theta_range: f64,
    pub direction: f64,
    pub radius: f32,
    pub centre: Vec2,
}

impl CircularArcProperties {
    /// lazer: CircularArcProperties(ReadOnlySpan<Vector2>) for three distinct points on the arc.
    pub fn new(control_points: &[Vec2]) -> Self {
        let a = control_points[0];
        let b = control_points[1];
        let c = control_points[2];

        let invalid = CircularArcProperties {
            is_valid: false,
            theta_start: 0.0,
            theta_range: 0.0,
            direction: 0.0,
            radius: 0.0,
            centre: Vec2::ZERO,
        };

        // Degenerate triangle: give up and let the caller fall back to a stabler method.
        if almost_equals_f32(0.0, (b.y - a.y) * (c.x - a.x) - (b.x - a.x) * (c.y - a.y)) {
            return invalid;
        }

        // https://en.wikipedia.org/wiki/Circumscribed_circle#Cartesian_coordinates_2
        let d = 2.0f32 * (a.x * (b - c).y + b.x * (c - a).y + c.x * (a - b).y);
        let a_sq = a.length_squared();
        let b_sq = b.length_squared();
        let c_sq = c.length_squared();

        let centre = Vec2::new(
            a_sq * (b - c).y + b_sq * (c - a).y + c_sq * (a - b).y,
            a_sq * (c - b).x + b_sq * (a - c).x + c_sq * (b - a).x,
        ) / d;

        let d_a = a - centre;
        let d_c = c - centre;

        let radius = d_a.length();

        let theta_start = (d_a.y as f64).atan2(d_a.x as f64);
        let mut theta_end = (d_c.y as f64).atan2(d_c.x as f64);

        while theta_end < theta_start {
            theta_end += 2.0 * std::f64::consts::PI;
        }

        let mut direction = 1.0f64;
        let mut theta_range = theta_end - theta_start;

        // Decide in which direction to draw the circle, depending on which side of AC B lies.
        let mut ortho_a_to_c = c - a;
        ortho_a_to_c = Vec2::new(ortho_a_to_c.y, -ortho_a_to_c.x);

        if Vec2::dot(ortho_a_to_c, b - a) < 0.0 {
            direction = -direction;
            theta_range = 2.0 * std::f64::consts::PI - theta_range;
        }

        CircularArcProperties {
            is_valid: true,
            theta_start,
            theta_range,
            direction,
            radius,
            centre,
        }
    }

    pub fn theta_end(&self) -> f64 {
        self.theta_start + self.theta_range * self.direction
    }
}

/// Number of points lazer's circular arc approximation uses for an arc.
/// lazer: PathApproximator.CircularArcToPiecewiseLinear (amountPoints).
pub fn circular_arc_point_count(pr: &CircularArcProperties) -> i32 {
    if 2.0f32 * pr.radius <= CIRCULAR_ARC_TOLERANCE {
        2
    } else {
        let acos_arg = 1.0f32 - CIRCULAR_ARC_TOLERANCE / pr.radius;
        let n = (pr.theta_range / (2.0 * (acos_arg as f64).acos())).ceil() as i32;
        n.max(2)
    }
}

const MAX_ARC_POINTS: i32 = 1_000_000;

/// lazer: PathApproximator.CircularArcToPiecewiseLinear.
pub fn circular_arc_to_piecewise_linear(control_points: &[Vec2]) -> Vec<Vec2> {
    let pr = CircularArcProperties::new(control_points);
    if !pr.is_valid {
        return bezier_to_piecewise_linear(control_points);
    }

    let amount_points = circular_arc_point_count(&pr);
    // shortcut: lazer throws OutOfMemory for a near-collinear arc with a huge radius; SliderPath never gets here
    // (it falls back to bezier at 1000 points). Direct callers get the same bezier fallback past a million points.
    // Upgrade if a caller must see lazer's exception.
    if amount_points > MAX_ARC_POINTS {
        return bezier_to_piecewise_linear(control_points);
    }
    circular_arc_vertices(&pr, amount_points)
}

pub(crate) fn circular_arc_vertices(pr: &CircularArcProperties, amount_points: i32) -> Vec<Vec2> {
    let mut output = Vec::with_capacity(amount_points as usize);

    for i in 0..amount_points {
        let fract = i as f64 / (amount_points - 1) as f64;
        let theta = pr.theta_start + pr.direction * fract * pr.theta_range;
        let o = Vec2::new(theta.cos() as f32, theta.sin() as f32) * pr.radius;
        output.push(pr.centre + o);
    }

    output
}

/// lazer: PathApproximator.LinearToPiecewiseLinear.
pub fn linear_to_piecewise_linear(control_points: &[Vec2]) -> Vec<Vec2> {
    control_points.to_vec()
}

/// lazer: PathApproximator.BezierToPiecewiseLinear.
pub fn bezier_to_piecewise_linear(control_points: &[Vec2]) -> Vec<Vec2> {
    b_spline_to_piecewise_linear(control_points, (control_points.len() as i32 - 1).max(1))
}

/// lazer: PathApproximator.CatmullToPiecewiseLinear.
pub fn catmull_to_piecewise_linear(control_points: &[Vec2]) -> Vec<Vec2> {
    let n = control_points.len();
    let mut result = Vec::with_capacity(n.saturating_sub(1) * CATMULL_DETAIL as usize * 2);

    for i in 0..n.saturating_sub(1) {
        let v1 = if i > 0 { control_points[i - 1] } else { control_points[i] };
        let v2 = control_points[i];
        let v3 = if i < n - 1 { control_points[i + 1] } else { v2 + v2 - v1 };
        let v4 = if i < n - 2 { control_points[i + 2] } else { v3 + v3 - v2 };

        for c in 0..CATMULL_DETAIL {
            result.push(catmull_find_point(v1, v2, v3, v4, c as f32 / CATMULL_DETAIL as f32));
            result.push(catmull_find_point(v1, v2, v3, v4, (c + 1) as f32 / CATMULL_DETAIL as f32));
        }
    }

    result
}

/// lazer: PathApproximator.catmullFindPoint.
fn catmull_find_point(vec1: Vec2, vec2: Vec2, vec3: Vec2, vec4: Vec2, t: f32) -> Vec2 {
    let t2 = t * t;
    let t3 = t * t2;

    Vec2::new(
        0.5f32
            * (2.0f32 * vec2.x
                + (-vec1.x + vec3.x) * t
                + (2.0f32 * vec1.x - 5.0f32 * vec2.x + 4.0f32 * vec3.x - vec4.x) * t2
                + (-vec1.x + 3.0f32 * vec2.x - 3.0f32 * vec3.x + vec4.x) * t3),
        0.5f32
            * (2.0f32 * vec2.y
                + (-vec1.y + vec3.y) * t
                + (2.0f32 * vec1.y - 5.0f32 * vec2.y + 4.0f32 * vec3.y - vec4.y) * t2
                + (-vec1.y + 3.0f32 * vec2.y - 3.0f32 * vec3.y + vec4.y) * t3),
    )
}

/// lazer: PathApproximator.BSplineToPiecewiseLinear. `degree` must be at least 1.
pub fn b_spline_to_piecewise_linear(control_points: &[Vec2], degree: i32) -> Vec<Vec2> {
    assert!(degree >= 1, "B-spline degree must be at least 1");

    if control_points.len() < 2 {
        return control_points.to_vec();
    }

    // With fewer control points than the degree, use the minimal degree that permits a unique fit.
    let mut degree = degree.min(control_points.len() as i32 - 1);

    let mut output = Vec::new();
    let point_count = control_points.len() - 1;

    // Stack of curves not yet flat enough; segments pop in path order.
    let mut to_flatten = b_spline_to_bezier_internal(control_points, &mut degree);
    to_flatten.reverse();
    let mut free_buffers: Vec<Vec<Vec2>> = Vec::new();

    let count = degree as usize + 1;
    let mut subdivision_buffer1 = vec![Vec2::ZERO; count];
    // The same workspace holds both halves when approximating a flat leaf.
    let mut children = vec![Vec2::ZERO; 2 * count];

    while let Some(mut parent) = to_flatten.pop() {
        if bezier_is_flat_enough(&parent) {
            bezier_approximate(&parent, &mut output, &mut children, &mut subdivision_buffer1);
            free_buffers.push(parent);
            continue;
        }

        let mut right_child = free_buffers.pop().unwrap_or_else(|| vec![Vec2::ZERO; count]);
        bezier_subdivide(&parent, &mut children[..count], &mut right_child, &mut subdivision_buffer1, count);

        // Re-use the parent's buffer for the left child.
        parent[..count].copy_from_slice(&children[..count]);

        to_flatten.push(right_child);
        to_flatten.push(parent);
    }

    output.push(control_points[point_count]);
    output
}

/// lazer: PathApproximator.BSplineToBezier. Returns the Bezier control points of all knot spans in order.
pub fn b_spline_to_bezier(control_points: &[Vec2], degree: i32) -> Vec<Vec2> {
    assert!(degree >= 1, "B-spline degree must be at least 1");

    if control_points.len() < 2 {
        return control_points.to_vec();
    }

    let mut degree = degree;
    let mut segments = b_spline_to_bezier_internal(control_points, &mut degree);
    // Internal result is a stack top-first; here it is already in path order (see below).
    let mut flat = Vec::new();
    for s in segments.drain(..) {
        flat.extend(s);
    }
    flat
}

/// lazer: PathApproximator.bSplineToBezierInternal. Returns the Bezier segments in path order
/// (first element = first segment of the path).
fn b_spline_to_bezier_internal(control_points: &[Vec2], degree: &mut i32) -> Vec<Vec<Vec2>> {
    let mut result: Vec<Vec<Vec2>> = Vec::new();

    *degree = (*degree).min(control_points.len() as i32 - 1);
    let degree_u = *degree as usize;

    let point_count = control_points.len() - 1;
    let mut points = control_points.to_vec();

    if degree_u == point_count {
        // B-spline subdivision unnecessary, degenerate to single bezier.
        result.push(points);
    } else {
        // Subdivide B-spline into bezier control points at knots.
        for i in 0..(point_count - degree_u) {
            let mut sub_bezier = vec![Vec2::ZERO; degree_u + 1];
            sub_bezier[0] = points[i];

            // Destructively insert the knot degree-1 times via Boehm's algorithm.
            for j in 0..(degree_u - 1) {
                sub_bezier[j + 1] = points[i + 1];

                for k in 1..(degree_u - j) {
                    let l = k.min(point_count - degree_u - i);
                    points[i + k] = (l as f32 * points[i + k] + points[i + k + 1]) / (l + 1) as f32;
                }
            }

            sub_bezier[degree_u] = points[i + 1];
            result.push(sub_bezier);
        }

        result.push(points[(point_count - degree_u)..].to_vec());
    }

    result
}

/// lazer: PathApproximator.bezierIsFlatEnough.
fn bezier_is_flat_enough(control_points: &[Vec2]) -> bool {
    for i in 1..control_points.len().saturating_sub(1) {
        if (control_points[i - 1] - 2.0f32 * control_points[i] + control_points[i + 1]).length_squared()
            > BEZIER_TOLERANCE * BEZIER_TOLERANCE * 4.0
        {
            return false;
        }
    }

    true
}

/// lazer: PathApproximator.bezierSubdivide.
fn bezier_subdivide(control_points: &[Vec2], l: &mut [Vec2], r: &mut [Vec2], midpoints: &mut [Vec2], count: usize) {
    midpoints[..count].copy_from_slice(&control_points[..count]);

    for i in 0..count {
        l[i] = midpoints[0];
        r[count - i - 1] = midpoints[count - i - 1];

        for j in 0..(count - i - 1) {
            midpoints[j] = (midpoints[j] + midpoints[j + 1]) / 2.0;
        }
    }
}

/// lazer: PathApproximator.bezierApproximate.
fn bezier_approximate(control_points: &[Vec2], output: &mut Vec<Vec2>, children: &mut [Vec2], mid: &mut [Vec2]) {
    let count = control_points.len();
    let (left, right) = children.split_at_mut(count);
    bezier_subdivide(control_points, left, right, mid, count);
    // The two halves share their midpoint.
    children.copy_within(count + 1.., count);

    output.push(control_points[0]);

    for i in 1..(count - 1) {
        let index = 2 * i;
        let p = 0.25f32 * (children[index - 1] + 2.0f32 * children[index] + children[index + 1]);
        output.push(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn linear_is_identity() {
        let pts = [v(0.0, 0.0), v(10.0, 5.0), v(20.0, 0.0)];
        assert_eq!(linear_to_piecewise_linear(&pts), pts.to_vec());
    }

    #[test]
    fn bezier_of_straight_line_keeps_endpoints() {
        // Degree 1 bezier through two points is flat at once: [p0, p1].
        let out = bezier_to_piecewise_linear(&[v(0.0, 0.0), v(100.0, 0.0)]);
        assert_eq!(out, vec![v(0.0, 0.0), v(100.0, 0.0)]);
    }

    #[test]
    fn quadratic_bezier_hand_derived() {
        // Control points (0,0) (10,0) (10,10): second difference = (0,0)-2*(10,0)+(10,10) = (-10,10),
        // |.|^2 = 200 > 0.25 (flat threshold), so it subdivides until flat; endpoints stay exact.
        let out = bezier_to_piecewise_linear(&[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)]);
        assert_eq!(out[0], v(0.0, 0.0));
        assert_eq!(*out.last().unwrap(), v(10.0, 10.0));
        // Every point lies on the curve x = 2t - t^2 * 1... check: B(t) = (20t(1-t) + 10t^2, 10t^2).
        for p in &out {
            // Solve t from y: t = sqrt(y/10); x must equal 20t(1-t)+10t^2 = 20t - 10t^2.
            let t = (p.y / 10.0).max(0.0).sqrt();
            let x = 20.0 * t - 10.0 * t * t;
            assert!((p.x - x).abs() < 0.2, "point {:?} off curve (expected x {})", p, x);
        }
        assert!(out.len() > 3);
    }

    #[test]
    fn perfect_arc_quarter_circle() {
        // Points on the circle of radius 100 around the origin: (100,0) -> (70.71,70.71) -> (0,100).
        let r = 100.0f32;
        let h = r * std::f32::consts::FRAC_1_SQRT_2;
        let pr = CircularArcProperties::new(&[v(r, 0.0), v(h, h), v(0.0, r)]);
        assert!(pr.is_valid);
        assert!((pr.radius - 100.0).abs() < 1e-3);
        assert!(pr.centre.length() < 1e-3);
        assert!((pr.theta_range - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(pr.direction, 1.0);

        // amount = ceil(theta / (2 acos(1 - 0.1/100))) = ceil(1.5708 / (2*0.0447...)) = 18
        let n = circular_arc_point_count(&pr);
        let expect = (std::f64::consts::FRAC_PI_2 / (2.0 * (1.0f64 - 0.1f32 as f64 / 100.0).acos())).ceil() as i32;
        assert_eq!(n, expect);

        let out = circular_arc_to_piecewise_linear(&[v(r, 0.0), v(h, h), v(0.0, r)]);
        assert_eq!(out.len(), n as usize);
        assert!((out[0] - v(r, 0.0)).length() < 1e-3);
        assert!((*out.last().unwrap() - v(0.0, r)).length() < 1e-3);
        for p in &out {
            assert!((p.length() - 100.0).abs() < 1e-2);
        }
    }

    #[test]
    fn near_collinear_huge_radius_arc_does_not_abort() {
        let pts = [v(0.0, 0.0), v(100.0, 0.0005), v(200.0, 0.0)];
        let out = circular_arc_to_piecewise_linear(&pts);
        assert!(!out.is_empty() && out.len() < 1_000_001);
        let pts = [v(0.0, 0.0), v(1.0e6, 1.0), v(2.0e6, 0.0)];
        let out = circular_arc_to_piecewise_linear(&pts);
        assert!(!out.is_empty() && out.len() < 1_000_001);
        let path = crate::path::SliderPath::new(
            vec![
                crate::path::PathControlPoint::new(pts[0], Some(crate::path::PathType::PerfectCurve)),
                crate::path::PathControlPoint::new(pts[1], None),
                crate::path::PathControlPoint::new(pts[2], None),
            ],
            None,
            true,
        );
        assert!(!path.calculated_path().is_empty());
    }

    #[test]
    fn arc_direction_flips_for_clockwise_points() {
        let r = 100.0f32;
        let h = r * std::f32::consts::FRAC_1_SQRT_2;
        let pr = CircularArcProperties::new(&[v(0.0, r), v(h, h), v(r, 0.0)]);
        assert_eq!(pr.direction, -1.0);
        assert!((pr.theta_range - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn collinear_arc_is_invalid() {
        let pr = CircularArcProperties::new(&[v(0.0, 0.0), v(50.0, 0.0), v(100.0, 0.0)]);
        assert!(!pr.is_valid);
    }

    #[test]
    fn catmull_makes_two_points_per_step() {
        let pts = [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0)];
        let out = catmull_to_piecewise_linear(&pts);
        assert_eq!(out.len(), (pts.len() - 1) * 50 * 2);
        // t = 0 at the first span is exactly the second control point of the segment (v2).
        assert_eq!(out[0], v(0.0, 0.0));
        // t = 1 at the end of the first span is v3.
        assert!((out[99] - v(100.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn b_spline_degree_equal_points_is_single_bezier() {
        let pts = [v(0.0, 0.0), v(50.0, 50.0), v(100.0, 0.0)];
        let bez = b_spline_to_bezier(&pts, 2);
        assert_eq!(bez, pts.to_vec());
    }

    #[test]
    fn b_spline_degree2_splits_at_knots() {
        // Quadratic B-spline with 4 control points has 2 Bezier spans of 3 points each.
        let pts = [v(0.0, 0.0), v(30.0, 60.0), v(60.0, 60.0), v(90.0, 0.0)];
        let bez = b_spline_to_bezier(&pts, 2);
        assert_eq!(bez.len(), 6);
        assert_eq!(bez[0], pts[0]);
        // The two spans share the knot at the midpoint of the middle control segment.
        assert_eq!(bez[2], bez[3]);
        assert_eq!(bez[5], pts[3]);
        // Knot is the midpoint of (30,60) and (60,60) = (45,60) up to the clamped-end rule:
        // l = min(1, 4-1-2-0=1) = 1 -> (1*p1 + p2) / 2 = (45,60).
        assert_eq!(bez[2], v(45.0, 60.0));
    }
}
