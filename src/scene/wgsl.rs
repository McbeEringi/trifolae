use super::{Material, Shape, Shape2};

impl Shape2 {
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
                let mut values = points
                    .iter()
                    .map(|point| vec2_wgsl(*point))
                    .collect::<Vec<_>>();
                values.resize(32, vec2_wgsl([0.0; 2]));
                format!(
                    "sd_polygon2(({p}), array<vec2<f32>, 32>({}), {}u)",
                    values.join(", "),
                    points.len()
                )
            }
            Self::Line { a, b, radii } => format!(
                "sd_line2(({p}), {}, {}, {})",
                vec2_wgsl(*a),
                vec2_wgsl(*b),
                vec2_wgsl(*radii)
            ),
            Self::Arc { radius, angle } => {
                format!("sd_arc2(({p}), {}, {})", f(*radius), f(*angle))
            }
            Self::Offset { amount, shape } => format!("({} - {})", shape.wgsl_at(p), f(*amount)),
            Self::Shell { thickness, shape } => {
                format!("(abs({}) - {})", shape.wgsl_at(p), f(*thickness * 0.5))
            }
            Self::Translate { offset, shape } => {
                shape.wgsl_at(&format!("(({p}) - {})", vec2_wgsl(*offset)))
            }
            Self::Scale { factor, shape } => format!(
                "({} * {})",
                f(factor[0].abs().min(factor[1].abs())),
                shape.wgsl_at(&format!("(({p}) / {})", vec2_wgsl(*factor)))
            ),
            Self::Rotate { radians, shape } => shape.wgsl_at(&rotate_point2_wgsl(p, *radians)),
            Self::Matrix {
                inverse,
                distance_scale,
                shape,
                ..
            } => format!(
                "({} * {})",
                f(*distance_scale),
                shape.wgsl_at(&matrix_point2_wgsl(*inverse, p))
            ),
            Self::SmoothUnion { k, shapes } => fold_wgsl2(shapes, p, *k, "smooth_min"),
            Self::SmoothIntersection { k, shapes } => fold_wgsl2(shapes, p, *k, "smooth_max"),
            Self::SmoothDifference { k, shapes } => {
                let mut iter = shapes.iter();
                let mut result = iter
                    .next()
                    .map_or_else(|| "1.0e20".to_owned(), |s| s.wgsl_at(p));
                for shape in iter {
                    result = format!("smooth_max({}, -({}), {})", result, shape.wgsl_at(p), f(*k));
                }
                result
            }
            Self::Bend {
                amount,
                distance_scale,
                shape,
            } => format!(
                "({} * {})",
                f(*distance_scale),
                shape.wgsl_at(&format!("bend_point2(({p}), {})", vec2_wgsl(*amount)))
            ),
            Self::Elongate { half_length, shape } => {
                let q = format!("(abs(({p})) - {})", vec2_wgsl(*half_length));
                let point = elongate_point2_wgsl(p, *half_length);
                format!(
                    "({} + min(max(({}).x, ({}).y), 0.0))",
                    shape.wgsl_at(&point),
                    q,
                    q
                )
            }
            Self::MaterialColor { shape, .. } | Self::MaterialOpacity { shape, .. } => {
                shape.wgsl_at(p)
            }
            Self::Morph { a, b, x } => {
                format!("mix({}, {}, {})", a.wgsl_at(p), b.wgsl_at(p), f(*x))
            }
        }
    }
    fn material_wgsl_at(&self, p: &str) -> String {
        match self {
            Self::Circle { .. }
            | Self::Pie { .. }
            | Self::Rect { .. }
            | Self::Polygon { .. }
            | Self::Line { .. }
            | Self::Arc { .. } => material_wgsl(Material::default()),
            Self::Translate { offset, shape } => {
                shape.material_wgsl_at(&format!("(({p}) - {})", vec2_wgsl(*offset)))
            }
            Self::Scale { factor, shape } => {
                shape.material_wgsl_at(&format!("(({p}) / {})", vec2_wgsl(*factor)))
            }
            Self::Rotate { radians, shape } => {
                shape.material_wgsl_at(&rotate_point2_wgsl(p, *radians))
            }
            Self::Matrix { inverse, shape, .. } => {
                shape.material_wgsl_at(&matrix_point2_wgsl(*inverse, p))
            }
            Self::Bend { amount, shape, .. } => {
                shape.material_wgsl_at(&format!("bend_point2(({p}), {})", vec2_wgsl(*amount)))
            }
            Self::Elongate { half_length, shape } => {
                shape.material_wgsl_at(&elongate_point2_wgsl(p, *half_length))
            }
            Self::Offset { shape, .. } | Self::Shell { shape, .. } => shape.material_wgsl_at(p),
            Self::MaterialColor { color, shape } => color_wgsl(*color, shape.material_wgsl_at(p)),
            Self::MaterialOpacity { opacity, shape } => {
                opacity_wgsl(*opacity, shape.material_wgsl_at(p))
            }
            Self::Morph { a, b, x } => {
                mix_material_wgsl(a.material_wgsl_at(p), b.material_wgsl_at(p), *x)
            }
            Self::SmoothDifference { shapes, .. } => shapes.first().map_or_else(
                || material_wgsl(Material::default()),
                |shape| shape.material_wgsl_at(p),
            ),
            Self::SmoothUnion { k, shapes } => fold_material_wgsl(
                shapes,
                *k,
                "smooth_min",
                |s| s.wgsl_at(p),
                |s| s.material_wgsl_at(p),
            ),
            Self::SmoothIntersection { k, shapes } => fold_material_wgsl(
                shapes,
                *k,
                "smooth_max",
                |s| s.wgsl_at(p),
                |s| s.material_wgsl_at(p),
            ),
        }
    }
}

