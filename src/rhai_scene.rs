use rhai::{Array, Dynamic, Engine, EvalAltResult, FnPtr, NativeCallContext};
use std::cell::Cell;

use crate::scene::{Scene, Shape, Shape2};

type EvalResult<T> = Result<T, Box<EvalAltResult>>;

thread_local! {
    static OPERATOR_SMOOTHNESS: Cell<f32> = const { Cell::new(0.0) };
}

struct SmoothnessGuard(f32);

impl SmoothnessGuard {
    fn push(value: f32) -> Self {
        Self(OPERATOR_SMOOTHNESS.with(|current| current.replace(value)))
    }
}

impl Drop for SmoothnessGuard {
    fn drop(&mut self) {
        OPERATOR_SMOOTHNESS.with(|current| current.set(self.0));
    }
}

pub fn compile(source: &str) -> Result<Scene, String> {
    OPERATOR_SMOOTHNESS.with(|value| value.set(0.0));
    let mut engine = Engine::new();
    engine.register_type_with_name::<Shape>("Shape");
    engine.register_type_with_name::<Shape2>("Sdf2");
    engine.register_fn("sphere", |radius: Dynamic| -> EvalResult<Shape> {
        Ok(Shape::Sphere {
            center: [0.0; 3],
            radius: positive(number(&radius)?)?,
            material: Default::default(),
        })
    });
    engine.register_fn("cube", |size: Dynamic| -> EvalResult<Shape> {
        make_cube(&size, 0.0)
    });
    engine.register_fn(
        "cube",
        |size: Dynamic, rounding: Dynamic| -> EvalResult<Shape> {
            make_cube(&size, number(&rounding)?)
        },
    );
    engine.register_fn(
        "cylinder",
        |radius: Dynamic, height: Dynamic| -> EvalResult<Shape> {
            make_cylinder(&radius, &height, 0.0)
        },
    );
    engine.register_fn(
        "cylinder",
        |radius: Dynamic, height: Dynamic, rounding: Dynamic| -> EvalResult<Shape> {
            make_cylinder(&radius, &height, number(&rounding)?)
        },
    );
    engine.register_fn(
        "cone",
        |radius: Dynamic, height: Dynamic| -> EvalResult<Shape> {
            make_cone(&radius, &Dynamic::from_float(0.0), &height)
        },
    );
    engine.register_fn(
        "cone",
        |bottom: Dynamic, top: Dynamic, height: Dynamic| -> EvalResult<Shape> {
            make_cone(&bottom, &top, &height)
        },
    );
    engine.register_fn("torus", |radius: Dynamic| -> EvalResult<Shape> {
        make_torus(&radius, std::f32::consts::TAU)
    });
    engine.register_fn(
        "torus",
        |radius: Dynamic, angle: Dynamic| -> EvalResult<Shape> {
            make_torus(&radius, number(&angle)?)
        },
    );
    // Temporarily disabled: the sampled centerline map is too expensive for interactive use.
    // engine.register_fn(
    //     "torus_knot",
    //     |major_radius: Dynamic, winding: Array| -> EvalResult<Shape> {
    //         make_torus_knot(&major_radius, None, &winding)
    //     },
    // );
    // engine.register_fn(
    //     "torus_knot",
    //     |major_radius: Dynamic, minor_radius: Dynamic, winding: Array| -> EvalResult<Shape> {
    //         make_torus_knot(&major_radius, Some(&minor_radius), &winding)
    //     },
    // );
    engine.register_fn("circle", |radius: Dynamic| -> EvalResult<Shape2> {
        Ok(Shape2::Circle {
            radius: positive(number(&radius)?)?,
        })
    });
    engine.register_fn(
        "pie",
        |radius: Dynamic, angle: Dynamic| -> EvalResult<Shape2> {
            let angle = positive(number(&angle)?)?;
            if angle > std::f32::consts::TAU {
                return Err("pieのangleは2π以下にしてください".into());
            }
            Ok(Shape2::Pie {
                radius: positive(number(&radius)?)?,
                angle,
            })
        },
    );
    engine.register_fn("rect", |size: Dynamic| -> EvalResult<Shape2> {
        make_rect(&size, None)
    });
    engine.register_fn(
        "rect",
        |size: Dynamic, rounding: Dynamic| -> EvalResult<Shape2> {
            make_rect(&size, Some(rounding))
        },
    );
    engine.register_fn("polygon", |points: Array| -> EvalResult<Shape2> {
        make_polygon(points)
    });
    engine.register_fn(
        "arc",
        |radius: Dynamic, angle: Dynamic| -> EvalResult<Shape2> {
            let angle = positive(number(&angle)?)?;
            if angle > std::f32::consts::TAU {
                return Err("arcのangleは2π以下にしてください".into());
            }
            Ok(Shape2::Arc {
                radius: positive(number(&radius)?)?,
                angle,
            })
        },
    );
    engine.register_fn("line", |b: Array| -> EvalResult<Dynamic> {
        make_line(None, b, None)
    });
    engine.register_fn("line", |a: Array, b: Array| -> EvalResult<Dynamic> {
        make_line(Some(a), b, None)
    });
    engine.register_fn("line", |b: Array, radii: Dynamic| -> EvalResult<Dynamic> {
        make_line(None, b, Some(radii))
    });
    engine.register_fn(
        "line",
        |a: Array, b: Array, radii: Dynamic| -> EvalResult<Dynamic> {
            make_line(Some(a), b, Some(radii))
        },
    );
    engine.register_fn(
        "linear_extrude",
        |profile: Shape2, depth: Dynamic| -> EvalResult<Shape> {
            let depth = positive(number(&depth)?)?;
            Ok(Shape::Extrude2 {
                profile: Box::new(profile),
                half_depth: depth * 0.5,
                material: Default::default(),
            })
        },
    );
    engine.register_fn("rotate_extrude", |profile: Shape2| -> Shape {
        make_revolve(profile, 0.0)
    });
    engine.register_fn(
        "rotate_extrude",
        |profile: Shape2, radial_offset: Dynamic| -> EvalResult<Shape> {
            Ok(make_revolve(profile, number(&radial_offset)?))
        },
    );
    engine.register_fn(
        "translate",
        |shape: Shape, offset: Array| -> EvalResult<Shape> {
            Ok(Shape::Translate {
                offset: vector(&offset)?,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "translate",
        |shape: Shape, z: Dynamic| -> EvalResult<Shape> {
            Ok(Shape::Translate {
                offset: [0.0, 0.0, number(&z)?],
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn("move", |shape: Shape, offset: Array| -> EvalResult<Shape> {
        Ok(Shape::Translate {
            offset: vector(&offset)?,
            shape: Box::new(shape),
        })
    });
    engine.register_fn("move", |shape: Shape, z: Dynamic| -> EvalResult<Shape> {
        Ok(Shape::Translate {
            offset: [0.0, 0.0, number(&z)?],
            shape: Box::new(shape),
        })
    });
    engine.register_fn(
        "move",
        |shape: Shape2, offset: Array| -> EvalResult<Shape2> {
            let offset = vector2_array(&offset)?;
            Ok(Shape2::Translate {
                offset,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "translate",
        |shape: Shape2, offset: Array| -> EvalResult<Shape2> {
            let [x, y] = vector2_array(&offset)?;
            Ok(Shape2::Translate {
                offset: [x, y],
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn("scale", |shape: Shape, scale: Array| -> EvalResult<Shape> {
        let factor = vector(&scale)?;
        if factor.iter().any(|value| value.abs() <= f32::EPSILON) {
            return Err("scaleの各値は0以外にしてください".into());
        }
        Ok(Shape::Scale {
            factor,
            shape: Box::new(shape),
        })
    });
    engine.register_fn(
        "scale",
        |shape: Shape, scale: Dynamic| -> EvalResult<Shape> {
            let scale = positive(number(&scale)?)?;
            Ok(Shape::Scale {
                factor: [scale; 3],
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn("mat", |shape: Shape, values: Array| -> EvalResult<Shape> {
        let matrix = matrix4(&values)?;
        let inverse = inverse4(matrix)
            .ok_or_else(|| Box::<EvalAltResult>::from("matには可逆な行列を指定してください"))?;
        let distance_scale = matrix_scale_bound4(matrix, inverse);
        Ok(Shape::Matrix {
            matrix,
            inverse,
            distance_scale,
            shape: Box::new(shape),
        })
    });
    engine.register_fn(
        "mat",
        |shape: Shape2, values: Array| -> EvalResult<Shape2> {
            let matrix = matrix3(&values)?;
            let inverse = inverse3(matrix)
                .ok_or_else(|| Box::<EvalAltResult>::from("matには可逆な行列を指定してください"))?;
            let distance_scale = matrix_scale_bound3(matrix, inverse);
            Ok(Shape2::Matrix {
                matrix,
                inverse,
                distance_scale,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn("bend", |shape: Shape, amount: Array| -> EvalResult<Shape> {
        Ok(Shape::bend(vector(&amount)?, shape))
    });
    engine.register_fn(
        "bend",
        |shape: Shape2, amount: Array| -> EvalResult<Shape2> {
            Ok(Shape::bend2(vector2_array(&amount)?, shape))
        },
    );
    engine.register_fn(
        "elongate",
        |shape: Shape, half_length: Array| -> EvalResult<Shape> {
            let half_length = vector(&half_length)?;
            if half_length.iter().any(|value| *value < 0.0) {
                return Err("elongateの各値は0以上にしてください".into());
            }
            Ok(Shape::Elongate {
                half_length,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "elongate",
        |shape: Shape2, half_length: Array| -> EvalResult<Shape2> {
            let half_length = vector2_array(&half_length)?;
            if half_length.iter().any(|value| *value < 0.0) {
                return Err("elongateの各値は0以上にしてください".into());
            }
            Ok(Shape2::Elongate {
                half_length,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "scale",
        |shape: Shape2, scale: Dynamic| -> EvalResult<Shape2> {
            let factor = vector2_dynamic(&scale)?;
            if factor.iter().any(|v| v.abs() <= f32::EPSILON) {
                return Err("scaleの各値は0以外にしてください".into());
            }
            Ok(Shape2::Scale {
                factor,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "scale",
        |shape: Shape2, scale: Array| -> EvalResult<Shape2> {
            let factor = vector2_array(&scale)?;
            if factor.iter().any(|v| v.abs() <= f32::EPSILON) {
                return Err("scaleの各値は0以外にしてください".into());
            }
            Ok(Shape2::Scale {
                factor,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "rotate",
        |shape: Shape, rotation: Array| -> EvalResult<Shape> {
            let radians = vector(&rotation)?;
            Ok(Shape::Rotate {
                degrees: radians.map(f32::to_degrees),
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "rotate",
        |shape: Shape, angle: Dynamic| -> EvalResult<Shape> {
            Ok(Shape::Rotate {
                degrees: [0.0, 0.0, number(&angle)?.to_degrees()],
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "rotate",
        |shape: Shape2, angle: Dynamic| -> EvalResult<Shape2> {
            Ok(Shape2::Rotate {
                radians: number(&angle)?,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "offset",
        |shape: Shape, amount: Dynamic| -> EvalResult<Shape> {
            Ok(Shape::Offset {
                amount: number(&amount)?,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "offset",
        |shape: Shape2, amount: Dynamic| -> EvalResult<Shape2> {
            Ok(Shape2::Offset {
                amount: number(&amount)?,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "shell",
        |shape: Shape, thickness: Dynamic| -> EvalResult<Shape> {
            let thickness = positive(number(&thickness)?)?;
            Ok(Shape::Shell {
                thickness,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "shell",
        |shape: Shape2, thickness: Dynamic| -> EvalResult<Shape2> {
            let thickness = positive(number(&thickness)?)?;
            Ok(Shape2::Shell {
                thickness,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "color",
        |shape: Shape, values: Array| -> EvalResult<Shape> {
            let channels = values.iter().map(number).collect::<EvalResult<Vec<_>>>()?;
            let rgba = match channels.as_slice() {
                [r, g, b] => [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), 1.0],
                [r, g, b, a] => [
                    r.clamp(0.0, 1.0),
                    g.clamp(0.0, 1.0),
                    b.clamp(0.0, 1.0),
                    a.clamp(0.0, 1.0),
                ],
                _ => return Err("colorにはRGBまたはRGBA配列を指定してください".into()),
            };
            Ok(set_color(shape, rgba))
        },
    );
    engine.register_fn("color", |shape: Shape, hex: String| -> EvalResult<Shape> {
        let rgba = parse_hex_rgba(&hex).map_err(Box::<EvalAltResult>::from)?;
        Ok(set_color(shape, rgba))
    });
    engine.register_fn("rgb", |hex: String| -> EvalResult<Array> {
        let color = parse_hex_rgb(&hex).map_err(Box::<EvalAltResult>::from)?;
        Ok(color
            .into_iter()
            .map(|channel| Dynamic::from_float(channel as f64))
            .collect())
    });
    engine.register_fn("hex2rgba", |hex: String| -> EvalResult<Array> {
        let color = parse_hex_rgba(&hex).map_err(Box::<EvalAltResult>::from)?;
        Ok(color
            .into_iter()
            .map(|v| Dynamic::from_float(v as f64))
            .collect())
    });
    engine.register_fn(
        "opacity",
        |shape: Shape, alpha: Dynamic| -> EvalResult<Shape> {
            Ok(Shape::MaterialOpacity {
                opacity: unit(&alpha)?,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn(
        "alpha",
        |shape: Shape, alpha: Dynamic| -> EvalResult<Shape> {
            let opacity = unit(&alpha)?;
            Ok(Shape::MaterialOpacity {
                opacity,
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn("deg2rad", |degrees: Dynamic| -> EvalResult<f64> {
        Ok((number(&degrees)? as f64).to_radians())
    });
    engine.register_fn(
        "morph",
        |a: Shape, b: Shape, amount: Dynamic| -> EvalResult<Shape> {
            Ok(Shape::Morph {
                a: Box::new(a),
                b: Box::new(b),
                x: number(&amount)?,
            })
        },
    );
    engine.register_fn(
        "morph",
        |a: Shape2, b: Shape2, amount: Dynamic| -> EvalResult<Shape2> {
            Ok(Shape2::Morph {
                a: Box::new(a),
                b: Box::new(b),
                x: number(&amount)?,
            })
        },
    );
    engine.register_fn(
        "smoothness",
        |context: NativeCallContext, value: Dynamic, callback: FnPtr| -> EvalResult<Dynamic> {
            let value = nonnegative(number(&value)?)?;
            let _guard = SmoothnessGuard::push(value);
            callback.call_within_context(&context, ())
        },
    );

    register_csg(
        &mut engine,
        "union",
        |k, shapes| Shape::SmoothUnion { k, shapes },
        |k, shapes| Shape2::SmoothUnion { k, shapes },
    );
    register_csg(
        &mut engine,
        "uni",
        |k, shapes| Shape::SmoothUnion { k, shapes },
        |k, shapes| Shape2::SmoothUnion { k, shapes },
    );
    register_csg(
        &mut engine,
        "smooth_union",
        |k, shapes| Shape::SmoothUnion { k, shapes },
        |k, shapes| Shape2::SmoothUnion { k, shapes },
    );
    register_csg(
        &mut engine,
        "difference",
        |k, shapes| Shape::SmoothDifference { k, shapes },
        |k, shapes| Shape2::SmoothDifference { k, shapes },
    );
    register_csg(
        &mut engine,
        "intersection",
        |k, shapes| Shape::SmoothIntersection { k, shapes },
        |k, shapes| Shape2::SmoothIntersection { k, shapes },
    );
    register_csg(
        &mut engine,
        "int",
        |k, shapes| Shape::SmoothIntersection { k, shapes },
        |k, shapes| Shape2::SmoothIntersection { k, shapes },
    );
    register_shape_operators(&mut engine);
    engine.register_fn(
        "difference",
        |base: Shape, rest: Array| -> EvalResult<Dynamic> {
            build_difference_csg(
                shape_and_rest(Dynamic::from(base), rest),
                OPERATOR_SMOOTHNESS.with(Cell::get),
            )
        },
    );
    engine.register_fn(
        "difference",
        |base: Shape2, rest: Array| -> EvalResult<Dynamic> {
            build_difference_csg(
                shape_and_rest(Dynamic::from(base), rest),
                OPERATOR_SMOOTHNESS.with(Cell::get),
            )
        },
    );
    engine.register_fn(
        "difference",
        |base: Shape, rest: Array, smoothness: Dynamic| -> EvalResult<Dynamic> {
            build_difference_csg(
                shape_and_rest(Dynamic::from(base), rest),
                nonnegative(number(&smoothness)?)?,
            )
        },
    );
    engine.register_fn(
        "difference",
        |base: Shape2, rest: Array, smoothness: Dynamic| -> EvalResult<Dynamic> {
            build_difference_csg(
                shape_and_rest(Dynamic::from(base), rest),
                nonnegative(number(&smoothness)?)?,
            )
        },
    );
    engine.register_fn("dif", |base: Shape, rest: Array| -> EvalResult<Dynamic> {
        build_difference_csg(
            shape_and_rest(Dynamic::from(base), rest),
            OPERATOR_SMOOTHNESS.with(Cell::get),
        )
    });
    engine.register_fn("dif", |base: Shape2, rest: Array| -> EvalResult<Dynamic> {
        build_difference_csg(
            shape_and_rest(Dynamic::from(base), rest),
            OPERATOR_SMOOTHNESS.with(Cell::get),
        )
    });
    engine.register_fn("hull", |items: Array| -> EvalResult<Shape> {
        Ok(Shape::hull(shapes(items)?))
    });
    engine.register_fn("minkowski", |items: Array| -> EvalResult<Shape> {
        Ok(Shape::minkowski(shapes(items)?))
    });

    engine
        .eval::<Dynamic>(source)
        .map_err(|error| format!("Rhai: {error}"))
        .and_then(|value| {
            into_scene_shape(value)
                .map(Scene::new)
                .map_err(|error| format!("Rhai: {error}"))
        })
}

fn into_scene_shape(value: Dynamic) -> EvalResult<Shape> {
    if let Some(shape) = value.clone().try_cast::<Shape>() {
        Ok(shape)
    } else if let Some(profile) = value.try_cast::<Shape2>() {
        Ok(extrude_profile(profile, 1.0))
    } else {
        Err("シーンの最後の式はSdf2またはSdf3形状にしてください".into())
    }
}

fn extrude_profile(profile: Shape2, depth: f32) -> Shape {
    Shape::Extrude2 {
        profile: Box::new(profile),
        half_depth: depth * 0.5,
        material: Default::default(),
    }
}

fn make_revolve(profile: Shape2, radial_offset: f32) -> Shape {
    Shape::Revolve2 {
        profile: Box::new(profile),
        radial_offset,
        material: Default::default(),
    }
}

fn into_shape3(value: Dynamic) -> EvalResult<Shape> {
    if let Some(shape) = value.clone().try_cast::<Shape>() {
        Ok(shape)
    } else if let Some(profile) = value.try_cast::<Shape2>() {
        Ok(extrude_profile(profile, 1.0))
    } else {
        Err("配列にはSdf2またはSdf3形状を指定してください".into())
    }
}

fn register_shape_operators(engine: &mut Engine) {
    for op in ["+", "-", "*"] {
        engine.register_fn(op, move |a: Shape, b: Shape| -> Shape {
            combine_shapes(op, a, b)
        });
        engine.register_fn(op, move |a: Shape, b: Shape2| -> Shape {
            combine_shapes(op, a, extrude_profile(b, 1.0))
        });
        engine.register_fn(op, move |a: Shape2, b: Shape| -> Shape {
            combine_shapes(op, extrude_profile(a, 1.0), b)
        });
        engine.register_fn(op, move |a: Shape2, b: Shape2| -> Shape2 {
            combine_shapes2(op, a, b)
        });
    }
}

fn combine_shapes2(op: &str, a: Shape2, b: Shape2) -> Shape2 {
    let k = OPERATOR_SMOOTHNESS.with(Cell::get);
    let shapes = vec![a, b];
    match op {
        "+" => Shape2::SmoothUnion { k, shapes },
        "-" => Shape2::SmoothDifference { k, shapes },
        _ => Shape2::SmoothIntersection { k, shapes },
    }
}

fn combine_shapes(op: &str, a: Shape, b: Shape) -> Shape {
    let k = OPERATOR_SMOOTHNESS.with(Cell::get);
    let shapes = vec![a, b];
    match op {
        "+" => Shape::SmoothUnion { k, shapes },
        "-" => Shape::SmoothDifference { k, shapes },
        _ => Shape::SmoothIntersection { k, shapes },
    }
}

fn register_csg(
    engine: &mut Engine,
    name: &str,
    build3: fn(f32, Vec<Shape>) -> Shape,
    build2: fn(f32, Vec<Shape2>) -> Shape2,
) {
    engine.register_fn(
        name,
        move |smoothness: Dynamic, items: Array| -> EvalResult<Dynamic> {
            build_csg(nonnegative(number(&smoothness)?)?, items, build3, build2)
        },
    );
    engine.register_fn(name, move |items: Array| -> EvalResult<Dynamic> {
        let smoothness = OPERATOR_SMOOTHNESS.with(Cell::get);
        build_csg(smoothness, items, build3, build2)
    });
    engine.register_fn(
        name,
        move |items: Array, smoothness: Dynamic| -> EvalResult<Dynamic> {
            build_csg(nonnegative(number(&smoothness)?)?, items, build3, build2)
        },
    );
}

fn build_csg(
    smoothness: f32,
    items: Array,
    build3: fn(f32, Vec<Shape>) -> Shape,
    build2: fn(f32, Vec<Shape2>) -> Shape2,
) -> EvalResult<Dynamic> {
    if items.len() == 1 {
        return Ok(items.into_iter().next().expect("one input shape"));
    }
    if items.is_empty() {
        return Err("形状配列を空にできません".into());
    }
    if items.iter().all(|item| item.is::<Shape2>()) {
        let shapes = items
            .into_iter()
            .map(|item| {
                item.try_cast::<Shape2>()
                    .ok_or_else(|| Box::<EvalAltResult>::from("配列に2D形状を指定してください"))
            })
            .collect::<EvalResult<Vec<_>>>()?;
        return Ok(Dynamic::from(build2(smoothness, shapes)));
    }
    Ok(Dynamic::from(build3(smoothness, shapes(items)?)))
}

fn shape_and_rest(base: Dynamic, rest: Array) -> Array {
    let mut items = Vec::with_capacity(rest.len() + 1);
    items.push(base);
    items.extend(rest);
    items
}

fn build_difference_csg(items: Array, smoothness: f32) -> EvalResult<Dynamic> {
    build_csg(
        smoothness,
        items,
        |k, shapes| Shape::SmoothDifference { k, shapes },
        |k, shapes| Shape2::SmoothDifference { k, shapes },
    )
}

fn nonnegative(value: f32) -> EvalResult<f32> {
    if value < 0.0 {
        return Err("値は0以上にしてください".into());
    }
    Ok(value)
}

fn matrix_rows(values: &Array, dimension: usize) -> EvalResult<Vec<Vec<f32>>> {
    if values.len() == dimension
        && values
            .first()
            .and_then(|value| value.clone().try_cast::<Array>())
            .is_some()
    {
        values
            .iter()
            .map(|row| {
                let row = row.clone().try_cast::<Array>().ok_or_else(|| {
                    Box::<EvalAltResult>::from("行列は同じ長さの行配列で指定してください")
                })?;
                if row.len() != dimension {
                    return Err("行列は正方行列で指定してください".into());
                }
                row.iter().map(number).collect()
            })
            .collect()
    } else if values.len() == dimension * dimension {
        values
            .chunks(dimension)
            .map(|row| row.iter().map(number).collect())
            .collect()
    } else {
        Err(format!("{dimension}x{dimension}の行列を指定してください").into())
    }
}

fn matrix4(values: &Array) -> EvalResult<[[f32; 4]; 4]> {
    let n = if values.len() == 9 || values.len() == 3 {
        3
    } else {
        4
    };
    let rows = matrix_rows(values, n)?;
    let mut matrix = [[0.0; 4]; 4];
    for i in 0..4 {
        matrix[i][i] = 1.0;
    }
    for i in 0..n {
        for j in 0..n {
            matrix[i][j] = rows[i][j];
        }
    }
    if n == 4
        && (matrix[3][0].abs() > 1.0e-6
            || matrix[3][1].abs() > 1.0e-6
            || matrix[3][2].abs() > 1.0e-6
            || (matrix[3][3] - 1.0).abs() > 1.0e-6)
    {
        return Err("Mat4はアフィン変換（最終行[0,0,0,1]）にしてください".into());
    }
    Ok(matrix)
}

fn matrix3(values: &Array) -> EvalResult<[[f32; 3]; 3]> {
    let n = if values.len() == 4 || values.len() == 2 {
        2
    } else {
        3
    };
    let rows = matrix_rows(values, n)?;
    let mut matrix = [[0.0; 3]; 3];
    for i in 0..3 {
        matrix[i][i] = 1.0;
    }
    for i in 0..n {
        for j in 0..n {
            matrix[i][j] = rows[i][j];
        }
    }
    if n == 3
        && (matrix[2][0].abs() > 1.0e-6
            || matrix[2][1].abs() > 1.0e-6
            || (matrix[2][2] - 1.0).abs() > 1.0e-6)
    {
        return Err("2D Mat3はアフィン変換（最終行[0,0,1]）にしてください".into());
    }
    Ok(matrix)
}

fn inverse4(matrix: [[f32; 4]; 4]) -> Option<[[f32; 4]; 4]> {
    let mut a = [[0.0; 8]; 4];
    for i in 0..4 {
        for j in 0..4 {
            a[i][j] = matrix[i][j];
        }
        a[i][4 + i] = 1.0;
    }
    for col in 0..4 {
        let pivot = (col..4)
            .max_by(|&a_row, &b_row| a[a_row][col].abs().total_cmp(&a[b_row][col].abs()))?;
        if a[pivot][col].abs() < 1.0e-10 {
            return None;
        }
        a.swap(col, pivot);
        let divisor = a[col][col];
        for j in 0..8 {
            a[col][j] /= divisor;
        }
        for row in 0..4 {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            for j in 0..8 {
                a[row][j] -= factor * a[col][j];
            }
        }
    }
    let mut inverse = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            inverse[i][j] = a[i][j + 4];
        }
    }
    Some(inverse)
}

fn inverse3(m: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let mut a = [[0.0; 6]; 3];
    for i in 0..3 {
        for j in 0..3 {
            a[i][j] = m[i][j];
        }
        a[i][3 + i] = 1.0;
    }
    for col in 0..3 {
        let pivot = (col..3)
            .max_by(|&a_row, &b_row| a[a_row][col].abs().total_cmp(&a[b_row][col].abs()))?;
        if a[pivot][col].abs() < 1.0e-10 {
            return None;
        }
        a.swap(col, pivot);
        let divisor = a[col][col];
        for j in 0..6 {
            a[col][j] /= divisor;
        }
        for row in 0..3 {
            if row == col {
                continue;
            }
            let factor = a[row][col];
            for j in 0..6 {
                a[row][j] -= factor * a[col][j];
            }
        }
    }
    let mut inverse = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            inverse[i][j] = a[i][j + 3];
        }
    }
    Some(inverse)
}

fn matrix_scale_bound4(matrix: [[f32; 4]; 4], inverse: [[f32; 4]; 4]) -> f32 {
    linear_scale_bound(3, |r, c| matrix[r][c], |r, c| inverse[r][c])
}

fn matrix_scale_bound3(matrix: [[f32; 3]; 3], inverse: [[f32; 3]; 3]) -> f32 {
    linear_scale_bound(2, |r, c| matrix[r][c], |r, c| inverse[r][c])
}

fn linear_scale_bound(
    n: usize,
    m: impl Fn(usize, usize) -> f32,
    inv: impl Fn(usize, usize) -> f32,
) -> f32 {
    let mut norms = vec![0.0; n];
    for c in 0..n {
        norms[c] = (0..n).map(|r| m(r, c).powi(2)).sum::<f32>().sqrt();
    }
    let orthogonal = (0..n).all(|a| {
        ((a + 1)..n).all(|b| {
            let dot = (0..n).map(|r| m(r, a) * m(r, b)).sum::<f32>();
            dot.abs() <= 1.0e-5 * norms[a].max(1.0) * norms[b].max(1.0)
        })
    });
    if orthogonal {
        return norms.into_iter().fold(f32::INFINITY, f32::min);
    }
    let inverse_frobenius = (0..n)
        .flat_map(|r| (0..n).map(move |c| (r, c)))
        .map(|(r, c)| inv(r, c).powi(2))
        .sum::<f32>()
        .sqrt();
    (1.0 / inverse_frobenius.max(1.0e-20)).max(1.0e-8)
}

fn shapes(items: Array) -> EvalResult<Vec<Shape>> {
    items.into_iter().map(into_shape3).collect()
}

fn make_cube(size: &Dynamic, rounding: f32) -> EvalResult<Shape> {
    let dimensions = vector3_dynamic(size)?;
    if dimensions.iter().any(|v| *v <= 0.0) {
        return Err("cubeの寸法は0より大きくしてください".into());
    }
    let half_size = dimensions.map(|v| v * 0.5);
    let max_rounding = half_size.iter().copied().fold(f32::INFINITY, f32::min);
    if rounding < 0.0 || rounding > max_rounding {
        return Err("cubeのroundは0以上かつ最小半寸法以下にしてください".into());
    }
    Ok(Shape::Box {
        center: [0.0; 3],
        half_size,
        rounding,
        material: Default::default(),
    })
}

fn make_cylinder(radius: &Dynamic, height: &Dynamic, rounding: f32) -> EvalResult<Shape> {
    let radius = positive(number(radius)?)?;
    let height = positive(number(height)?)?;
    if rounding < 0.0 || rounding > radius.min(height * 0.5) {
        return Err("cylinderのroundは0以上かつ半径・半高さ以下にしてください".into());
    }
    Ok(Shape::Cylinder {
        center: [0.0; 3],
        radius,
        height,
        rounding,
        material: Default::default(),
    })
}

fn make_cone(bottom: &Dynamic, top: &Dynamic, height: &Dynamic) -> EvalResult<Shape> {
    let bottom_radius = number(bottom)?;
    let top_radius = number(top)?;
    let height = positive(number(height)?)?;
    if bottom_radius < 0.0 || top_radius < 0.0 || (bottom_radius == 0.0 && top_radius == 0.0) {
        return Err("coneの半径は0以上で、少なくとも一方は0より大きくしてください".into());
    }
    Ok(Shape::Cone {
        center: [0.0; 3],
        bottom_radius,
        top_radius,
        height,
        material: Default::default(),
    })
}

fn make_torus(radius: &Dynamic, angle: f32) -> EvalResult<Shape> {
    let radius = positive(number(radius)?)?;
    if angle <= 0.0 || angle > std::f32::consts::TAU {
        return Err("torusのangleは0より大きく2π以下にしてください".into());
    }
    Ok(Shape::Torus {
        center: [0.0; 3],
        radius,
        angle,
        material: Default::default(),
    })
}

#[allow(dead_code)] // Temporarily disabled together with the Rhai registration.
fn make_torus_knot(
    major_radius: &Dynamic,
    minor_radius: Option<&Dynamic>,
    winding: &Array,
) -> EvalResult<Shape> {
    let major_radius = positive(number(major_radius)?)?;
    let minor_radius = match minor_radius {
        Some(value) => positive(number(value)?)?,
        None => major_radius * 0.5,
    };
    let winding = torus_winding(winding)?;
    Ok(Shape::TorusKnot {
        major_radius,
        minor_radius,
        winding,
        material: Default::default(),
    })
}

#[allow(dead_code)]
fn torus_winding(values: &Array) -> EvalResult<[i32; 2]> {
    let [p, q] = values.as_slice() else {
        return Err("torus_knotのpqには[p, q]を指定してください".into());
    };
    let p = p
        .as_int()
        .map_err(|_| Box::<EvalAltResult>::from("torus_knotのpとqは整数にしてください"))?;
    let q = q
        .as_int()
        .map_err(|_| Box::<EvalAltResult>::from("torus_knotのpとqは整数にしてください"))?;
    if !(1..=32).contains(&p) || !(1..=32).contains(&q) {
        return Err("torus_knotのpとqは1から32の整数にしてください".into());
    }
    if gcd(p, q) != 1 {
        return Err("torus_knotのpとqは互いに素な整数にしてください".into());
    }
    Ok([p as i32, q as i32])
}

#[allow(dead_code)]
fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

fn make_rect(size: &Dynamic, rounding: Option<Dynamic>) -> EvalResult<Shape2> {
    let half_size = vector2_dynamic(size)?.map(|v| positive(v).unwrap_or(0.0) * 0.5);
    if half_size.iter().any(|v| *v <= 0.0) {
        return Err("rectの寸法は0より大きくしてください".into());
    }
    let mut radii = [0.0; 4];
    if let Some(rounding) = rounding {
        if rounding.is_array() {
            let values = rounding.clone().cast::<Array>();
            let [a, b, c, d] = values.as_slice() else {
                return Err(
                    "rectの角丸配列は4要素 [左上,右上,右下,左下] で指定してください".into(),
                );
            };
            radii = [number(a)?, number(b)?, number(c)?, number(d)?];
        } else {
            radii = [number(&rounding)?; 4];
        }
    }
    let max_radius = half_size[0].min(half_size[1]);
    if radii.iter().any(|r| *r < 0.0 || *r > max_radius) {
        return Err("rectの角丸は0以上かつ最小半寸法以下にしてください".into());
    }
    Ok(Shape2::Rect { half_size, radii })
}

fn make_polygon(points: Array) -> EvalResult<Shape2> {
    if points.len() < 3 || points.len() > 32 {
        return Err("polygonには3〜32個の頂点を指定してください".into());
    }
    let points = points
        .into_iter()
        .map(|item| {
            let values = item
                .try_cast::<Array>()
                .ok_or_else(|| "polygonの各頂点は[x,y]で指定してください".to_owned())?;
            let [x, y] = values.as_slice() else {
                return Err("polygonの各頂点は[x,y]で指定してください".to_owned());
            };
            Ok([
                number(x).map_err(|e| e.to_string())?,
                number(y).map_err(|e| e.to_string())?,
            ])
        })
        .collect::<Result<Vec<_>, String>>()
        .map_err(Box::<EvalAltResult>::from)?;
    Ok(Shape2::Polygon { points })
}

fn make_line(a: Option<Array>, b: Array, radii: Option<Dynamic>) -> EvalResult<Dynamic> {
    let end = vector_dynamic_array(&b)?;
    let dimension = end.len();
    if dimension != 2 && dimension != 3 {
        return Err("lineの座標は2Dまたは3Dベクトルで指定してください".into());
    }
    let start = if let Some(a) = a {
        let start = vector_dynamic_array(&a)?;
        if start.len() != dimension {
            return Err("lineの始点と終点は同じ次元で指定してください".into());
        }
        start
    } else {
        vec![0.0; dimension]
    };
    let radii = if let Some(r) = radii {
        radii_dynamic(&r)?
    } else {
        [0.0; 2]
    };
    if radii.iter().any(|r| *r < 0.0) {
        return Err("lineの半径は0以上にしてください".into());
    }
    if dimension == 2 {
        Ok(Dynamic::from(Shape2::Line {
            a: [start[0], start[1]],
            b: [end[0], end[1]],
            radii,
        }))
    } else {
        Ok(Dynamic::from(Shape::Line {
            a: [start[0], start[1], start[2]],
            b: [end[0], end[1], end[2]],
            radii,
            material: Default::default(),
        }))
    }
}

fn vector2_dynamic(value: &Dynamic) -> EvalResult<[f32; 2]> {
    if let Ok(scalar) = number(value) {
        return Ok([scalar, scalar]);
    }
    let values = value
        .clone()
        .try_cast::<Array>()
        .ok_or_else(|| Box::<EvalAltResult>::from("2D寸法は数値または[x,y]で指定してください"))?;
    let [x, y] = values.as_slice() else {
        return Err("2Dベクトルには2つの値が必要です".into());
    };
    Ok([number(x)?, number(y)?])
}

fn vector2_array(values: &Array) -> EvalResult<[f32; 2]> {
    let [x, y] = values.as_slice() else {
        return Err("2Dベクトルには2つの値が必要です".into());
    };
    Ok([number(x)?, number(y)?])
}

fn vector3_dynamic(value: &Dynamic) -> EvalResult<[f32; 3]> {
    if let Ok(scalar) = number(value) {
        return Ok([scalar, scalar, scalar]);
    }
    let values = value
        .clone()
        .try_cast::<Array>()
        .ok_or_else(|| Box::<EvalAltResult>::from("3D寸法は数値または[x,y,z]で指定してください"))?;
    vector(&values)
}

fn vector_dynamic_array(values: &Array) -> EvalResult<Vec<f32>> {
    values.iter().map(number).collect()
}

fn radii_dynamic(value: &Dynamic) -> EvalResult<[f32; 2]> {
    if let Ok(radius) = number(value) {
        return Ok([radius, radius]);
    }
    let values = value
        .clone()
        .try_cast::<Array>()
        .ok_or_else(|| Box::<EvalAltResult>::from("半径は数値または[r1,r2]で指定してください"))?;
    let [a, b] = values.as_slice() else {
        return Err("半径配列は2要素で指定してください".into());
    };
    Ok([number(a)?, number(b)?])
}

fn vector(values: &Array) -> EvalResult<[f32; 3]> {
    let [x, y, z] = values.as_slice() else {
        return Err("座標にはx, y, zの3つの値が必要です".into());
    };
    Ok([number(x)?, number(y)?, number(z)?])
}

fn number(value: &Dynamic) -> EvalResult<f32> {
    let number = value
        .as_float()
        .or_else(|_| value.as_int().map(|integer| integer as f64))
        .map_err(|_| Box::<EvalAltResult>::from("数値を指定してください"))? as f32;
    if !number.is_finite() {
        return Err("数値は有限値にしてください".into());
    }
    Ok(number)
}

fn positive(value: f32) -> EvalResult<f32> {
    if value <= 0.0 {
        return Err("値は0より大きくしてください".into());
    }
    Ok(value)
}

fn unit(value: &Dynamic) -> EvalResult<f32> {
    let value = number(value)?;
    if !(0.0..=1.0).contains(&value) {
        return Err("色と不透明度は0〜1にしてください".into());
    }
    Ok(value)
}

fn parse_hex_rgb(hex: &str) -> Result<[f32; 3], &'static str> {
    let rgba = parse_hex_rgba(hex)?;
    Ok([rgba[0], rgba[1], rgba[2]])
}

fn parse_hex_rgba(hex: &str) -> Result<[f32; 4], &'static str> {
    let digits = hex.strip_prefix('#').unwrap_or(hex);
    if !digits.is_ascii() {
        return Err("不正な16進カラーコードです");
    }
    let channels = match digits.len() {
        2 => {
            let gray = u8::from_str_radix(digits, 16).map_err(|_| "不正な16進カラーコードです")?;
            [gray, gray, gray, 255]
        }
        3 | 4 => {
            let mut rgba = [0_u8; 4];
            for (index, ch) in digits.chars().enumerate() {
                rgba[index] = ch.to_digit(16).ok_or("不正な16進カラーコードです")? as u8 * 17;
            }
            if digits.len() == 3 {
                rgba[3] = 255;
            }
            rgba
        }
        6 | 8 => {
            let mut rgba = [0_u8; 4];
            let color_channels = if digits.len() == 6 { 3 } else { 4 };
            for (index, channel) in rgba.iter_mut().take(color_channels).enumerate() {
                *channel = u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16)
                    .map_err(|_| "不正な16進カラーコードです")?;
            }
            if digits.len() == 6 {
                rgba[3] = 255;
            }
            rgba
        }
        _ => return Err("カラーコードは #GG、#RGB、#RGBA、#RRGGBB、#RRGGBBAA形式にしてください"),
    };
    Ok(channels.map(|channel| channel as f32 / 255.0))
}

fn set_color(shape: Shape, rgba: [f32; 4]) -> Shape {
    let shape = Shape::MaterialColor {
        color: [rgba[0], rgba[1], rgba[2]],
        shape: Box::new(shape),
    };
    if rgba[3] >= 1.0 {
        shape
    } else {
        Shape::MaterialOpacity {
            opacity: rgba[3],
            shape: Box::new(shape),
        }
    }
}
