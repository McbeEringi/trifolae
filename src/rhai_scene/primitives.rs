use std::f32::consts::{PI, TAU};

use rhai::{Array, Dynamic, Engine, Map};

use crate::scene::{Shape, Shape2};

use super::{
    EvalResult,
    values::{array, nonnegative, num_option, number, numbers, options, positive, required, splat},
};

const SIZE: f32 = 10.0;

pub(super) fn register(engine: &mut Engine) {
    engine.register_fn("circle", || circle(SIZE));
    engine.register_fn("circle", |r: Dynamic| circle(number(&r)?));
    engine.register_fn("circle", |args: Map| {
        options(&args, &["r", "d"])?;
        circle(radius_option(&args, "r", "d", SIZE)?)
    });
    engine.register_fn("sphere", || sphere(SIZE));
    engine.register_fn("sphere", |r: Dynamic| sphere(number(&r)?));
    engine.register_fn("sphere", |args: Map| {
        options(&args, &["r", "d"])?;
        sphere(radius_option(&args, "r", "d", SIZE)?)
    });

    engine.register_fn("pie", || pie(SIZE, PI, 0.0));
    engine.register_fn("pie", |r: Dynamic| pie(number(&r)?, PI, 0.0));
    engine.register_fn("pie", |r: Dynamic, angle: Dynamic| {
        pie(number(&r)?, number(&angle)?, 0.0)
    });
    engine.register_fn("pie", |r: Dynamic, angle: Dynamic, round: Dynamic| {
        pie(number(&r)?, number(&angle)?, number(&round)?)
    });
    engine.register_fn("pie", |args: Map| {
        options(&args, &["r", "d", "angle", "round"])?;
        pie(
            radius_option(&args, "r", "d", SIZE)?,
            num_option(&args, "angle", PI)?,
            num_option(&args, "round", 0.0)?,
        )
    });
    engine.register_fn("arc", || arc(SIZE, PI));
    engine.register_fn("arc", |r: Dynamic| arc(number(&r)?, PI));
    engine.register_fn("arc", |r: Dynamic, angle: Dynamic| {
        arc(number(&r)?, number(&angle)?)
    });
    engine.register_fn("arc", |args: Map| {
        options(&args, &["r", "angle"])?;
        arc(
            num_option(&args, "r", SIZE)?,
            num_option(&args, "angle", PI)?,
        )
    });
    engine.register_fn("rect", || rect([SIZE; 2], [0.0; 4]));
    engine.register_fn("rect", |size: Dynamic| rect(splat(&size)?, [0.0; 4]));
    engine.register_fn("rect", |size: Dynamic, round: Dynamic| {
        rect(splat(&size)?, splat(&round)?)
    });
    engine.register_fn("rect", |args: Map| {
        options(&args, &["size", "round"])?;
        rect(
            args.get("size").map_or(Ok([SIZE; 2]), splat)?,
            args.get("round").map_or(Ok([0.0; 4]), splat)?,
        )
    });
    engine.register_fn("polygon", polygon);
    engine.register_fn("polygon", |args: Map| {
        options(&args, &["points"])?;
        polygon(array(required(&args, "points")?)?)
    });

    engine.register_fn("cube", || cube([SIZE; 3], 0.0, None));
    engine.register_fn("cube", |size: Dynamic| cube(splat(&size)?, 0.0, None));
    engine.register_fn("cube", |size: Dynamic, r: Dynamic| {
        cube(splat(&size)?, number(&r)?, None)
    });
    engine.register_fn(
        "cube",
        |size: Dynamic, rx: Dynamic, ry: Dynamic, rz: Dynamic| {
            cube(
                splat(&size)?,
                0.0,
                Some([splat(&rx)?, splat(&ry)?, splat(&rz)?]),
            )
        },
    );
    engine.register_fn("cube", |args: Map| {
        options(&args, &["size", "r", "rx", "ry", "rz"])?;
        let size = args.get("size").map_or(Ok([SIZE; 3]), splat)?;
        let r = num_option(&args, "r", 0.0)?;
        let axes = ["rx", "ry", "rz"];
        let edges = if axes.iter().any(|key| args.contains_key(*key)) {
            let mut edges = [[r; 4]; 3];
            for (axis, key) in axes.into_iter().enumerate() {
                if let Some(value) = args.get(key) {
                    edges[axis] = splat(value)?;
                }
            }
            Some(edges)
        } else {
            None
        };
        cube(size, r, edges)
    });

    engine.register_fn("cylinder", || capped_cone(SIZE, SIZE, SIZE, 0.0));
    engine.register_fn("cylinder", |args: Map| {
        options(&args, &["r", "d", "h", "round"])?;
        let radius = radius_option(&args, "r", "d", SIZE)?;
        capped_cone(
            radius,
            radius,
            num_option(&args, "h", SIZE)?,
            num_option(&args, "round", 0.0)?,
        )
    });
    engine.register_fn("cylinder", |r: Dynamic, h: Dynamic| {
        let radius = number(&r)?;
        capped_cone(radius, radius, number(&h)?, 0.0)
    });
    engine.register_fn("cylinder", |r: Dynamic, h: Dynamic, round: Dynamic| {
        let radius = number(&r)?;
        capped_cone(radius, radius, number(&h)?, number(&round)?)
    });
    engine.register_fn("cone", || capped_cone(SIZE, 0.0, SIZE, 0.0));
    engine.register_fn("cone", |args: Map| {
        options(&args, &["r1", "r2", "d1", "d2", "h", "round"])?;
        capped_cone(
            radius_option(&args, "r1", "d1", SIZE)?,
            radius_option(&args, "r2", "d2", 0.0)?,
            num_option(&args, "h", SIZE)?,
            num_option(&args, "round", 0.0)?,
        )
    });
    engine.register_fn("cone", |r1: Dynamic, r2: Dynamic, h: Dynamic| {
        capped_cone(number(&r1)?, number(&r2)?, number(&h)?, 0.0)
    });
    engine.register_fn(
        "cone",
        |r1: Dynamic, r2: Dynamic, h: Dynamic, round: Dynamic| {
            capped_cone(number(&r1)?, number(&r2)?, number(&h)?, number(&round)?)
        },
    );

    engine.register_fn("torus", || torus(SIZE, TAU));
    engine.register_fn("torus", |r: Dynamic| torus(number(&r)?, TAU));
    engine.register_fn("torus", |r: Dynamic, angle: Dynamic| {
        torus(number(&r)?, number(&angle)?)
    });
    engine.register_fn("torus", |args: Map| {
        options(&args, &["r", "d", "angle"])?;
        torus(
            radius_option(&args, "r", "d", SIZE)?,
            num_option(&args, "angle", TAU)?,
        )
    });

    engine.register_fn("torus_knot", || torus_knot(SIZE, 5.0, [2, 3]));
    engine.register_fn("torus_knot", |pq: Array| {
        torus_knot(SIZE, 5.0, winding(&pq)?)
    });
    engine.register_fn("torus_knot", |r: Dynamic, pq: Array| {
        torus_knot(number(&r)?, 5.0, winding(&pq)?)
    });
    engine.register_fn("torus_knot", |r: Dynamic, minor: Dynamic, pq: Array| {
        torus_knot(number(&r)?, number(&minor)?, winding(&pq)?)
    });
    engine.register_fn("torus_knot", |args: Map| {
        options(&args, &["r_maj", "d_maj", "r_min", "d_min", "p", "q"])?;
        torus_knot(
            radius_option(&args, "r_maj", "d_maj", SIZE)?,
            radius_option(&args, "r_min", "d_min", 5.0)?,
            [
                args.get("p").map_or(Ok(2), turns)?,
                args.get("q").map_or(Ok(3), turns)?,
            ],
        )
    });

    engine.register_fn("line", || line(None, None, [0.0; 2]));
    engine.register_fn("line", |b: Array| line(None, Some(b), [0.0; 2]));
    engine.register_fn("line", |a: Array, b: Array| {
        line(Some(a), Some(b), [0.0; 2])
    });
    engine.register_fn("line", |args: Map| {
        options(&args, &["a", "b", "ra", "rb"])?;
        line(
            args.get("a").map(array).transpose()?,
            args.get("b").map(array).transpose()?,
            [num_option(&args, "ra", 0.0)?, num_option(&args, "rb", 0.0)?],
        )
    });
}