impl Shape {
    pub(super) fn wgsl(&self) -> String {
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
                edges: Some(edges),
                ..
            } => format!(
                "sd_edge_round_box3(({p}) - {}, {}, {}, {}, {})",
                vec3_wgsl(*center),
                vec3_wgsl(*half_size),
                vec4_wgsl(edges[0]),
                vec4_wgsl(edges[1]),
                vec4_wgsl(edges[2])
            ),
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
            } => profile.wgsl_at(&revolve_point_wgsl(p, *radial_offset)),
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
        }
    }

    pub(super) fn material_wgsl(&self) -> String {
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
            | Shape::Line { material, .. } => material_wgsl(*material),
            Shape::Extrude2 { profile, .. } => profile.material_wgsl_at(&format!("({p}).xy")),
            Shape::Revolve2 {
                profile,
                radial_offset,
            } => profile.material_wgsl_at(&revolve_point_wgsl(p, *radial_offset)),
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
            Shape::MaterialColor { color, shape } => color_wgsl(*color, shape.material_wgsl_at(p)),
            Shape::MaterialOpacity { opacity, shape } => {
                opacity_wgsl(*opacity, shape.material_wgsl_at(p))
            }
            Shape::Morph { a, b, x } => {
                mix_material_wgsl(a.material_wgsl_at(p), b.material_wgsl_at(p), *x)
            }
            Shape::SmoothDifference { shapes, .. } => shapes.first().map_or_else(
                || material_wgsl(Material::default()),
                |shape| shape.material_wgsl_at(p),
            ),
            Shape::SmoothUnion { k, shapes } => fold_material_wgsl(
                shapes,
                *k,
                "smooth_min",
                |s| s.wgsl_at(p),
                |s| s.material_wgsl_at(p),
            ),
            Shape::SmoothIntersection { k, shapes } => fold_material_wgsl(
                shapes,
                *k,
                "smooth_max",
                |s| s.wgsl_at(p),
                |s| s.material_wgsl_at(p),
            ),
        }
    }
}

fn color_wgsl(color: [f32; 3], material: String) -> String {
    format!("vec4<f32>({}, ({material}).a)", vec3_wgsl(color))
}

fn opacity_wgsl(opacity: f32, material: String) -> String {
    format!("vec4<f32>(({material}).rgb, {})", f(opacity))
}

fn mix_material_wgsl(a: String, b: String, x: f32) -> String {
    if x == 0.0 || a == b {
        a
    } else if x == 1.0 {
        b
    } else {
        format!("mix({a}, {b}, {})", f(x))
    }
}

fn rotate_point2_wgsl(p: &str, radians: f32) -> String {
    let angle = f(radians);
    format!(
        "vec2<f32>(cos({angle}) * ({p}).x + sin({angle}) * ({p}).y, -sin({angle}) * ({p}).x + cos({angle}) * ({p}).y)"
    )
}

fn elongate_point2_wgsl(p: &str, half_length: [f32; 2]) -> String {
    format!(
        "(sign(({p})) * max(abs(({p})) - {}, vec2<f32>(0.0)))",
        vec2_wgsl(half_length)
    )
}

fn revolve_point_wgsl(p: &str, radial_offset: f32) -> String {
    format!(
        "vec2<f32>(length(({p}).xy) - {}, ({p}).z)",
        f(radial_offset)
    )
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

fn fold_material_wgsl<S>(
    shapes: &[S],
    k: f32,
    op: &str,
    distance_at: impl Fn(&S) -> String,
    material_at: impl Fn(&S) -> String,
) -> String {
    let mut materials = shapes
        .iter()
        .map(&material_at)
        .collect::<Vec<_>>()
        .into_iter();
    let Some(mut material) = materials.next() else {
        return material_wgsl(Material::default());
    };
    if materials.as_slice().iter().all(|other| *other == material) {
        return material;
    }
    let mut distance = distance_at(&shapes[0]);
    for (shape, next_material) in shapes[1..].iter().zip(materials) {
        let next_distance = distance_at(shape);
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

fn bend_point_wgsl(p: &str, amount: [f32; 3]) -> String {
    format!("bend_point(({p}), {})", vec3_wgsl(amount))
}

fn elongate_point_wgsl(p: &str, half_length: [f32; 3]) -> String {
    format!(
        "(sign(({p})) * max(abs(({p})) - {}, vec3<f32>(0.0)))",
        vec3_wgsl(half_length)
    )
}

fn f(value: f32) -> String {
    let text = value.to_string();
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}
