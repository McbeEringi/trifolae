use super::{Shape, Shape2, sub};

impl Shape2 {
    pub(crate) fn bounds(&self) -> ([f32; 2], [f32; 2]) {
        match self {
            Self::Circle { radius } => ([-radius; 2], [*radius; 2]),
            Self::Pie { radius, .. } | Self::Arc { radius, .. } => ([-*radius; 2], [*radius; 2]),
            Self::RoundedPie {
                rounding,
                inset_radius,
                edge_start,
                arc_end,
                ..
            } => {
                let x_extent = if arc_end[1] >= 0.0 {
                    arc_end[0]
                } else {
                    *inset_radius
                };
                let x_extent = x_extent + rounding;
                (
                    [-x_extent, edge_start[1].min(arc_end[1]) - rounding],
                    [x_extent, inset_radius + rounding],
                )
            }
            Self::Rect { half_size, .. } => ([-half_size[0], -half_size[1]], *half_size),
            Self::Polygon { points } => points.iter().fold(
                ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
                |(min, max), p| {
                    (
                        [min[0].min(p[0]), min[1].min(p[1])],
                        [max[0].max(p[0]), max[1].max(p[1])],
                    )
                },
            ),
            Self::Line { a, b, radii } => {
                let r = radii[0].max(radii[1]);
                (
                    [a[0].min(b[0]) - r, a[1].min(b[1]) - r],
                    [a[0].max(b[0]) + r, a[1].max(b[1]) + r],
                )
            }
            Self::Offset { amount, shape } => {
                let (min, max) = shape.bounds();
                let r = amount.max(0.0);
                ([min[0] - r, min[1] - r], [max[0] + r, max[1] + r])
            }
            Self::Shell { thickness, shape } => {
                let (min, max) = shape.bounds();
                let r = *thickness * 0.5;
                ([min[0] - r, min[1] - r], [max[0] + r, max[1] + r])
            }
            Self::Translate { offset, shape } => {
                let (min, max) = shape.bounds();
                (
                    [min[0] + offset[0], min[1] + offset[1]],
                    [max[0] + offset[0], max[1] + offset[1]],
                )
            }
            Self::Scale { factor, shape } => {
                let (min, max) = shape.bounds();
                let a = [min[0] * factor[0], min[1] * factor[1]];
                let b = [max[0] * factor[0], max[1] * factor[1]];
                (
                    [a[0].min(b[0]), a[1].min(b[1])],
                    [a[0].max(b[0]), a[1].max(b[1])],
                )
            }
            Self::Rotate { radians, shape } => {
                let (min, max) = shape.bounds();
                let (s, c) = radians.sin_cos();
                let corners = [
                    [min[0], min[1]],
                    [max[0], min[1]],
                    [min[0], max[1]],
                    [max[0], max[1]],
                ];
                corners.iter().fold(
                    ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
                    |(lo, hi), p| {
                        let q = [c * p[0] - s * p[1], s * p[0] + c * p[1]];
                        (
                            [lo[0].min(q[0]), lo[1].min(q[1])],
                            [hi[0].max(q[0]), hi[1].max(q[1])],
                        )
                    },
                )
            }
            Self::Matrix { matrix, shape, .. } => {
                transform_bounds2(shape.bounds(), |p| matrix_point2(*matrix, p))
            }
            Self::SmoothUnion { k, shapes } => {
                let (min, max) = union_bounds2(shapes);
                let pad = smooth_union_padding(*k, shapes.len());
                ([min[0] - pad, min[1] - pad], [max[0] + pad, max[1] + pad])
            }
            Self::SmoothDifference { k, shapes } => {
                let (min, max) = shapes.first().map_or(([0.0; 2], [0.0; 2]), Self::bounds);
                let pad = *k * 0.25;
                ([min[0] - pad, min[1] - pad], [max[0] + pad, max[1] + pad])
            }
            Self::SmoothIntersection { k, shapes } => {
                let (min, max) = intersection_bounds2(shapes);
                let pad = *k * 0.25;
                ([min[0] - pad, min[1] - pad], [max[0] + pad, max[1] + pad])
            }
            Self::Bend { shape, .. } => {
                let (min, max) = shape.bounds();
                let radius = min[0]
                    .abs()
                    .max(max[0].abs())
                    .hypot(min[1].abs().max(max[1].abs()));
                ([-radius; 2], [radius; 2])
            }
            Self::Elongate { half_length, shape } => {
                let (min, max) = shape.bounds();
                let radius = [
                    min[0].abs().max(max[0].abs()) + half_length[0],
                    min[1].abs().max(max[1].abs()) + half_length[1],
                ];
                ([-radius[0], -radius[1]], radius)
            }
            Self::MaterialColor { shape, .. }
            | Self::MaterialOpacity { shape, .. }
            | Self::MaterialRefraction { shape, .. } => shape.bounds(),
            Self::Morph { a, b, x } => morph_bounds(a.bounds(), b.bounds(), *x),
        }
    }
}

