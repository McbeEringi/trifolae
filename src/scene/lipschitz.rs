use super::{Shape, Shape2, length, sub};

impl Shape2 {
    pub(super) fn distance_lipschitz_bound(&self) -> f32 {
        match self {
            Self::Line { a, b, radii } => {
                line_lipschitz_bound((a[0] - b[0]).hypot(a[1] - b[1]), radii[0], radii[1])
            }
            Self::Offset { shape, .. }
            | Self::Shell { shape, .. }
            | Self::Translate { shape, .. }
            | Self::Rotate { shape, .. } => shape.distance_lipschitz_bound(),
            Self::Scale { factor, shape } => {
                let inverse_norm = (1.0 / factor[0].abs()).max(1.0 / factor[1].abs());
                shape.distance_lipschitz_bound()
                    * factor[0].abs().min(factor[1].abs())
                    * inverse_norm
            }
            Self::Matrix {
                inverse,
                distance_scale,
                shape,
                ..
            } => {
                let inverse_norm = inverse.iter().flatten().map(|v| v * v).sum::<f32>().sqrt();
                shape.distance_lipschitz_bound() * distance_scale.abs() * inverse_norm
            }
            Self::SmoothUnion { shapes, .. }
            | Self::SmoothDifference { shapes, .. }
            | Self::SmoothIntersection { shapes, .. } => shapes
                .iter()
                .map(Self::distance_lipschitz_bound)
                .fold(1.0, f32::max),
            Self::Bend {
                amount,
                distance_scale,
                shape,
            } => {
                let (min, max) = shape.bounds();
                let radius = min[0]
                    .abs()
                    .max(max[0].abs())
                    .hypot(min[1].abs().max(max[1].abs()));
                shape.distance_lipschitz_bound()
                    * distance_scale.abs()
                    * (1.0 + amount[0].hypot(amount[1]) * radius)
            }
            Self::Elongate { shape, .. } => shape.distance_lipschitz_bound() + 1.0,
            Self::Morph { a, b, x } => {
                (1.0 - x).abs() * a.distance_lipschitz_bound()
                    + x.abs() * b.distance_lipschitz_bound()
            }
            Self::Circle { .. }
            | Self::Pie { .. }
            | Self::Rect { .. }
            | Self::Polygon { .. }
            | Self::Arc { .. } => 1.0,
        }
    }
}

impl Shape {
    // Conservative Lipschitz upper bound used to certify empty export regions.
    pub(super) fn distance_lipschitz_bound(&self) -> f32 {
        match self {
            Self::Line { a, b, radii, .. } => {
                line_lipschitz_bound(length(sub(*a, *b)), radii[0], radii[1])
            }
            Self::Extrude2 { profile, .. } => profile.distance_lipschitz_bound().max(1.0),
            Self::Revolve2 { profile, .. } => profile.distance_lipschitz_bound(),
            Self::Matrix {
                inverse,
                distance_scale,
                shape,
                ..
            } => {
                let inverse_norm = inverse.iter().flatten().map(|v| v * v).sum::<f32>().sqrt();
                shape.distance_lipschitz_bound() * distance_scale.abs() * inverse_norm
            }
            Self::Bend {
                amount,
                distance_scale,
                shape,
            } => {
                let (min, max) = shape.bounds();
                let radius = std::array::from_fn::<_, 3, _>(|i| min[i].abs().max(max[i].abs()));
                let warp_lipschitz = (0..3).fold(1.0, |scale, axis| {
                    let extent = match axis {
                        0 => radius[1].hypot(radius[2]),
                        1 => radius[0].hypot(radius[2]),
                        _ => radius[0].hypot(radius[1]),
                    };
                    scale * (1.0 + amount[axis].abs() * extent)
                });
                shape.distance_lipschitz_bound() * distance_scale.abs() * warp_lipschitz
            }
            Self::Elongate { shape, .. } => shape.distance_lipschitz_bound() + 1.0,
            Self::Translate { shape, .. }
            | Self::Rotate { shape, .. }
            | Self::Offset { shape, .. }
            | Self::Shell { shape, .. }
            | Self::MaterialColor { shape, .. }
            | Self::MaterialOpacity { shape, .. } => shape.distance_lipschitz_bound(),
            Self::Scale { factor, shape } => {
                let min_scale = factor
                    .iter()
                    .map(|value| value.abs())
                    .fold(f32::INFINITY, f32::min);
                let inverse_norm = factor
                    .iter()
                    .map(|value| 1.0 / value.abs())
                    .fold(0.0, f32::max);
                shape.distance_lipschitz_bound() * min_scale * inverse_norm
            }
            Self::SmoothUnion { shapes, .. }
            | Self::SmoothDifference { shapes, .. }
            | Self::SmoothIntersection { shapes, .. } => shapes
                .iter()
                .map(Self::distance_lipschitz_bound)
                .fold(1.0, f32::max),
            Self::Morph { a, b, x } => {
                (1.0 - x).abs() * a.distance_lipschitz_bound()
                    + x.abs() * b.distance_lipschitz_bound()
            }
            Self::Sphere { .. }
            | Self::Box { .. }
            | Self::Cylinder { .. }
            | Self::Cone { .. }
            | Self::Torus { .. }
            | Self::TorusKnot { .. }
            | Self::Minkowski { .. } => 1.0,
        }
    }
}

fn line_lipschitz_bound(length: f32, radius_a: f32, radius_b: f32) -> f32 {
    let radius_slope = (radius_a - radius_b).abs() / length.max(1.0e-8);
    if length <= 1.0e-8 || radius_slope < 1.0 {
        1.0
    } else {
        1.0 + radius_slope
    }
}
