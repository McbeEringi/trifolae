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
        material: Material,
    },
    Cylinder {
        center: [f32; 3],
        radius: f32,
        height: f32,
        material: Material,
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
    Minkowski {
        planes: Vec<([f32; 3], f32)>,
        bounds: ([f32; 3], [f32; 3]),
    },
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
}

impl Shape {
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
                format!("(length(({p}) - {}) - {})", vec3_wgsl(*center), f(*radius))
            }
            Shape::Box {
                center, half_size, ..
            } => format!(
                "sd_box(({p}), {}, {})",
                vec3_wgsl(*center),
                vec3_wgsl(*half_size)
            ),
            Shape::Cylinder {
                center,
                radius,
                height,
                ..
            } => format!(
                "sd_cylinder_z((({p}) - {}), {}, {})",
                vec3_wgsl(*center),
                f(*radius),
                f(*height * 0.5)
            ),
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
            | Shape::Cylinder { material, .. } => material_wgsl(*material),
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
            Shape::Offset { shape, .. } => shape.material_wgsl_at(p),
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
            Shape::Sphere { center, radius, .. } => length(sub(p, *center)) - radius,
            Shape::Box {
                center, half_size, ..
            } => {
                let q = sub(abs(sub(p, *center)), *half_size);
                length(max(q, [0.0; 3])) + max_component(q).min(0.0)
            }
            Shape::Cylinder {
                center,
                radius,
                height,
                ..
            } => {
                let local = sub(p, *center);
                let q = [
                    (local[0] * local[0] + local[1] * local[1]).sqrt() - radius,
                    local[2].abs() - height * 0.5,
                ];
                length([q[0].max(0.0), q[1].max(0.0), 0.0]) + q[0].max(q[1]).min(0.0)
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
                ..
            } => (
                sub(*center, [*radius, *radius, *height * 0.5]),
                add(*center, [*radius, *radius, *height * 0.5]),
            ),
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
            format!(
                "clamp(0.5 + 0.5 * (({distance}) - ({next_distance})) / {}, 0.0, 1.0)",
                f(k)
            )
        } else {
            format!(
                "clamp(0.5 + 0.5 * (({next_distance}) - ({distance})) / {}, 0.0, 1.0)",
                f(k)
            )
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
fn abs(a: [f32; 3]) -> [f32; 3] {
    [a[0].abs(), a[1].abs(), a[2].abs()]
}
fn max(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]
}
fn length(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let length = length(a).max(1.0e-20);
    [a[0] / length, a[1] / length, a[2] / length]
}
fn max_component(a: [f32; 3]) -> f32 {
    a[0].max(a[1]).max(a[2])
}
fn component_min(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])]
}
fn component_max(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]
}
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}
fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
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