fn circle(radius: f32) -> EvalResult<Shape2> {
    Ok(Shape2::Circle {
        radius: positive(radius)?,
    })
}

fn sphere(radius: f32) -> EvalResult<Shape> {
    Ok(Shape::Sphere {
        center: [0.0; 3],
        radius: positive(radius)?,
        material: Default::default(),
    })
}

fn opening(angle: f32) -> EvalResult<f32> {
    if positive(angle)? > TAU {
        return Err("開き角は2π以下にしてください".into());
    }
    Ok(angle)
}

fn pie(radius: f32, angle: f32, rounding: f32) -> EvalResult<Shape2> {
    positive(radius)?;
    opening(angle)?;
    nonnegative(rounding)?;
    if rounding == 0.0 || angle >= 6.283175 {
        return Ok(Shape2::Pie { radius, angle });
    }

    // In the inset sector the outer arc is still centered at the origin.
    // The shifted radial edge meets either the other edge or the inner arc.
    let (sin, cos) = if angle == PI {
        (1.0, 0.0)
    } else {
        (f64::from(angle) * 0.5).sin_cos()
    };
    let radius = f64::from(radius);
    let half_plane_limit = if cos >= 0.0 { sin / (1.0 + sin) } else { 0.5 };
    check_radii(&[rounding], (radius * half_plane_limit) as f32)?;
    let round = f64::from(rounding);
    let inset = radius - round;
    let arc_along_edge = (inset * inset - round * round).max(0.0).sqrt();
    let edge_start = if cos >= 0.0 {
        [0.0, round / sin]
    } else {
        [-round * cos, round * sin]
    };
    let arc_end = [
        (arc_along_edge * sin - round * cos).max(0.0),
        arc_along_edge * cos + round * sin,
    ];
    Ok(Shape2::RoundedPie {
        rounding,
        inset_radius: inset as f32,
        edge_direction: [sin as f32, cos as f32],
        edge_start: edge_start.map(|v| v as f32),
        arc_end: arc_end.map(|v| v as f32),
    })
}

