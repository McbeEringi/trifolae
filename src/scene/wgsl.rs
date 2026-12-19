use std::{fmt, fmt::Write};

use super::{Material, Shape, Shape2};

#[derive(Clone, PartialEq)]
enum Value {
    Inline(String),
    Local(usize),
}

impl fmt::Display for Value {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inline(value) => out.write_str(value),
            Self::Local(index) => write!(out, "v{index}"),
        }
    }
}

impl From<f32> for Value {
    fn from(value: f32) -> Self {
        Self::Inline(float(value))
    }
}

impl<const N: usize> From<[f32; N]> for Value {
    fn from(value: [f32; N]) -> Self {
        let components = value.map(float).join(", ");
        Self::Inline(format!("vec{N}<f32>({components})"))
    }
}

macro_rules! call {
    ($block:expr, $function:literal, $($arg:expr),+ $(,)?) => {
        $block.call($function, &[$(Value::from($arg)),+])
    };
}

struct Binding {
    expression: String,
    dependencies: Vec<usize>,
}

#[derive(Default)]
struct Block {
    bindings: Vec<Binding>,
}

impl Block {
    fn bind(&mut self, expression: String, inputs: &[Value]) -> Value {
        let index = self.bindings.len();
        let dependencies = inputs
            .iter()
            .filter_map(|value| match value {
                Value::Inline(_) => None,
                Value::Local(index) => Some(*index),
            })
            .collect();
        self.bindings.push(Binding {
            expression,
            dependencies,
        });
        Value::Local(index)
    }

    fn call(&mut self, function: &str, args: &[Value]) -> Value {
        let mut expression = format!("{function}(");
        for (i, arg) in args.iter().enumerate() {
            if i != 0 {
                expression.push_str(", ");
            }
            write!(expression, "{arg}").unwrap();
        }
        expression.push(')');
        self.bind(expression, args)
    }

    fn emit(&self, wgsl: &mut String, name: &str, ty: &str, result: Value) {
        // Each entry point emits only the locals it needs. The material entry
        // point can share distance temporaries without evaluating unused SDFs.
        let mut used = vec![false; self.bindings.len()];
        if let Value::Local(result) = &result {
            used[*result] = true;
        }
        for (index, binding) in self.bindings.iter().enumerate().rev() {
            if used[index] {
                for &dependency in &binding.dependencies {
                    used[dependency] = true;
                }
            }
        }

        writeln!(wgsl, "fn {name}(p: vec3<f32>) -> {ty} {{").unwrap();
        for (index, binding) in self.bindings.iter().enumerate() {
            if used[index] {
                writeln!(wgsl, "    let v{index} = {};", binding.expression).unwrap();
            }
        }
        writeln!(wgsl, "    return {result};\n}}").unwrap();
    }

