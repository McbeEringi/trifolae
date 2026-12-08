use crate::sdf_map;

#[derive(Debug, Clone)]
pub(crate) enum Shape {
    Sphere {
        center: [f32; 3],
        radius: f32,
        material: Material,
    },
    Box {
        center: [f32; 3],
        half_size: [f32; 3],
        rounding: f32,
        material: Material,
    },
    Cylinder {
        center: [f32; 3],
        radius: f32,
        height: f32,
        rounding: f32,
        material: Material,
    },
    Cone {
        center: [f32; 3],
        bottom_radius: f32,
        top_radius: f32,
        height: f32,
        material: Material,
    },
    Torus {
        center: [f32; 3],
        radius: f32,
        angle: f32,
        material: Material,
    },
    #[allow(dead_code)] // Kept for later re-enabling; the Rhai API is currently disabled.
    TorusKnot {
        major_radius: f32,
        minor_radius: f32,
        winding: [i32; 2],
        material: Material,
    },
    Line {
        a: [f32; 3],
        b: [f32; 3],
        radii: [f32; 2],
        material: Material,
    },
    Extrude2 {
        profile: Box<Shape2>,
        half_depth: f32,
        material: Material,
    },
    Revolve2 {
        profile: Box<Shape2>,
        radial_offset: f32,
        material: Material,
    },
    Matrix {
        matrix: [[f32; 4]; 4],
        inverse: [[f32; 4]; 4],
        distance_scale: f32,
        shape: Box<Shape>,
    },
    Bend {
        amount: [f32; 3],
        distance_scale: f32,
        shape: Box<Shape>,
    },
    Elongate {
        half_length: [f32; 3],
        shape: Box<Shape>,
    },
    Translate {
        offset: [f32; 3],
        shape: Box<Shape>,
    },
    Scale {
        factor: [f32; 3],
        shape: Box<Shape>,
    },
    Rotate {
        degrees: [f32; 3],
        shape: Box<Shape>,
    },
    Offset {
        amount: f32,
        shape: Box<Shape>,
    },
    Shell {
        thickness: f32,
        shape: Box<Shape>,
    },
    MaterialColor {
        color: [f32; 3],
        shape: Box<Shape>,
    },
    MaterialOpacity {
        opacity: f32,
        shape: Box<Shape>,
    },
    SmoothUnion {
        k: f32,
        shapes: Vec<Shape>,
    },
    SmoothDifference {
        k: f32,
        shapes: Vec<Shape>,
    },
    SmoothIntersection {
        k: f32,
        shapes: Vec<Shape>,
    },
    Morph {
        a: Box<Shape>,
        b: Box<Shape>,
        x: f32,
    },
    Minkowski {
        planes: Vec<([f32; 3], f32)>,
        bounds: ([f32; 3], [f32; 3]),
    },
}

#[derive(Debug, Clone)]
pub(crate) enum Shape2 {
    Circle {
        radius: f32,
    },
    Pie {
        radius: f32,
        angle: f32,
    },
    Rect {
        half_size: [f32; 2],
        radii: [f32; 4],
    },
    Polygon {
        points: Vec<[f32; 2]>,
    },
    Line {
        a: [f32; 2],
        b: [f32; 2],
        radii: [f32; 2],
    },
    Arc {
        radius: f32,
        angle: f32,
    },
    Offset {
        amount: f32,
        shape: Box<Shape2>,
    },
    Shell {
        thickness: f32,
        shape: Box<Shape2>,
    },
    Translate {
        offset: [f32; 2],
        shape: Box<Shape2>,
    },
    Scale {
        factor: [f32; 2],
        shape: Box<Shape2>,
    },
    Rotate {
        radians: f32,
        shape: Box<Shape2>,
    },
    Matrix {
        matrix: [[f32; 3]; 3],
        inverse: [[f32; 3]; 3],
        distance_scale: f32,
        shape: Box<Shape2>,
    },
    SmoothUnion {
        k: f32,
        shapes: Vec<Shape2>,
    },
    SmoothDifference {
        k: f32,
        shapes: Vec<Shape2>,
    },
    SmoothIntersection {
        k: f32,
        shapes: Vec<Shape2>,
    },
    Bend {
        amount: [f32; 2],
        distance_scale: f32,
        shape: Box<Shape2>,
    },
    Elongate {
        half_length: [f32; 2],
        shape: Box<Shape2>,
    },
    Morph {
        a: Box<Shape2>,
        b: Box<Shape2>,
        x: f32,
    },
}

