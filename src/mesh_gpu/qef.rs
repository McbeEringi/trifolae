use super::dot;

pub(super) fn inset_smooth_corner(
    samples: &[([f32; 3], [f32; 3])],
    position: &mut [f32; 3],
    lower: &mut [f32; 3],
    upper: &mut [f32; 3],
) {
    if !(0..3).all(|axis| position[axis] == lower[axis] || position[axis] == upper[axis]) {
        return;
    }
    let normal = samples[0].1;
    if dot(normal, normal) < 0.99 || !samples.iter().all(|&(_, n)| dot(normal, n) >= 0.98) {
        return;
    }
    let dominant = (1..3).fold(0, |a, b| {
        if normal[a].abs() >= normal[b].abs() {
            a
        } else {
            b
        }
    });
    for axis in 0..3 {
        if axis != dominant {
            let inset = (upper[axis] - lower[axis]) * 0.01;
            lower[axis] += inset;
            upper[axis] -= inset;
            position[axis] = position[axis].clamp(lower[axis], upper[axis]);
        }
    }
}

pub(super) fn feature_bounds(
    samples: &[([f32; 3], [f32; 3])],
    mut lower: [f32; 3],
    mut upper: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    const NORMAL_COS_MIN: f32 = -0.85;
    const NORMAL_COS_MAX: f32 = 0.65;
    const FEATURE_SLACK: f32 = 0.30;

    let sharp = samples.iter().enumerate().any(|(i, (_, n))| {
        dot(*n, *n) > 0.5
            && samples[..i].iter().any(|(_, m)| {
                // Near-opposite normals alone do not support an intersection
                // line and may describe separate sheets in a thin part.
                dot(*m, *m) > 0.5 && (NORMAL_COS_MIN..NORMAL_COS_MAX).contains(&dot(*m, *n))
            })
    });
    if sharp {
        for i in 0..3 {
            let margin = (upper[i] - lower[i]) * FEATURE_SLACK;
            lower[i] -= margin;
            upper[i] += margin;
        }
    }
    (lower, upper)
}

pub(super) fn solve_qef(
    samples: &[([f32; 3], [f32; 3])],
    lower: [f32; 3],
    upper: [f32; 3],
) -> [f32; 3] {
    let center =
        std::array::from_fn::<_, 3, _>(|i| (f64::from(lower[i]) + f64::from(upper[i])) * 0.5);
    let lo = std::array::from_fn::<_, 3, _>(|i| f64::from(lower[i]) - center[i]);
    let hi = std::array::from_fn::<_, 3, _>(|i| f64::from(upper[i]) - center[i]);
    let dot64 = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    let mut matrix = [[0.0_f64; 4]; 3];
    for (point, normal) in samples {
        let n = normal.map(f64::from);
        let d = dot64(n, std::array::from_fn(|i| f64::from(point[i]) - center[i]));
        for i in 0..3 {
            for j in 0..3 {
                matrix[i][j] += n[i] * n[j];
            }
            matrix[i][3] += n[i] * d;
        }
    }
    for (i, row) in matrix.iter_mut().enumerate() {
        row[i] += 1.0e-6;
    }

    // Most cells have an interior minimizer. Only search the box boundary
    // when the unconstrained solution lies outside it.
    let unconstrained = solve_3x3(matrix);
    let inside = |v: [f64; 3]| (0..3).all(|i| (lo[i]..=hi[i]).contains(&v[i]));
    let solution = if inside(unconstrained) {
        unconstrained
    } else {
        let mut best = [0.0; 3];
        let mut best_error = f64::INFINITY;
        let mut consider = |v: [f64; 3]| {
            if inside(v) {
                // The additive constant in the QEF is independent of v.
                let error = (0..3)
                    .map(|i| {
                        v[i] * ((0..3).map(|j| matrix[i][j] * v[j]).sum::<f64>()
                            - 2.0 * matrix[i][3])
                    })
                    .sum::<f64>();
                if error < best_error {
                    (best, best_error) = (v, error);
                }
            }
        };
        for i in 0..3 {
            let j = (i + 1) % 3;
            let k = (i + 2) % 3;
            let (a, b, c) = (matrix[j][j], matrix[j][k], matrix[k][k]);
            let determinant = a * c - b * b;
            for bound in [lo[i], hi[i]] {
                let u = matrix[j][3] - matrix[j][i] * bound;
                let w = matrix[k][3] - matrix[k][i] * bound;
                let mut v = [0.0; 3];
                v[i] = bound;
                // Face interior: solve its 2D quadratic without clamping.
                v[j] = (c * u - b * w) / determinant;
                v[k] = (a * w - b * u) / determinant;
                consider(v);

                // Each edge is a 1D solve. Its clamp also covers corners.
                for edge in [lo[j], hi[j]] {
                    v[j] = edge;
                    v[k] = ((w - b * edge) / c).clamp(lo[k], hi[k]);
                    consider(v);
                }
                for edge in [lo[k], hi[k]] {
                    v[j] = ((u - b * edge) / a).clamp(lo[j], hi[j]);
                    v[k] = edge;
                    consider(v);
                }
            }
        }
        best
    };
    std::array::from_fn(|i| (solution[i] + center[i]) as f32)
}

fn solve_3x3(mut matrix: [[f64; 4]; 3]) -> [f64; 3] {
    for column in 0..3 {
        let pivot = (column..3)
            .max_by(|&a, &b| matrix[a][column].abs().total_cmp(&matrix[b][column].abs()))
            .unwrap();
        matrix.swap(column, pivot);
        let divisor = matrix[column][column];
        for j in column..4 {
            matrix[column][j] /= divisor;
        }
        for row in 0..3 {
            if row != column {
                let factor = matrix[row][column];
                for j in column..4 {
                    matrix[row][j] -= factor * matrix[column][j];
                }
            }
        }
    }
    std::array::from_fn(|i| matrix[i][3])
}