    fn shape3(&mut self, shape: &Shape, p: Value) -> Sample {
        use Shape::*;
        match shape {
            Sphere {
                center,
                radius,
                material,
            } => {
                let d = call!(self, "sphere", p, *center, *radius);
                Sample::new(d, *material)
            }
            Box {
                center,
                half_size,
                rounding,
                edges,
                material,
            } => {
                let d = if let Some([rx, ry, rz]) = edges {
                    let q = call!(self, "translate_point3", p, *center);
                    call!(self, "sd_edge_round_box3", q, *half_size, *rx, *ry, *rz)
                } else if *rounding == 0.0 {
                    call!(self, "sd_box", p, *center, *half_size)
                } else {
                    let q = call!(self, "translate_point3", p, *center);
                    call!(self, "sd_round_box3", q, *half_size, *rounding)
                };
                Sample::new(d, *material)
            }
            CappedCone {
                radii: [bottom, top],
                z: [lower, upper],
                rounding,
                material,
            } => {
                let center = lower.midpoint(*upper);
                let half_height = *upper - center;
                let q = if center == 0.0 {
                    p
                } else {
                    call!(self, "translate_point3", p, [0.0, 0.0, center])
                };
                let mut d = if bottom == top || half_height == 0.0 {
                    call!(self, "sd_cylinder_z", q, bottom.max(*top), half_height)
                } else {
                    call!(self, "sd_capped_cone_z", q, *bottom, *top, half_height)
                };
                if *rounding > 0.0 {
                    d = call!(self, "offset_distance", d, *rounding);
                }
                Sample::new(d, *material)
            }
            Torus {
                center,
                radius,
                angle,
                material,
            } => {
                let q = call!(self, "translate_point3", p, *center);
                let d = call!(self, "sd_torus_arc_z", q, *radius, *angle);
                Sample::new(d, *material)
            }
            TorusKnot {
                major_radius,
                minor_radius,
                winding,
                material,
            } => {
                let pq = Value::Inline(format!("vec2<i32>({}, {})", winding[0], winding[1]));
                let d = call!(self, "sd_torus_knot", p, *major_radius, *minor_radius, pq);
                Sample::new(d, *material)
            }
            Line {
                a,
                b,
                radii,
                material,
            } => {
                let d = call!(self, "sd_line3", p, *a, *b, *radii);
                Sample::new(d, *material)
            }
            Extrude2 {
                profile,
                half_depth,
            } => {
                let q = self.bind(format!("{p}.xy"), std::slice::from_ref(&p));
                let z = self.bind(format!("{p}.z"), &[p]);
                let mut sample = self.shape2(profile, q);
                sample.distance = call!(self, "sd_extrude2", sample.distance, z, *half_depth);
                sample
            }
            Revolve2 {
                profile,
                radial_offset,
            } => {
                let q = call!(self, "revolve_point", p, *radial_offset);
                self.shape2(profile, q)
            }
            Translate { offset, shape } => {
                let q = call!(self, "translate_point3", p, *offset);
                self.shape3(shape, q)
            }
            Rotate { degrees, shape } => {
                let q = call!(self, "rotate_xyz_inverse", p, *degrees);
                self.shape3(shape, q)
            }
            Scale { factor, shape } => {
                let q = call!(self, "scale_point3", p, *factor);
                let sample = self.shape3(shape, q);
                self.scale_distance(sample, min_scale(*factor))
            }
            Matrix {
                inverse,
                distance_scale,
                shape,
                ..
            } => {
                let q = call!(self, "matrix_point3", p, inverse[0], inverse[1], inverse[2]);
                let sample = self.shape3(shape, q);
                self.scale_distance(sample, *distance_scale)
            }
            Bend {
                amount,
                distance_scale,
                shape,
            } => {
                let q = call!(self, "bend_point", p, *amount);
                let sample = self.shape3(shape, q);
                self.scale_distance(sample, *distance_scale)
            }
            Elongate { half_length, shape } => {
                let local = call!(self, "elongate_local3", p.clone(), *half_length);
                let q = call!(self, "elongate_point3", p, local.clone());
                let mut sample = self.shape3(shape, q);
                sample.distance = call!(self, "elongate_distance3", sample.distance, local);
                sample
            }
            Offset { amount, shape } => {
                let sample = self.shape3(shape, p);
                self.offset(sample, *amount)
            }
            Shell { thickness, shape } => {
                let sample = self.shape3(shape, p);
                self.shell(sample, *thickness)
            }
            MaterialColor { color, shape } => {
                let sample = self.shape3(shape, p);
                self.color(sample, *color)
            }
            MaterialOpacity { opacity, shape } => {
                let sample = self.shape3(shape, p);
                self.opacity(sample, *opacity)
            }
            MaterialRefraction { ior, shape } => {
                let mut sample = self.shape3(shape, p);
                sample.ior = (*ior != 1.0).then(|| (*ior).into());
                sample
            }
            SmoothUnion { k, shapes } => self.fold(shapes, p, *k, Csg::Union, Self::shape3),
            SmoothIntersection { k, shapes } => {
                self.fold(shapes, p, *k, Csg::Intersection, Self::shape3)
            }
            SmoothDifference { k, shapes } => {
                self.fold(shapes, p, *k, Csg::Difference, Self::shape3)
            }
            Morph { a, b, x } => {
                let a = self.shape3(a, p.clone());
                let b = self.shape3(b, p);
                self.morph(a, b, *x)
            }
        }
    }