impl Shape {
    pub(crate) fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        match self {
            Shape::Sphere { center, radius, .. } => {
                (sub(*center, [*radius; 3]), add(*center, [*radius; 3]))
            }
            Shape::Box {
                center, half_size, ..
            } => (sub(*center, *half_size), add(*center, *half_size)),
            Shape::CappedCone {
                radii, z, rounding, ..
            } => {
                let radius = radii[0].max(radii[1]) + rounding;
                (
                    [-radius, -radius, z[0] - rounding],
                    [radius, radius, z[1] + rounding],
                )
            }
            Shape::Torus { center, radius, .. } => (
                sub(*center, [*radius, *radius, 0.0]),
                add(*center, [*radius, *radius, 0.0]),
            ),
            Shape::TorusKnot {
                major_radius,
                minor_radius,
                ..
            } => {
                let radial = *major_radius + *minor_radius;
                (
                    [-radial, -radial, -*minor_radius],
                    [radial, radial, *minor_radius],
                )
            }
            Shape::Line { a, b, radii, .. } => {
                let r = radii[0].max(radii[1]);
                (
                    [a[0].min(b[0]) - r, a[1].min(b[1]) - r, a[2].min(b[2]) - r],
                    [a[0].max(b[0]) + r, a[1].max(b[1]) + r, a[2].max(b[2]) + r],
                )
            }
            Shape::Extrude2 {
                profile,
                half_depth,
                ..
            } => {
                let (min, max) = profile.bounds();
                (
                    [min[0], min[1], -*half_depth],
                    [max[0], max[1], *half_depth],
                )
            }
            Shape::Revolve2 {
                profile,
                radial_offset,
                ..
            } => {
                let (min, max) = profile.bounds();
                let radius = (max[0] + radial_offset).max(0.0);
                ([-radius, -radius, min[1]], [radius, radius, max[1]])
            }
            Shape::Matrix { matrix, shape, .. } => {
                transform_bounds(shape.bounds(), |p| matrix_point(*matrix, p))
            }
            Shape::Bend { shape, .. } => {
                let (min, max) = shape.bounds();
                let radius = (0..3)
                    .map(|i| min[i].abs().max(max[i].abs()).powi(2))
                    .sum::<f32>()
                    .sqrt();
                ([-radius; 3], [radius; 3])
            }
            Shape::Elongate { half_length, shape } => {
                let (min, max) = shape.bounds();
                let radius = std::array::from_fn(|axis| {
                    min[axis].abs().max(max[axis].abs()) + half_length[axis]
                });
                ([-radius[0], -radius[1], -radius[2]], radius)
            }
            Shape::Translate { offset, shape } => {
                let (min, max) = shape.bounds();
                (add(min, *offset), add(max, *offset))
            }
            Shape::Scale { factor, shape } => transform_bounds(shape.bounds(), |p| {
                [p[0] * factor[0], p[1] * factor[1], p[2] * factor[2]]
            }),
            Shape::Rotate { degrees, shape } => {
                transform_bounds(shape.bounds(), |p| rotate_xyz_forward(p, *degrees))
            }
            Shape::Offset { amount, shape } => {
                let (min, max) = shape.bounds();
                let pad = [amount.abs(); 3];
                (sub(min, pad), add(max, pad))
            }
            Shape::Shell { thickness, shape } => {
                let (min, max) = shape.bounds();
                let pad = [*thickness * 0.5; 3];
                (sub(min, pad), add(max, pad))
            }
            Shape::MaterialColor { shape, .. }
            | Shape::MaterialOpacity { shape, .. }
            | Shape::MaterialRefraction { shape, .. } => shape.bounds(),
            Shape::SmoothUnion { k, shapes } => {
                let (min, max) = union_bounds(shapes);
                let pad = [smooth_union_padding(*k, shapes.len()); 3];
                (sub(min, pad), add(max, pad))
            }
            Shape::SmoothDifference { shapes, .. } => {
                shapes.first().map_or(([0.0; 3], [0.0; 3]), Shape::bounds)
            }
            Shape::SmoothIntersection { k, shapes } => {
                let (min, max) = intersection_bounds(shapes);
                let pad = [*k * 0.25; 3];
                (sub(min, pad), add(max, pad))
            }
            Shape::Morph { a, b, x } => morph_bounds(a.bounds(), b.bounds(), *x),
        }
    }
}

