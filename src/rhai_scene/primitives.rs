use rhai::{Array, Dynamic, Engine, EvalAltResult};

use crate::scene::{Shape, Shape2};

use super::{
    EvalResult,
    values::{
        number, positive, radii_dynamic, vector_dynamic_array, vector2_dynamic, vector3_dynamic,
    },
};

pub(super) fn register(engine: &mut Engine) {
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
    engine.register_fn(
        "torus_knot",
        |major_radius: Dynamic, winding: Array| -> EvalResult<Shape> {
            make_torus_knot(&major_radius, None, &winding)
        },
    );
    engine.register_fn(
        "torus_knot",
        |major_radius: Dynamic, minor_radius: Dynamic, winding: Array| -> EvalResult<Shape> {
            make_torus_knot(&major_radius, Some(&minor_radius), &winding)
        },
    );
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