fn arc(radius: f32, angle: f32) -> EvalResult<Shape2> {
    Ok(Shape2::Arc {
        radius: positive(radius)?,
        angle: opening(angle)?,
    })
}

fn torus(radius: f32, angle: f32) -> EvalResult<Shape> {
    Ok(Shape::Torus {
        center: [0.0; 3],
        radius: positive(radius)?,
        angle: opening(angle)?,
        material: Default::default(),
    })
}

fn check_radii(radii: &[f32], max: f32) -> EvalResult<()> {
    if radii.iter().any(|&r| !(0.0..=max).contains(&r)) {
        return Err(format!("角丸の半径は0〜{max}にしてください").into());
    }
    Ok(())
}

fn rect(size: [f32; 2], radii: [f32; 4]) -> EvalResult<Shape2> {
    let [x, y] = size;
    let half_size = [positive(x)? * 0.5, positive(y)? * 0.5];
    check_radii(&radii, half_size[0].min(half_size[1]))?;
    Ok(Shape2::Rect { half_size, radii })
}

fn polygon(points: Array) -> EvalResult<Shape2> {
    if !(3..=32).contains(&points.len()) {
        return Err("polygonには3〜32個の頂点を指定してください".into());
    }
    let points = points
        .iter()
        .map(super::values::vector)
        .collect::<EvalResult<Vec<_>>>()?;
    Ok(Shape2::Polygon { points })
}

fn cube(size: [f32; 3], r: f32, edges: Option<[[f32; 4]; 3]>) -> EvalResult<Shape> {
    let [x, y, z] = size;
    let half_size = [positive(x)? * 0.5, positive(y)? * 0.5, positive(z)? * 0.5];
    nonnegative(r)?;
    if let Some(edges) = edges {
        for (axis, radii) in edges.iter().enumerate() {
            check_radii(
                radii,
                half_size[(axis + 1) % 3].min(half_size[(axis + 2) % 3]),
            )?;
        }
    } else {
        check_radii(&[r], half_size[0].min(half_size[1]).min(half_size[2]))?;
    }
    Ok(Shape::Box {
        center: [0.0; 3],
        half_size,
        rounding: r,
        edges,
        material: Default::default(),
    })
}

