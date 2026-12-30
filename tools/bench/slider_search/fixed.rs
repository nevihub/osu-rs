// lazer: PathApproximator.BSplineToPiecewiseLinear. Same depth-first order and leaf math.
fn fixed_bezier<const N: usize, const BOTH: usize>(points: &[Vec2; N]) -> Vec<Vec2> {
    let mut output = Vec::new();
    let mut pending = Vec::new();
    let mut current = *points;
    let mut mid = [Vec2::ZERO; N];
    let mut children = [Vec2::ZERO; BOTH];
    loop {
        if bezier_is_flat_enough(&current) {
            bezier_approximate(&current, &mut output, &mut children, &mut mid);
            let Some(next) = pending.pop() else { break };
            current = next;
        } else {
            let mut left = [Vec2::ZERO; N];
            let mut right = [Vec2::ZERO; N];
            bezier_subdivide(&current, &mut left, &mut right, &mut mid, N);
            pending.push(right);
            current = left;
        }
    }
    output.push(points[N - 1]);
    output
}