    fn shape2(&mut self, shape: &Shape2, p: Value) -> Sample {
        use Shape2::*;
        let d = match shape {
            Circle { radius } => call!(self, "sd_circle2", p, *radius),
            Pie { radius, angle } => call!(self, "sd_pie2", p, *radius, *angle),
            RoundedPie {
                rounding,
                inset_radius,
                edge_direction,
                edge_start,
                arc_end,
            } => call!(
                self,
                "sd_round_pie2",
                p,
                *rounding,
                *inset_radius,
                *edge_direction,
                *edge_start,
                *arc_end,
            ),
            Rect { half_size, radii } => call!(self, "sd_rect2", p, *half_size, *radii),
            Polygon { points } => {
                let mut values = points
                    .iter()
                    .map(|&p| Value::from(p).to_string())
                    .collect::<Vec<_>>();
                values.resize(32, "vec2<f32>(0.0)".to_owned());
                let vertices =
                    Value::Inline(format!("array<vec2<f32>, 32>({})", values.join(", ")));
                let count = Value::Inline(format!("{}u", points.len()));
                call!(self, "sd_polygon2", p, vertices, count)
            }
            Line { a, b, radii } => call!(self, "sd_line2", p, *a, *b, *radii),
            Arc { radius, angle } => call!(self, "sd_arc2", p, *radius, *angle),
            Translate { offset, shape } => {
                let q = call!(self, "translate_point2", p, *offset);
                return self.shape2(shape, q);
            }
            Rotate { radians, shape } => {
                let q = call!(self, "rotate_point2_inverse", p, *radians);
                return self.shape2(shape, q);
            }
            Scale { factor, shape } => {
                let q = call!(self, "scale_point2", p, *factor);
                let sample = self.shape2(shape, q);
                return self.scale_distance(sample, min_scale(*factor));
            }
            Matrix {
                inverse,
                distance_scale,
                shape,
                ..
            } => {
                let q = call!(self, "matrix_point2", p, inverse[0], inverse[1]);
                let sample = self.shape2(shape, q);
                return self.scale_distance(sample, *distance_scale);
            }
            Bend {
                amount,
                distance_scale,
                shape,
            } => {
                let q = call!(self, "bend_point2", p, *amount);
                let sample = self.shape2(shape, q);
                return self.scale_distance(sample, *distance_scale);
            }
            Elongate { half_length, shape } => {
                let local = call!(self, "elongate_local2", p.clone(), *half_length);
                let q = call!(self, "elongate_point2", p, local.clone());
                let mut sample = self.shape2(shape, q);
                sample.distance = call!(self, "elongate_distance2", sample.distance, local);
                return sample;
            }
            Offset { amount, shape } => {
                let sample = self.shape2(shape, p);
                return self.offset(sample, *amount);
            }
            Shell { thickness, shape } => {
                let sample = self.shape2(shape, p);
                return self.shell(sample, *thickness);
            }
            MaterialColor { color, shape } => {
                let sample = self.shape2(shape, p);
                return self.color(sample, *color);
            }
            MaterialOpacity { opacity, shape } => {
                let sample = self.shape2(shape, p);
                return self.opacity(sample, *opacity);
            }
            MaterialRefraction { ior, shape } => {
                let mut sample = self.shape2(shape, p);
                sample.ior = (*ior != 1.0).then(|| (*ior).into());
                return sample;
            }
            SmoothUnion { k, shapes } => return self.fold(shapes, p, *k, Csg::Union, Self::shape2),
            SmoothIntersection { k, shapes } => {
                return self.fold(shapes, p, *k, Csg::Intersection, Self::shape2);
            }
            SmoothDifference { k, shapes } => {
                return self.fold(shapes, p, *k, Csg::Difference, Self::shape2);
            }
            Morph { a, b, x } => {
                let a = self.shape2(a, p.clone());
                let b = self.shape2(b, p);
                return self.morph(a, b, *x);
            }
        };
        Sample::new(d, Material::default())
    }

    fn scale_distance(&mut self, mut sample: Sample, factor: f32) -> Sample {
        sample.distance = call!(self, "scale_distance", sample.distance, factor);
        sample
    }

    fn offset(&mut self, mut sample: Sample, amount: f32) -> Sample {
        sample.distance = call!(self, "offset_distance", sample.distance, amount);
        sample
    }

    fn shell(&mut self, mut sample: Sample, thickness: f32) -> Sample {
        sample.distance = call!(self, "shell_distance", sample.distance, thickness * 0.5);
        sample
    }

    fn color(&mut self, mut sample: Sample, color: [f32; 3]) -> Sample {
        sample.material = match sample.material {
            MaterialValue::Constant(material) => {
                MaterialValue::Constant(Material { color, ..material })
            }
            MaterialValue::Local(value) => {
                MaterialValue::Local(call!(self, "set_material_color", value, color))
            }
        };
        sample
    }

    fn opacity(&mut self, mut sample: Sample, opacity: f32) -> Sample {
        sample.material = match sample.material {
            MaterialValue::Constant(material) => MaterialValue::Constant(Material {
                opacity,
                ..material
            }),
            MaterialValue::Local(value) => {
                MaterialValue::Local(call!(self, "set_material_opacity", value, opacity))
            }
        };
        sample
    }