fn transform_bounds(
    bounds: ([f32; 3], [f32; 3]),
    transform: impl Fn([f32; 3]) -> [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    let (min, max) = bounds;
    let mut out_min = [f32::INFINITY; 3];
    let mut out_max = [f32::NEG_INFINITY; 3];
    for bits in 0..8 {
        let point = [
            if bits & 1 == 0 { min[0] } else { max[0] },
            if bits & 2 == 0 { min[1] } else { max[1] },
            if bits & 4 == 0 { min[2] } else { max[2] },
        ];
        let point = transform(point);
        out_min = component_min(out_min, point);
        out_max = component_max(out_max, point);
    }
    (out_min, out_max)
}

fn smooth_union_padding(k: f32, shape_count: usize) -> f32 {
    // For a common lower bound on the inputs, a left-folded smooth minimum can
    // lower the field further at each join. Work in units of k.
    let mut padding = 0.0;
    for _ in 1..shape_count {
        let remaining = 1.0 - padding;
        padding += remaining * remaining * 0.25;
    }
    padding * k.max(0.0)
}

pub(super) fn union_bounds(shapes: &[Shape]) -> ([f32; 3], [f32; 3]) {
    shapes.iter().map(Shape::bounds).fold(
        ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
        |(min, max), (shape_min, shape_max)| {
            (component_min(min, shape_min), component_max(max, shape_max))
        },
    )
}

fn intersection_bounds(shapes: &[Shape]) -> ([f32; 3], [f32; 3]) {
    shapes.iter().map(Shape::bounds).fold(
        ([f32::NEG_INFINITY; 3], [f32::INFINITY; 3]),
        |(min, max), (shape_min, shape_max)| {
            (component_max(min, shape_min), component_min(max, shape_max))
        },
    )
}

fn union_bounds2(shapes: &[Shape2]) -> ([f32; 2], [f32; 2]) {
    shapes.iter().map(Shape2::bounds).fold(
        ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
        |(min, max), (shape_min, shape_max)| {
            (
                [min[0].min(shape_min[0]), min[1].min(shape_min[1])],
                [max[0].max(shape_max[0]), max[1].max(shape_max[1])],
            )
        },
    )
}

fn intersection_bounds2(shapes: &[Shape2]) -> ([f32; 2], [f32; 2]) {
    shapes.iter().map(Shape2::bounds).fold(
        ([f32::NEG_INFINITY; 2], [f32::INFINITY; 2]),
        |(min, max), (shape_min, shape_max)| {
            (
                [min[0].max(shape_min[0]), min[1].max(shape_min[1])],
                [max[0].min(shape_max[0]), max[1].min(shape_max[1])],
            )
        },
    )
}

fn morph_bounds<const N: usize>(
    a: ([f32; N], [f32; N]),
    b: ([f32; N], [f32; N]),
    x: f32,
) -> ([f32; N], [f32; N]) {
    if x == 0.0 {
        return a;
    }
    if x == 1.0 {
        return b;
    }
    let union_min = std::array::from_fn(|axis| a.0[axis].min(b.0[axis]));
    let union_max = std::array::from_fn(|axis| a.1[axis].max(b.1[axis]));
    if (0.0..=1.0).contains(&x) {
        return (union_min, union_max);
    }

    // Extrapolating distance fields can move the zero set beyond both input
    // bounds. Expand the positively weighted shape by a conservative bound on
    // the distance between any points in the two input bounding boxes.
    let separation = (0..N)
        .map(|axis| {
            (a.0[axis] - b.1[axis])
                .abs()
                .max((a.1[axis] - b.0[axis]).abs())
                .powi(2)
        })
        .sum::<f32>()
        .sqrt();
    let (bounds, factor) = if x < 0.0 { (a, -x) } else { (b, x - 1.0) };
    let padding = separation * factor;
    (
        std::array::from_fn(|axis| bounds.0[axis] - padding),
        std::array::from_fn(|axis| bounds.1[axis] + padding),
    )
}

fn matrix_point(matrix: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    let v = [p[0], p[1], p[2], 1.0];
    let mut out = [0.0; 3];
    for row in 0..3 {
        out[row] = matrix[row][0] * v[0]
            + matrix[row][1] * v[1]
            + matrix[row][2] * v[2]
            + matrix[row][3] * v[3];
    }
    out
}

fn matrix_point2(matrix: [[f32; 3]; 3], p: [f32; 2]) -> [f32; 2] {
    [
        matrix[0][0] * p[0] + matrix[0][1] * p[1] + matrix[0][2],
        matrix[1][0] * p[0] + matrix[1][1] * p[1] + matrix[1][2],
    ]
}

fn transform_bounds2(
    bounds: ([f32; 2], [f32; 2]),
    transform: impl Fn([f32; 2]) -> [f32; 2],
) -> ([f32; 2], [f32; 2]) {
    let (min, max) = bounds;
    let corners = [
        [min[0], min[1]],
        [max[0], min[1]],
        [min[0], max[1]],
        [max[0], max[1]],
    ];
    corners.iter().fold(
        ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
        |(lo, hi), p| {
            let q = transform(*p);
            (
                [lo[0].min(q[0]), lo[1].min(q[1])],
                [hi[0].max(q[0]), hi[1].max(q[1])],
            )
        },
    )
}

fn rotate_xyz_forward(p: [f32; 3], degrees: [f32; 3]) -> [f32; 3] {
    let r = degrees.map(f32::to_radians);
    let (sx, cx) = r[0].sin_cos();
    let x = [p[0], cx * p[1] - sx * p[2], sx * p[1] + cx * p[2]];
    let (sy, cy) = r[1].sin_cos();
    let y = [cy * x[0] + sy * x[2], x[1], -sy * x[0] + cy * x[2]];
    let (sz, cz) = r[2].sin_cos();
    [cz * y[0] - sz * y[1], sz * y[0] + cz * y[1], y[2]]
}

pub(super) fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn component_min(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])]
}
fn component_max(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]
}
