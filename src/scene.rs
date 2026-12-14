mod bounds;
mod lipschitz;
mod wgsl;

use bounds::{add, minkowski_planes, union_bounds};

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
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        self.shape.bounds()
    }

    pub(crate) fn distance_lipschitz_bound(&self) -> f32 {
        self.shape.distance_lipschitz_bound()
    }
}

impl Shape {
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
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