    fn morph(&mut self, a: Sample, b: Sample, x: f32) -> Sample {
        let distance = call!(self, "mix", a.distance, b.distance, x);
        let material = if x == 0.0 || a.material.same_constant(&b.material) {
            a.material
        } else if x == 1.0 {
            b.material
        } else {
            MaterialValue::Local(call!(
                self,
                "mix",
                a.material.value(),
                b.material.value(),
                x
            ))
        };
        Sample {
            distance,
            material,
            ior: match x {
                0.0 => a.ior,
                1.0 => b.ior,
                _ => self.blend_ior(a.ior, b.ior, x.into()),
            },
        }
    }

    fn blend_ior(&mut self, a: Option<Value>, b: Option<Value>, weight: Value) -> Option<Value> {
        if a == b {
            return a;
        }
        Some(call!(
            self,
            "mix",
            a.unwrap_or_else(|| 1.0.into()),
            b.unwrap_or_else(|| 1.0.into()),
            weight
        ))
    }

    fn fold<S>(
        &mut self,
        shapes: &[S],
        p: Value,
        k: f32,
        op: Csg,
        lower: fn(&mut Self, &S, Value) -> Sample,
    ) -> Sample {
        let Some((first, rest)) = shapes.split_first() else {
            return Sample::new(1.0e20.into(), Material::default());
        };
        let mut acc = lower(self, first, p.clone());
        for shape in rest {
            let next = lower(self, shape, p.clone());
            let mix_material = !acc.material.same_constant(&next.material);
            let mix_ior = acc.ior != next.ior;
            if let Some(weight_fn) = op.weight_fn()
                && (mix_material || mix_ior)
            {
                let weight = self.call(
                    weight_fn,
                    &[acc.distance.clone(), next.distance.clone(), k.into()],
                );
                if mix_material {
                    acc.material = MaterialValue::Local(call!(
                        self,
                        "mix",
                        acc.material.value(),
                        next.material.value(),
                        weight.clone()
                    ));
                }
                acc.ior = self.blend_ior(acc.ior, next.ior, weight);
            }
            acc.distance = self.call(op.distance_fn(), &[acc.distance, next.distance, k.into()]);
        }
        acc
    }
}

enum Csg {
    Union,
    Intersection,
    Difference,
}

impl Csg {
    fn distance_fn(&self) -> &'static str {
        match self {
            Self::Union => "smooth_min",
            Self::Intersection => "smooth_max",
            Self::Difference => "subtract_distance",
        }
    }

    fn weight_fn(&self) -> Option<&'static str> {
        match self {
            Self::Union => Some("union_material_weight"),
            Self::Intersection => Some("intersection_material_weight"),
            Self::Difference => None,
        }
    }
}

struct Sample {
    distance: Value,
    material: MaterialValue,
    ior: Option<Value>,
}

impl Sample {
    fn new(distance: Value, material: Material) -> Self {
        Self {
            distance,
            material: MaterialValue::Constant(material),
            ior: None,
        }
    }
}

enum MaterialValue {
    Constant(Material),
    Local(Value),
}

impl MaterialValue {
    fn same_constant(&self, other: &Self) -> bool {
        matches!((self, other), (Self::Constant(a), Self::Constant(b)) if a.color == b.color && a.opacity == b.opacity)
    }

    fn value(self) -> Value {
        match self {
            Self::Constant(Material {
                color: [r, g, b],
                opacity,
            }) => [r, g, b, opacity].into(),
            Self::Local(value) => value,
        }
    }
}

pub(super) fn emit_scene(shape: &Shape) -> String {
    let mut block = Block::default();
    let sample = block.shape3(shape, Value::Inline("p".to_owned()));
    let mut wgsl = String::new();
    block.emit(&mut wgsl, "scene_sdf", "f32", sample.distance);
    block.emit(
        &mut wgsl,
        "scene_ior",
        "f32",
        sample.ior.unwrap_or_else(|| 1.0.into()),
    );
    block.emit(
        &mut wgsl,
        "scene_material",
        "vec4<f32>",
        sample.material.value(),
    );
    wgsl
}

fn min_scale<const N: usize>(factor: [f32; N]) -> f32 {
    factor
        .into_iter()
        .map(f32::abs)
        .fold(f32::INFINITY, f32::min)
}

fn float(value: f32) -> String {
    let text = value.to_string();
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}