fn radius_option(args: &Map, radius: &str, diameter: &str, default: f32) -> EvalResult<f32> {
    if let Some(value) = args.get(diameter) {
        if args.contains_key(radius) {
            return Err(format!("{radius}と{diameter}はどちらか一方を指定してください").into());
        }
        return Ok(nonnegative(number(value)?)? * 0.5);
    }
    num_option(args, radius, default)
}

fn capped_cone(
    bottom_radius: f32,
    top_radius: f32,
    height: f32,
    rounding: f32,
) -> EvalResult<Shape> {
    nonnegative(bottom_radius)?;
    nonnegative(top_radius)?;
    positive(bottom_radius.max(top_radius))?;
    positive(height)?;
    check_radii(&[rounding], bottom_radius.max(top_radius).min(height * 0.5))?;

    // Inset the caps and sloped side by the fillet radius. If the inset
    // reaches the axis before a cap, that end of the core becomes an apex.
    let height = f64::from(height);
    let round = f64::from(rounding);
    let bottom = f64::from(bottom_radius);
    let top = f64::from(top_radius);
    let slope = (top - bottom) / height;
    let inset = round * slope.hypot(1.0);
    let mut z = [-height * 0.5 + round, height * 0.5 - round];
    let mut radii = [bottom + slope * round - inset, top - slope * round - inset];
    if radii[0].max(radii[1]) < 0.0 {
        return Err("形状に対して角丸の半径が大きすぎます".into());
    }
    for (end, radius) in z.iter_mut().zip(&mut radii) {
        if *radius < 0.0 {
            *end -= *radius / slope;
            *radius = 0.0;
        }
    }
    if z[0] > z[1] {
        return Err("形状に対して角丸の半径が大きすぎます".into());
    }
    Ok(Shape::CappedCone {
        radii: radii.map(|r| r as f32),
        z: z.map(|end| end as f32),
        rounding,
        material: Default::default(),
    })
}

fn turns(value: &Dynamic) -> EvalResult<i32> {
    match value.as_int() {
        Ok(n @ 1..=32) => Ok(n as i32),
        _ => Err("torus_knotのpとqは1〜32の整数にしてください".into()),
    }
}

fn winding(values: &Array) -> EvalResult<[i32; 2]> {
    let [p, q] = values.as_slice() else {
        return Err("torus_knotには[p, q]を指定してください".into());
    };
    Ok([turns(p)?, turns(q)?])
}

fn torus_knot(major_radius: f32, minor_radius: f32, winding: [i32; 2]) -> EvalResult<Shape> {
    let [mut a, mut b] = winding;
    while b != 0 {
        (a, b) = (b, a % b);
    }
    if a != 1 {
        return Err("torus_knotのpとqは互いに素な整数にしてください".into());
    }
    Ok(Shape::TorusKnot {
        major_radius: positive(major_radius)?,
        minor_radius: positive(minor_radius)?,
        winding,
        material: Default::default(),
    })
}

fn line(a: Option<Array>, b: Option<Array>, radii: [f32; 2]) -> EvalResult<Dynamic> {
    let radii = [nonnegative(radii[0])?, nonnegative(radii[1])?];
    let dimension = a.as_ref().or(b.as_ref()).map_or(2, Vec::len);
    if !matches!(dimension, 2 | 3) || b.as_ref().is_some_and(|b| b.len() != dimension) {
        return Err("lineの始点と終点には同じ次元のVec2またはVec3を指定してください".into());
    }
    let a = a
        .as_ref()
        .map(numbers)
        .transpose()?
        .unwrap_or_else(|| vec![0.0; dimension]);
    let b = b.as_ref().map(numbers).transpose()?.unwrap_or_else(|| {
        if dimension == 2 {
            vec![SIZE, 0.0]
        } else {
            vec![0.0; 3]
        }
    });
    match (a.as_slice(), b.as_slice()) {
        ([ax, ay], [bx, by]) => Ok(Dynamic::from(Shape2::Line {
            a: [*ax, *ay],
            b: [*bx, *by],
            radii,
        })),
        ([ax, ay, az], [bx, by, bz]) => Ok(Dynamic::from(Shape::Line {
            a: [*ax, *ay, *az],
            b: [*bx, *by, *bz],
            radii,
            material: Default::default(),
        })),
        _ => unreachable!(),
    }
}