impl Shape2 {
    fn distance_lipschitz_bound(&self) -> f32 {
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

    fn distance(&self, p: [f32; 2]) -> f32 {
        match self {
            Self::Circle { radius } => sdf_map::circle2(p, *radius),
            Self::Pie { radius, angle } => sdf_map::pie2(p, *radius, *angle),
            Self::Rect { half_size, radii } => sdf_map::rect2(p, *half_size, *radii),
            Self::Polygon { points } => sdf_map::polygon2(p, points),
            Self::Line { a, b, radii } => sdf_map::line2(p, *a, *b, *radii),
            Self::Arc { radius, angle } => sdf_map::arc2(p, *radius, *angle),
            Self::Offset { amount, shape } => shape.distance(p) - amount,
            Self::Shell { thickness, shape } => shape.distance(p).abs() - thickness * 0.5,
            Self::Translate { offset, shape } => {
                shape.distance([p[0] - offset[0], p[1] - offset[1]])
            }
            Self::Scale { factor, shape } => {
                shape.distance([p[0] / factor[0], p[1] / factor[1]])
                    * factor[0].abs().min(factor[1].abs())
            }
            Self::Rotate { radians, shape } => {
                let (s, c) = radians.sin_cos();
                shape.distance([c * p[0] + s * p[1], -s * p[0] + c * p[1]])
            }
            Self::Matrix {
                inverse,
                distance_scale,
                shape,
                ..
            } => shape.distance(matrix_point2(*inverse, p)) * distance_scale,
            Self::SmoothUnion { k, shapes } => fold_distance2(shapes, p, *k, smooth_min),
            Self::SmoothIntersection { k, shapes } => fold_distance2(shapes, p, *k, smooth_max),
            Self::SmoothDifference { k, shapes } => {
                let mut iter = shapes.iter();
                let mut result = iter.next().map_or(f32::INFINITY, |shape| shape.distance(p));
                for shape in iter {
                    result = smooth_max(result, -shape.distance(p), *k);
                }
                result
            }
            Self::Bend {
                amount,
                distance_scale,
                shape,
            } => shape.distance(bend_point2(p, *amount)) * distance_scale,
            Self::Elongate { half_length, shape } => {
                let q = [p[0].abs() - half_length[0], p[1].abs() - half_length[1]];
                let q_signed = [p[0].signum() * q[0].max(0.0), p[1].signum() * q[1].max(0.0)];
                shape.distance(q_signed) + q[0].max(q[1]).min(0.0)
            }
            Self::Morph { a, b, x } => {
                let a = a.distance(p);
                a + (b.distance(p) - a) * x
            }
        }
    }

    fn wgsl_at(&self, p: &str) -> String {
        match self {
            Self::Circle { radius } => format!("sd_circle2(({p}), {})", f(*radius)),
            Self::Pie { radius, angle } => {
                format!("sd_pie2(({p}), {}, {})", f(*radius), f(*angle))
            }
            Self::Rect { half_size, radii } => format!(
                "sd_rect2(({p}), {}, {})",
                vec2_wgsl(*half_size),
                vec4_wgsl(*radii)
            ),
            Self::Polygon { points } => {
                let mut values = points.iter().map(|point| vec2_wgsl(*point)).collect::<Vec<_>>();
                values.resize(32, vec2_wgsl([0.0; 2]));
                format!(
                    "sd_polygon2(({p}), array<vec2<f32>, 32>({}), {}u)",
                    values.join(", "), points.len()
                )
            }
            Self::Line { a, b, radii } => format!(
                "sd_line2(({p}), {}, {}, {})",
                vec2_wgsl(*a), vec2_wgsl(*b), vec2_wgsl(*radii)
            ),
            Self::Arc { radius, angle } => {
                format!("sd_arc2(({p}), {}, {})", f(*radius), f(*angle))
            }
            Self::Offset { amount, shape } => format!("({} - {})", shape.wgsl_at(p), f(*amount)),
            Self::Shell { thickness, shape } => format!("(abs({}) - {})", shape.wgsl_at(p), f(*thickness * 0.5)),
            Self::Translate { offset, shape } => shape.wgsl_at(&format!("(({p}) - {})", vec2_wgsl(*offset))),
            Self::Scale { factor, shape } => format!("({} * {})", f(factor[0].abs().min(factor[1].abs())), shape.wgsl_at(&format!("(({p}) / {})", vec2_wgsl(*factor)))),
            Self::Rotate { radians, shape } => shape.wgsl_at(&format!("vec2<f32>(cos({}) * ({p}).x + sin({}) * ({p}).y, -sin({}) * ({p}).x + cos({}) * ({p}).y)", f(*radians), f(*radians), f(*radians), f(*radians))),
            Self::Matrix { inverse, distance_scale, shape, .. } => format!(
                "({} * {})", f(*distance_scale), shape.wgsl_at(&matrix_point2_wgsl(*inverse, p))
            ),
            Self::SmoothUnion { k, shapes } => fold_wgsl2(shapes, p, *k, "smooth_min"),
            Self::SmoothIntersection { k, shapes } => fold_wgsl2(shapes, p, *k, "smooth_max"),
            Self::SmoothDifference { k, shapes } => {
                let mut iter = shapes.iter();
                let mut result = iter.next().map_or_else(|| "1.0e20".to_owned(), |s| s.wgsl_at(p));
                for shape in iter {
                    result = format!("smooth_max({}, -({}), {})", result, shape.wgsl_at(p), f(*k));
                }
                result
            }
            Self::Bend { amount, distance_scale, shape } => format!(
                "({} * {})",
                f(*distance_scale),
                shape.wgsl_at(&format!("bend_point2(({p}), {})", vec2_wgsl(*amount)))
            ),
            Self::Elongate { half_length, shape } => {
                let q = format!("(abs(({p})) - {})", vec2_wgsl(*half_length));
                let point = format!("(sign(({p})) * max({}, vec2<f32>(0.0)))", q);
                format!(
                    "({} + min(max(({}).x, ({}).y), 0.0))",
                    shape.wgsl_at(&point),
                    q,
                    q
                )
            }
            Self::Morph { a, b, x } => {
                format!("mix({}, {}, {})", a.wgsl_at(p), b.wgsl_at(p), f(*x))
            }
        }
    }

    pub(crate) fn bounds(&self) -> ([f32; 2], [f32; 2]) {
        match self {
            Self::Circle { radius } => ([-radius; 2], [*radius; 2]),
            Self::Pie { radius, .. } | Self::Arc { radius, .. } => ([-*radius; 2], [*radius; 2]),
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
                let pad = *k * 0.25;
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
            Self::Morph { a, b, x } => morph_bounds(a.bounds(), b.bounds(), *x),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Material {
    color: [f32; 3],
    opacity: f32,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            color: [0.18, 0.62, 0.95],
            opacity: 1.0,
        }
    }
}

#[derive(Clone)]
pub struct Scene {
    shape: Shape,
}

impl Scene {
    pub(crate) fn new(shape: Shape) -> Self {
        Self { shape }
    }

    pub fn wgsl(&self) -> String {
        format!(
            "fn scene_sdf(p: vec3<f32>) -> f32 {{\n    return {};\n}}\n\
             fn scene_material(p: vec3<f32>) -> vec4<f32> {{\n    return {};\n}}",
            self.shape.wgsl(),
            self.shape.material_wgsl()
        )
    }
    pub fn distance(&self, p: [f32; 3]) -> f32 {
        self.shape.distance(p)
    }
    pub fn gradient(&self, p: [f32; 3]) -> [f32; 3] {
        let e = 0.001;
        normalize([
            self.shape.distance(add(p, [e, 0.0, 0.0])) - self.shape.distance(sub(p, [e, 0.0, 0.0])),
            self.shape.distance(add(p, [0.0, e, 0.0])) - self.shape.distance(sub(p, [0.0, e, 0.0])),
            self.shape.distance(add(p, [0.0, 0.0, e])) - self.shape.distance(sub(p, [0.0, 0.0, e])),
        ])
    }
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        self.shape.bounds()
    }

    pub(crate) fn distance_lipschitz_bound(&self) -> f32 {
        self.shape.distance_lipschitz_bound()
    }
}

impl Shape {
    // Conservative Lipschitz upper bound used to certify empty export regions.
    fn distance_lipschitz_bound(&self) -> f32 {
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

    pub(crate) fn bend(amount: [f32; 3], shape: Self) -> Self {
        let (min, max) = shape.bounds();
        let radius = std::array::from_fn::<_, 3, _>(|axis| min[axis].abs().max(max[axis].abs()));
        let warp_lipschitz = (0..3).fold(1.0, |scale, axis| {
            let extent = match axis {
                0 => radius[1].hypot(radius[2]),
                1 => radius[0].hypot(radius[2]),
                _ => radius[0].hypot(radius[1]),
            };
            scale * (1.0 + amount[axis].abs() * extent)
        });
        Self::Bend {
            amount,
            distance_scale: 1.0 / warp_lipschitz,
            shape: Box::new(shape),
        }
    }

    pub(crate) fn bend2(amount: [f32; 2], shape: Shape2) -> Shape2 {
        let (min, max) = shape.bounds();
        let radius = min[0]
            .abs()
            .max(max[0].abs())
            .hypot(min[1].abs().max(max[1].abs()));
        let warp_lipschitz = 1.0 + amount[0].hypot(amount[1]) * radius;
        Shape2::Bend {
            amount,
            distance_scale: 1.0 / warp_lipschitz,
            shape: Box::new(shape),
        }
    }

    pub(crate) fn hull(shapes: Vec<Self>) -> Self {
        let (min, max) = union_bounds(&shapes);
        let k = (0..3)
            .map(|axis| max[axis] - min[axis])
            .fold(0.001, f32::max);
        Self::SmoothUnion { k, shapes }
    }

    pub(crate) fn minkowski(shapes: Vec<Self>) -> Self {
        let bounds = shapes.iter().map(Self::bounds).fold(
            ([0.0; 3], [0.0; 3]),
            |(min, max), (shape_min, shape_max)| (add(min, shape_min), add(max, shape_max)),
        );
        let planes = minkowski_planes(&shapes);
        Self::Minkowski { planes, bounds }
    }

    fn wgsl(&self) -> String {
        self.wgsl_at("p")
    }

    fn wgsl_at(&self, p: &str) -> String {
        match self {
            Shape::Sphere { center, radius, .. } => {
                format!("sphere(({p}), {}, {})", vec3_wgsl(*center), f(*radius))
            }
            Shape::Box {
                center,
                half_size,
                rounding,
                ..
            } if *rounding == 0.0 => {
                format!(
                    "sd_box(({p}), {}, {})",
                    vec3_wgsl(*center),
                    vec3_wgsl(*half_size)
                )
            }
            Shape::Box {
                center,
                half_size,
                rounding,
                ..
            } => format!(
                "sd_round_box3(({p}) - {}, {}, {})",
                vec3_wgsl(*center),
                vec3_wgsl(*half_size),
                f(*rounding)
            ),
            Shape::Cylinder {
                center,
                radius,
                height,
                rounding,
                ..
            } if *rounding == 0.0 => format!(
                "sd_cylinder_z((({p}) - {}), {}, {})",
                vec3_wgsl(*center),
                f(*radius),
                f(*height * 0.5)
            ),
            Shape::Cylinder {
                center,
                radius,
                height,
                rounding,
                ..
            } => format!(
                "sd_round_cylinder_z((({p}) - {}), {}, {}, {})",
                vec3_wgsl(*center),
                f(*radius),
                f(*height * 0.5),
                f(*rounding)
            ),
            Shape::Cone {
                center,
                bottom_radius,
                top_radius,
                height,
                ..
            } => format!(
                "sd_capped_cone_z((({p}) - {}), {}, {}, {})",
                vec3_wgsl(*center),
                f(*bottom_radius),
                f(*top_radius),
                f(*height * 0.5)
            ),
            Shape::Torus {
                center,
                radius,
                angle,
                ..
            } => format!(
                "sd_torus_arc_z((({p}) - {}), {}, {})",
                vec3_wgsl(*center),
                f(*radius),
                f(*angle)
            ),
            Shape::TorusKnot {
                major_radius,
                minor_radius,
                winding,
                ..
            } => format!(
                "sd_torus_knot(({p}), {}, {}, vec2<i32>({}, {}))",
                f(*major_radius),
                f(*minor_radius),
                winding[0],
                winding[1]
            ),
            Shape::Line { a, b, radii, .. } => format!(
                "sd_line3(({p}), {}, {}, {})",
                vec3_wgsl(*a),
                vec3_wgsl(*b),
                vec2_wgsl(*radii)
            ),
            Shape::Extrude2 {
                profile,
                half_depth,
                ..
            } => format!(
                "sd_extrude2({}, ({p}).z, {})",
                profile.wgsl_at(&format!("({p}).xy")),
                f(*half_depth)
            ),
            Shape::Revolve2 {
                profile,
                radial_offset,
                ..
            } => profile.wgsl_at(&format!(
                "vec2<f32>(length(({p}).xy) - {}, ({p}).z)",
                f(*radial_offset)
            )),
            Shape::Matrix {
                inverse,
                distance_scale,
                shape,
                ..
            } => format!(
                "({} * {})",
                f(*distance_scale),
                shape.wgsl_at(&matrix_point_wgsl(*inverse, p))
            ),
            Shape::Bend {
                amount,
                distance_scale,
                shape,
            } => format!(
                "({} * {})",
                f(*distance_scale),
                shape.wgsl_at(&bend_point_wgsl(p, *amount))
            ),
            Shape::Elongate { half_length, shape } => {
                let q = format!("(abs(({p})) - {})", vec3_wgsl(*half_length));
                let point = format!("(sign(({p})) * max({}, vec3<f32>(0.0)))", q);
                format!(
                    "({} + min(max(({}).x, max(({}).y, ({}).z)), 0.0))",
                    shape.wgsl_at(&point),
                    q,
                    q,
                    q
                )
            }
            Shape::Morph { a, b, x } => {
                format!("mix({}, {}, {})", a.wgsl_at(p), b.wgsl_at(p), f(*x))
            }
            Shape::Translate { offset, shape } => {
                shape.wgsl_at(&format!("(({p}) - {})", vec3_wgsl(*offset)))
            }
            Shape::Scale { factor, shape } => {
                let local = format!("(({p}) / {})", vec3_wgsl(*factor));
                let min_scale = factor
                    .iter()
                    .map(|value| value.abs())
                    .fold(f32::INFINITY, f32::min);
                format!("({} * {})", f(min_scale), shape.wgsl_at(&local))
            }
            Shape::Rotate { degrees, shape } => shape.wgsl_at(&format!(
                "rotate_xyz_inverse(({p}), {})",
                vec3_wgsl(*degrees)
            )),
            Shape::Offset { amount, shape } => {
                format!("({} - {})", shape.wgsl_at(p), f(*amount))
            }
            Shape::Shell { thickness, shape } => {
                format!("(abs({}) - {})", shape.wgsl_at(p), f(*thickness * 0.5))
            }
            Shape::MaterialColor { shape, .. } | Shape::MaterialOpacity { shape, .. } => {
                shape.wgsl_at(p)
            }
            Shape::SmoothUnion { k, shapes } => fold_wgsl(shapes, p, *k, "smooth_min"),
            Shape::SmoothIntersection { k, shapes } => fold_wgsl(shapes, p, *k, "smooth_max"),
            Shape::SmoothDifference { k, shapes } => {
                let mut shapes = shapes.iter();
                let mut result = shapes
                    .next()
                    .map(|shape| shape.wgsl_at(p))
                    .unwrap_or_default();
                for shape in shapes {
                    result = format!("smooth_max({}, -({}), {})", result, shape.wgsl_at(p), f(*k));
                }
                result
            }
            Shape::Minkowski { planes, .. } => planes
                .iter()
                .map(|(normal, support)| {
                    format!("(dot(({p}), {}) - {})", vec3_wgsl(*normal), f(*support))
                })
                .reduce(|a, b| format!("max({}, {})", a, b))
                .unwrap_or_else(|| "1.0e20".to_owned()),
        }
    }

    fn material_wgsl(&self) -> String {
        self.material_wgsl_at("p")
    }

    fn material_wgsl_at(&self, p: &str) -> String {
        match self {
            Shape::Sphere { material, .. }
            | Shape::Box { material, .. }
            | Shape::Cylinder { material, .. }
            | Shape::Cone { material, .. }
            | Shape::Torus { material, .. }
            | Shape::TorusKnot { material, .. }
            | Shape::Line { material, .. }
            | Shape::Extrude2 { material, .. }
            | Shape::Revolve2 { material, .. } => material_wgsl(*material),
            Shape::Translate { offset, shape } => {
                shape.material_wgsl_at(&format!("(({p}) - {})", vec3_wgsl(*offset)))
            }
            Shape::Scale { factor, shape } => {
                shape.material_wgsl_at(&format!("(({p}) / {})", vec3_wgsl(*factor)))
            }
            Shape::Rotate { degrees, shape } => shape.material_wgsl_at(&format!(
                "rotate_xyz_inverse(({p}), {})",
                vec3_wgsl(*degrees)
            )),
            Shape::Matrix { inverse, shape, .. } => {
                shape.material_wgsl_at(&matrix_point_wgsl(*inverse, p))
            }
            Shape::Bend { amount, shape, .. } => {
                shape.material_wgsl_at(&bend_point_wgsl(p, *amount))
            }
            Shape::Elongate { half_length, shape } => {
                shape.material_wgsl_at(&elongate_point_wgsl(p, *half_length))
            }
            Shape::Offset { shape, .. } | Shape::Shell { shape, .. } => shape.material_wgsl_at(p),
            Shape::MaterialColor { color, shape } => format!(
                "vec4<f32>({}, {}, {}, ({}).a)",
                f(color[0]),
                f(color[1]),
                f(color[2]),
                shape.material_wgsl_at(p)
            ),
            Shape::MaterialOpacity { opacity, shape } => format!(
                "vec4<f32>(({}).rgb, {})",
                shape.material_wgsl_at(p),
                f(*opacity)
            ),
            Shape::Morph { a, b, x } => format!(
                "mix({}, {}, {})",
                a.material_wgsl_at(p),
                b.material_wgsl_at(p),
                f(*x)
            ),
            Shape::SmoothDifference { shapes, .. } => shapes.first().map_or_else(
                || material_wgsl(Material::default()),
                |shape| shape.material_wgsl_at(p),
            ),
            Shape::Minkowski { .. } => material_wgsl(Material::default()),
            Shape::SmoothUnion { k, shapes } => fold_material_wgsl(shapes, p, *k, "smooth_min"),
            Shape::SmoothIntersection { k, shapes } => {
                fold_material_wgsl(shapes, p, *k, "smooth_max")
            }
        }
    }

    fn distance(&self, p: [f32; 3]) -> f32 {
        match self {
            Shape::Sphere { center, radius, .. } => sdf_map::sphere3(sub(p, *center), *radius),
            Shape::Box {
                center,
                half_size,
                rounding,
                ..
            } if *rounding == 0.0 => sdf_map::box3(sub(p, *center), *half_size),
            Shape::Box {
                center,
                half_size,
                rounding,
                ..
            } => sdf_map::rounded_box3(sub(p, *center), *half_size, *rounding),
            Shape::Cylinder {
                center,
                radius,
                height,
                rounding,
                ..
            } if *rounding == 0.0 => sdf_map::cylinder_z(sub(p, *center), *radius, *height * 0.5),
            Shape::Cylinder {
                center,
                radius,
                height,
                rounding,
                ..
            } => sdf_map::rounded_cylinder_z(sub(p, *center), *radius, *height * 0.5, *rounding),
            Shape::Cone {
                center,
                bottom_radius,
                top_radius,
                height,
                ..
            } => {
                sdf_map::capped_cone_z(sub(p, *center), *bottom_radius, *top_radius, *height * 0.5)
            }
            Shape::Torus {
                center,
                radius,
                angle,
                ..
            } => sdf_map::torus_arc_z(sub(p, *center), *radius, *angle),
            Shape::TorusKnot {
                major_radius,
                minor_radius,
                winding,
                ..
            } => sdf_map::torus_knot(p, *major_radius, *minor_radius, *winding),
            Shape::Line { a, b, radii, .. } => sdf_map::line3(p, *a, *b, *radii),
            Shape::Extrude2 {
                profile,
                half_depth,
                ..
            } => sdf_map::extrude2(profile.distance([p[0], p[1]]), p[2], *half_depth),
            Shape::Revolve2 {
                profile,
                radial_offset,
                ..
            } => profile.distance([(p[0] * p[0] + p[1] * p[1]).sqrt() - radial_offset, p[2]]),
            Shape::Matrix {
                inverse,
                distance_scale,
                shape,
                ..
            } => shape.distance(matrix_point(*inverse, p)) * distance_scale,
            Shape::Bend {
                amount,
                distance_scale,
                shape,
            } => shape.distance(bend_point(p, *amount)) * distance_scale,
            Shape::Elongate { half_length, shape } => {
                let q = [
                    p[0].abs() - half_length[0],
                    p[1].abs() - half_length[1],
                    p[2].abs() - half_length[2],
                ];
                let q_signed = [
                    p[0].signum() * q[0].max(0.0),
                    p[1].signum() * q[1].max(0.0),
                    p[2].signum() * q[2].max(0.0),
                ];
                shape.distance(q_signed) + q[0].max(q[1]).max(q[2]).min(0.0)
            }
            Shape::Translate { offset, shape } => shape.distance(sub(p, *offset)),
            Shape::Scale { factor, shape } => {
                let local = [p[0] / factor[0], p[1] / factor[1], p[2] / factor[2]];
                shape.distance(local)
                    * factor
                        .iter()
                        .map(|value| value.abs())
                        .fold(f32::INFINITY, f32::min)
            }
            Shape::Rotate { degrees, shape } => shape.distance(rotate_xyz_inverse(p, *degrees)),
            Shape::Offset { amount, shape } => shape.distance(p) - amount,
            Shape::Shell { thickness, shape } => shape.distance(p).abs() - thickness * 0.5,
            Shape::MaterialColor { shape, .. } | Shape::MaterialOpacity { shape, .. } => {
                shape.distance(p)
            }
            Shape::SmoothUnion { k, shapes } => fold_distance(shapes, p, *k, smooth_min),
            Shape::SmoothIntersection { k, shapes } => fold_distance(shapes, p, *k, smooth_max),
            Shape::SmoothDifference { k, shapes } => {
                let mut iter = shapes.iter();
                let mut result = iter.next().map_or(f32::INFINITY, |shape| shape.distance(p));
                for shape in iter {
                    result = smooth_max(result, -shape.distance(p), *k);
                }
                result
            }
            Shape::Morph { a, b, x } => {
                let a = a.distance(p);
                a + (b.distance(p) - a) * x
            }
            Shape::Minkowski { planes, .. } => planes
                .iter()
                .map(|(normal, support)| dot(p, *normal) - *support)
                .fold(f32::NEG_INFINITY, f32::max),
        }
    }

    fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        match self {
            Shape::Sphere { center, radius, .. } => {
                (sub(*center, [*radius; 3]), add(*center, [*radius; 3]))
            }
            Shape::Box {
                center, half_size, ..
            } => (sub(*center, *half_size), add(*center, *half_size)),
            Shape::Cylinder {
                center,
                radius,
                height,
                rounding: _,
                ..
            } => (
                sub(*center, [*radius, *radius, *height * 0.5]),
                add(*center, [*radius, *radius, *height * 0.5]),
            ),
            Shape::Cone {
                center,
                bottom_radius,
                top_radius,
                height,
                ..
            } => {
                let radius = bottom_radius.max(*top_radius);
                (
                    sub(*center, [radius, radius, *height * 0.5]),
                    add(*center, [radius, radius, *height * 0.5]),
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
            Shape::MaterialColor { shape, .. } | Shape::MaterialOpacity { shape, .. } => {
                shape.bounds()
            }
            Shape::SmoothUnion { k, shapes } => {
                let (min, max) = union_bounds(shapes);
                let pad = [*k * 0.25; 3];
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
            Shape::Minkowski { bounds, .. } => *bounds,
        }
    }

    fn support(&self, normal: [f32; 3]) -> f32 {
        match self {
            Shape::Sphere { center, radius, .. } => dot(*center, normal) + radius * length(normal),
            Shape::Box {
                center, half_size, ..
            } => {
                dot(*center, normal)
                    + half_size[0] * normal[0].abs()
                    + half_size[1] * normal[1].abs()
                    + half_size[2] * normal[2].abs()
            }
            Shape::Cone { .. }
            | Shape::Torus { .. }
            | Shape::TorusKnot { .. }
            | Shape::Line { .. }
            | Shape::Extrude2 { .. }
            | Shape::Revolve2 { .. }
            | Shape::Matrix { .. }
            | Shape::Bend { .. }
            | Shape::Elongate { .. }
            | Shape::Morph { .. } => bounds_support(self.bounds(), normal),
            Shape::Cylinder {
                center,
                radius,
                height,
                ..
            } => {
                dot(*center, normal)
                    + radius * (normal[0] * normal[0] + normal[1] * normal[1]).sqrt()
                    + height * 0.5 * normal[2].abs()
            }
            Shape::Translate { offset, shape } => shape.support(normal) + dot(*offset, normal),
            Shape::Scale { factor, shape } => shape.support([
                normal[0] * factor[0],
                normal[1] * factor[1],
                normal[2] * factor[2],
            ]),
            Shape::Rotate { degrees, shape } => shape.support(rotate_xyz_inverse(normal, *degrees)),
            Shape::Offset { amount, shape } => shape.support(normal) + amount * length(normal),
            Shape::Shell { thickness, shape } => {
                shape.support(normal) + thickness * 0.5 * length(normal)
            }
            Shape::MaterialColor { shape, .. } | Shape::MaterialOpacity { shape, .. } => {
                shape.support(normal)
            }
            Shape::SmoothUnion { k, shapes } => {
                shapes
                    .iter()
                    .map(|shape| shape.support(normal))
                    .fold(f32::NEG_INFINITY, f32::max)
                    + k * 0.25 * length(normal)
            }
            Shape::SmoothDifference { shapes, .. } => {
                shapes.first().map_or(0.0, |shape| shape.support(normal))
            }
            Shape::SmoothIntersection { shapes, .. } => shapes
                .iter()
                .map(|shape| shape.support(normal))
                .fold(f32::INFINITY, f32::min),
            Shape::Minkowski { bounds, .. } => {
                let (min, max) = *bounds;
                dot(
                    [
                        if normal[0] >= 0.0 { max[0] } else { min[0] },
                        if normal[1] >= 0.0 { max[1] } else { min[1] },
                        if normal[2] >= 0.0 { max[2] } else { min[2] },
                    ],
                    normal,
                )
            }
        }
    }
}

fn minkowski_planes(shapes: &[Shape]) -> Vec<([f32; 3], f32)> {
    let mut planes = Vec::with_capacity(26);
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                if x == 0 && y == 0 && z == 0 {
                    continue;
                }
                let normal = normalize([x as f32, y as f32, z as f32]);
                let support = shapes.iter().map(|shape| shape.support(normal)).sum();
                planes.push((normal, support));
            }
        }
    }
    planes
}

fn material_wgsl(material: Material) -> String {
    format!(
        "vec4<f32>({}, {}, {}, {})",
        f(material.color[0]),
        f(material.color[1]),
        f(material.color[2]),
        f(material.opacity)
    )
}

fn vec3_wgsl(value: [f32; 3]) -> String {
    format!(
        "vec3<f32>({}, {}, {})",
        f(value[0]),
        f(value[1]),
        f(value[2])
    )
}

fn vec2_wgsl(value: [f32; 2]) -> String {
    format!("vec2<f32>({}, {})", f(value[0]), f(value[1]))
}

fn vec4_wgsl(value: [f32; 4]) -> String {
    format!(
        "vec4<f32>({}, {}, {}, {})",
        f(value[0]),
        f(value[1]),
        f(value[2]),
        f(value[3])
    )
}

fn fold_wgsl(shapes: &[Shape], p: &str, k: f32, op: &str) -> String {
    let mut iter = shapes.iter();
    let mut result = iter
        .next()
        .map_or_else(String::new, |shape| shape.wgsl_at(p));
    for shape in iter {
        result = format!("{op}({}, {}, {})", result, shape.wgsl_at(p), f(k));
    }
    result
}

fn fold_wgsl2(shapes: &[Shape2], p: &str, k: f32, op: &str) -> String {
    let mut iter = shapes.iter();
    let mut result = iter
        .next()
        .map_or_else(|| "1.0e20".to_owned(), |shape| shape.wgsl_at(p));
    for shape in iter {
        result = format!("{op}({}, {}, {})", result, shape.wgsl_at(p), f(k));
    }
    result
}

fn fold_material_wgsl(shapes: &[Shape], p: &str, k: f32, op: &str) -> String {
    let mut iter = shapes.iter();
    let Some(first) = iter.next() else {
        return material_wgsl(Material::default());
    };
    let mut distance = first.wgsl_at(p);
    let mut material = first.material_wgsl_at(p);
    for shape in iter {
        let next_distance = shape.wgsl_at(p);
        let next_material = shape.material_wgsl_at(p);
        let weight = if op == "smooth_min" {
            if k <= 0.0 {
                format!("select(0.0, 1.0, ({next_distance}) < ({distance}))")
            } else {
                format!(
                    "clamp(0.5 + 0.5 * (({distance}) - ({next_distance})) / {}, 0.0, 1.0)",
                    f(k)
                )
            }
        } else {
            if k <= 0.0 {
                format!("select(0.0, 1.0, ({next_distance}) > ({distance}))")
            } else {
                format!(
                    "clamp(0.5 + 0.5 * (({next_distance}) - ({distance})) / {}, 0.0, 1.0)",
                    f(k)
                )
            }
        };
        material = format!("mix({}, {}, {})", material, next_material, weight);
        distance = format!("{op}({}, {}, {})", distance, next_distance, f(k));
    }
    material
}

fn fold_distance(shapes: &[Shape], p: [f32; 3], k: f32, op: fn(f32, f32, f32) -> f32) -> f32 {
    let mut iter = shapes.iter();
    let mut result = iter.next().map_or(f32::INFINITY, |shape| shape.distance(p));
    for shape in iter {
        result = op(result, shape.distance(p), k);
    }
    result
}

fn fold_distance2(shapes: &[Shape2], p: [f32; 2], k: f32, op: fn(f32, f32, f32) -> f32) -> f32 {
    let mut iter = shapes.iter();
    let mut result = iter.next().map_or(f32::INFINITY, |shape| shape.distance(p));
    for shape in iter {
        result = op(result, shape.distance(p), k);
    }
    result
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

fn union_bounds(shapes: &[Shape]) -> ([f32; 3], [f32; 3]) {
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

fn bounds_support(bounds: ([f32; 3], [f32; 3]), normal: [f32; 3]) -> f32 {
    let (min, max) = bounds;
    dot(
        [
            if normal[0] >= 0.0 { max[0] } else { min[0] },
            if normal[1] >= 0.0 { max[1] } else { min[1] },
            if normal[2] >= 0.0 { max[2] } else { min[2] },
        ],
        normal,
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

fn matrix_point_wgsl(matrix: [[f32; 4]; 4], p: &str) -> String {
    let v = format!("vec4<f32>(({p}), 1.0)");
    let rows = (0..3)
        .map(|row| {
            format!(
                "dot({}, {})",
                v,
                vec4_wgsl([
                    matrix[row][0],
                    matrix[row][1],
                    matrix[row][2],
                    matrix[row][3],
                ])
            )
        })
        .collect::<Vec<_>>();
    format!("vec3<f32>({}, {}, {})", rows[0], rows[1], rows[2])
}

fn matrix_point2(matrix: [[f32; 3]; 3], p: [f32; 2]) -> [f32; 2] {
    [
        matrix[0][0] * p[0] + matrix[0][1] * p[1] + matrix[0][2],
        matrix[1][0] * p[0] + matrix[1][1] * p[1] + matrix[1][2],
    ]
}

fn matrix_point2_wgsl(matrix: [[f32; 3]; 3], p: &str) -> String {
    let v = format!("vec3<f32>(({p}), 1.0)");
    let row = |i: usize| {
        format!(
            "dot({}, vec3<f32>({}, {}, {}))",
            v,
            f(matrix[i][0]),
            f(matrix[i][1]),
            f(matrix[i][2])
        )
    };
    format!("vec2<f32>({}, {})", row(0), row(1))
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

fn bend_point2(p: [f32; 2], amount: [f32; 2]) -> [f32; 2] {
    let angle = amount[0] * p[0] + amount[1] * p[1];
    let (s, c) = angle.sin_cos();
    [c * p[0] + s * p[1], -s * p[0] + c * p[1]]
}

fn bend_point(mut p: [f32; 3], amount: [f32; 3]) -> [f32; 3] {
    let (s, c) = (amount[0] * p[1]).sin_cos();
    p = [p[0], c * p[1] + s * p[2], -s * p[1] + c * p[2]];
    let (s, c) = (amount[1] * p[0]).sin_cos();
    p = [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2]];
    let (s, c) = (amount[2] * p[0]).sin_cos();
    [c * p[0] + s * p[1], -s * p[0] + c * p[1], p[2]]
}

fn bend_point_wgsl(p: &str, amount: [f32; 3]) -> String {
    format!("bend_point(({p}), {})", vec3_wgsl(amount))
}

fn elongate_point_wgsl(p: &str, half_length: [f32; 3]) -> String {
    format!(
        "(sign(({p})) * max(abs(({p})) - {}, vec3<f32>(0.0)))",
        vec3_wgsl(half_length)
    )
}

fn rotate_xyz_inverse(p: [f32; 3], degrees: [f32; 3]) -> [f32; 3] {
    let r = degrees.map(f32::to_radians);
    let (sz, cz) = r[2].sin_cos();
    let z = [cz * p[0] + sz * p[1], -sz * p[0] + cz * p[1], p[2]];
    let (sy, cy) = r[1].sin_cos();
    let y = [cy * z[0] - sy * z[2], z[1], sy * z[0] + cy * z[2]];
    let (sx, cx) = r[0].sin_cos();
    [y[0], cx * y[1] + sx * y[2], -sx * y[1] + cx * y[2]]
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

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn length(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn line_lipschitz_bound(length: f32, radius_a: f32, radius_b: f32) -> f32 {
    let radius_slope = (radius_a - radius_b).abs() / length.max(1.0e-8);
    if length <= 1.0e-8 || radius_slope < 1.0 {
        1.0
    } else {
        1.0 + radius_slope
    }
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let length = length(a).max(1.0e-20);
    [a[0] / length, a[1] / length, a[2] / length]
}
fn component_min(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])]
}
fn component_max(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]
}
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}
fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.max(b);
    }
    -smooth_min(-a, -b, k)
}

fn f(value: f32) -> String {
    let text = value.to_string();
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}
