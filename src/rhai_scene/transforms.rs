use rhai::{Array, Dynamic, Engine, EvalAltResult, Map};

use crate::scene::{Shape, Shape2};

use super::{
    EvalResult, extrude_profile,
    values::{array, nonnegative, number, options, positive, splat, vector},
};

macro_rules! register_transform {
    ($engine:expr, $kind:ty, $name:literal, $key:literal, $parse:expr, $default:expr, $build:ident) => {
        $engine.register_fn($name, |shape: $kind| $build(shape, $default));
        register_transform!(@with_args $engine, $kind, $name, $key, $parse, $default, $build);
    };
    (@with_args $engine:expr, $kind:ty, $name:literal, $key:literal, $parse:expr, $default:expr, $build:ident) => {
        $engine.register_fn($name, |shape: $kind, value: Dynamic| {
            $build(shape, ($parse)(&value)?)
        });
        $engine.register_fn($name, |shape: $kind, args: Map| {
            options(&args, &[$key])?;
            $build(shape, args.get($key).map_or(Ok($default), $parse)?)
        });
    };
}

macro_rules! register_axis {
    ($engine:expr, $kind:ty, $name:expr, $axis:expr, $default:expr, $n:literal, $build:ident) => {
        $engine.register_fn($name, |shape: $kind| shape);
        let axis = $axis;
        $engine.register_fn($name, move |shape: $kind, value: Dynamic| {
            let mut values = [$default; $n];
            values[axis] = number(&value)?;
            $build(shape, values)
        });
    };
}

macro_rules! register_dimensions {
    ($engine:expr, $shape:ty, $n:literal) => {
        $engine.register_get("size", |shape: &mut $shape| -> EvalResult<Array> {
            Ok(dimensions(shape.bounds())?
                .into_iter()
                .map(Dynamic::from_float)
                .collect())
        });
        for (axis, name) in ["width", "height", "depth"]
            .into_iter()
            .take($n)
            .enumerate()
        {
            $engine.register_get(name, move |shape: &mut $shape| -> EvalResult<f64> {
                Ok(dimensions(shape.bounds())?[axis])
            });
        }
    };
}

macro_rules! register_align {
    ($engine:expr, $shape:ty, $axes:expr, $align:ident) => {
        $engine.register_fn("align", |shape: $shape| shape);
        $engine.register_fn("align", |shape: $shape, value: Dynamic| {
            $align(shape, alignment_values(&value)?)
        });
        $engine.register_fn("align", |shape: $shape, args: Map| {
            let axes = $axes;
            options(&args, &axes)?;
            let mut values = axes.map(|_| None);
            for (value, axis) in values.iter_mut().zip(axes) {
                if let Some(component) = args.get(axis) {
                    *value = alignment_component(component)?;
                }
            }
            $align(shape, values)
        });
    };
}

pub(super) fn register(engine: &mut Engine) {
    register_transform!(
        engine,
        Shape2,
        "linear_extrude",
        "depth",
        number,
        1.0,
        extrude
    );
    register_transform!(
        engine,
        Shape2,
        "rotate_extrude",
        "offset",
        number,
        0.0,
        revolve
    );

    register_transform!(@with_args
        engine,
        Shape,
        "translate",
        "pos",
        vector::<3>,
        [0.0; 3],
        translate3
    );
    register_transform!(@with_args
        engine,
        Shape2,
        "translate",
        "pos",
        vector::<2>,
        [0.0; 2],
        translate2
    );
    engine.register_fn("move", |shape: Shape| shape);
    engine.register_fn("move", |shape: Shape2| shape);
    engine.register_fn("move", |shape: Shape, value: Array| {
        translate3(shape, vector(&Dynamic::from(value))?)
    });
    engine.register_fn("move", |shape: Shape2, value: Array| {
        translate2(shape, vector(&Dynamic::from(value))?)
    });

    register_transform!(
        engine, Shape, "scale", "value", splat::<3>, [1.0; 3], scale3
    );
    register_transform!(
        engine, Shape2, "scale", "value", splat::<2>, [1.0; 2], scale2
    );
    register_transform!(
        engine,
        Shape,
        "rotate",
        "value",
        vector::<3>,
        [0.0; 3],
        rotate3
    );
    register_transform!(engine, Shape2, "rotate", "value", number, 0.0, rotate2);
    register_transform!(engine, Shape, "bend", "value", vector::<3>, [0.0; 3], bend3);
    register_transform!(
        engine,
        Shape2,
        "bend",
        "value",
        vector::<2>,
        [0.0; 2],
        bend2
    );
    register_transform!(
        engine,
        Shape,
        "elongate",
        "value",
        vector::<3>,
        [0.0; 3],
        elongate3
    );
    register_transform!(
        engine,
        Shape2,
        "elongate",
        "value",
        vector::<2>,
        [0.0; 2],
        elongate2
    );
    register_transform!(engine, Shape, "offset", "value", number, 0.0, offset3);
    register_transform!(engine, Shape2, "offset", "value", number, 0.0, offset2);
    register_transform!(engine, Shape, "shell", "value", number, 0.0, shell3);
    register_transform!(engine, Shape2, "shell", "value", number, 0.0, shell2);
    register_align!(engine, Shape, ["x", "y", "z"], align3);
    register_align!(engine, Shape2, ["x", "y"], align2);
    register_dimensions!(engine, Shape, 3);
    register_dimensions!(engine, Shape2, 2);

    for (i, (m, r, s, b, e, a)) in [
        ("moveX", "rotateX", "scaleX", "bendX", "elongateX", "alignX"),
        ("moveY", "rotateY", "scaleY", "bendY", "elongateY", "alignY"),
        ("moveZ", "rotateZ", "scaleZ", "bendZ", "elongateZ", "alignZ"),
    ]
    .into_iter()
    .enumerate()
    {
        register_axis!(engine, Shape, m, i, 0.0, 3, translate3);
        register_axis!(engine, Shape, r, i, 0.0, 3, rotate3);
        register_axis!(engine, Shape, s, i, 1.0, 3, scale3);
        register_axis!(engine, Shape, b, i, 0.0, 3, bend3);
        register_axis!(engine, Shape, e, i, 0.0, 3, elongate3);
        engine.register_fn(a, move |shape: Shape, value: Dynamic| {
            let mut values = [None; 3];
            values[i] = alignment_component(&value)?;
            align3(shape, values)
        });
        if i < 2 {
            register_axis!(engine, Shape2, m, i, 0.0, 2, translate2);
            register_axis!(engine, Shape2, s, i, 1.0, 2, scale2);
            register_axis!(engine, Shape2, b, i, 0.0, 2, bend2);
            register_axis!(engine, Shape2, e, i, 0.0, 2, elongate2);
            engine.register_fn(a, move |shape: Shape2, value: Dynamic| {
                let mut values = [None; 2];
                values[i] = alignment_component(&value)?;
                align2(shape, values)
            });
        }
    }

    register_transform!(
        engine,
        Shape,
        "mat",
        "mat",
        array,
        vec![
            1.into(),
            0.into(),
            0.into(),
            0.into(),
            1.into(),
            0.into(),
            0.into(),
            0.into(),
            1.into()
        ],
        mat3
    );
    register_transform!(
        engine,
        Shape2,
        "mat",
        "mat",
        array,
        vec![1.into(), 0.into(), 0.into(), 1.into()],
        mat2
    );
}

fn extrude(profile: Shape2, depth: f32) -> EvalResult<Shape> {
    Ok(extrude_profile(profile, positive(depth)?))
}

fn revolve(profile: Shape2, radial_offset: f32) -> EvalResult<Shape> {
    Ok(Shape::Revolve2 {
        profile: Box::new(profile),
        radial_offset,
    })
}

macro_rules! coordinate_transform {
    ($fun:ident, $kind:ident, $case:ident, $field:ident, $n:literal, $identity:expr) => {
        fn $fun(shape: $kind, $field: [f32; $n]) -> EvalResult<$kind> {
            Ok(if $field == [$identity; $n] {
                shape
            } else {
                $kind::$case {
                    $field,
                    shape: Box::new(shape),
                }
            })
        }
    };
}

coordinate_transform!(translate2, Shape2, Translate, offset, 2, 0.0);
coordinate_transform!(translate3, Shape, Translate, offset, 3, 0.0);

fn dimensions<const N: usize>((min, max): ([f32; N], [f32; N])) -> EvalResult<[f64; N]> {
    if (0..N).any(|i| !min[i].is_finite() || !max[i].is_finite() || min[i] > max[i]) {
        return Err("形状の有効なAABBを取得できません".into());
    }
    Ok(std::array::from_fn(|i| {
        f64::from(max[i]) - f64::from(min[i])
    }))
}

fn alignment_component(value: &Dynamic) -> EvalResult<Option<f32>> {
    if value.is_unit() {
        return Ok(None);
    }
    number(value).map(Some)
}

fn alignment_values<const N: usize>(value: &Dynamic) -> EvalResult<[Option<f32>; N]> {
    let values = array(value)?;
    if values.len() != N {
        return Err(format!("{N}要素のベクトルを指定してください").into());
    }
    let mut result = [None; N];
    for (component, value) in result.iter_mut().zip(&values) {
        *component = alignment_component(value)?;
    }
    Ok(result)
}

fn alignment_offset<const N: usize>(
    bounds: ([f32; N], [f32; N]),
    values: [Option<f32>; N],
) -> EvalResult<[f32; N]> {
    if values == [None; N] {
        return Ok([0.0; N]);
    }
    let size = dimensions(bounds)?;
    let offset = std::array::from_fn(|i| {
        values[i].map_or(0.0, |value| {
            let t = (f64::from(value) + 1.0) * 0.5;
            -(f64::from(bounds.0[i]) + size[i] * t) as f32
        })
    });
    if !offset.iter().all(|value| value.is_finite()) {
        return Err("alignの移動量が大きすぎます".into());
    }
    Ok(offset)
}

fn align2(shape: Shape2, values: [Option<f32>; 2]) -> EvalResult<Shape2> {
    let offset = alignment_offset(shape.bounds(), values)?;
    translate2(shape, offset)
}

fn align3(shape: Shape, values: [Option<f32>; 3]) -> EvalResult<Shape> {
    let offset = alignment_offset(shape.bounds(), values)?;
    translate3(shape, offset)
}

fn check_scale(factors: &[f32]) -> EvalResult<()> {
    if factors.iter().any(|value| value.abs() <= f32::EPSILON) {
        return Err("scaleの各値は0以外にしてください".into());
    }
    Ok(())
}

fn scale2(shape: Shape2, factor: [f32; 2]) -> EvalResult<Shape2> {
    check_scale(&factor)?;
    Ok(if factor == [1.0; 2] {
        shape
    } else {
        Shape2::Scale {
            factor,
            shape: Box::new(shape),
        }
    })
}

fn scale3(shape: Shape, factor: [f32; 3]) -> EvalResult<Shape> {
    check_scale(&factor)?;
    Ok(if factor == [1.0; 3] {
        shape
    } else {
        Shape::Scale {
            factor,
            shape: Box::new(shape),
        }
    })
}

fn rotate2(shape: Shape2, radians: f32) -> EvalResult<Shape2> {
    Ok(if radians == 0.0 {
        shape
    } else {
        Shape2::Rotate {
            radians,
            shape: Box::new(shape),
        }
    })
}

fn rotate3(shape: Shape, radians: [f32; 3]) -> EvalResult<Shape> {
    let degrees = radians.map(f32::to_degrees);
    if !degrees.iter().all(|v| v.is_finite()) {
        return Err("回転角が大きすぎます".into());
    }
    Ok(if radians == [0.0; 3] {
        shape
    } else {
        Shape::Rotate {
            degrees,
            shape: Box::new(shape),
        }
    })
}

fn bend2(shape: Shape2, amount: [f32; 2]) -> EvalResult<Shape2> {
    Ok(if amount == [0.0; 2] {
        shape
    } else {
        Shape::bend2(amount, shape)
    })
}

fn bend3(shape: Shape, amount: [f32; 3]) -> EvalResult<Shape> {
    Ok(if amount == [0.0; 3] {
        shape
    } else {
        Shape::bend(amount, shape)
    })
}

macro_rules! register_shape_builders {
    ($kind:ident, $n:literal, $elongate:ident, $offset:ident, $shell:ident) => {
        fn $elongate(shape: $kind, half_length: [f32; $n]) -> EvalResult<$kind> {
            for value in half_length {
                nonnegative(value)?;
            }
            Ok(if half_length == [0.0; $n] {
                shape
            } else {
                $kind::Elongate {
                    half_length,
                    shape: Box::new(shape),
                }
            })
        }
        fn $offset(shape: $kind, amount: f32) -> EvalResult<$kind> {
            Ok(if amount == 0.0 {
                shape
            } else {
                $kind::Offset {
                    amount,
                    shape: Box::new(shape),
                }
            })
        }
        fn $shell(shape: $kind, thickness: f32) -> EvalResult<$kind> {
            Ok($kind::Shell {
                thickness: nonnegative(thickness)?,
                shape: Box::new(shape),
            })
        }
    };
}
register_shape_builders!(Shape, 3, elongate3, offset3, shell3);
register_shape_builders!(Shape2, 2, elongate2, offset2, shell2);

fn mat2(shape: Shape2, values: Array) -> EvalResult<Shape2> {
    let matrix = matrix3(&values)?;
    let inverse = inverse3(matrix)
        .ok_or_else(|| Box::<EvalAltResult>::from("matには可逆な行列を指定してください"))?;
    Ok(Shape2::Matrix {
        matrix,
        inverse,
        distance_scale: matrix_scale_bound3(matrix, inverse),
        shape: Box::new(shape),
    })
}

fn mat3(shape: Shape, values: Array) -> EvalResult<Shape> {
    let matrix = matrix4(&values)?;
    let inverse = inverse4(matrix)
        .ok_or_else(|| Box::<EvalAltResult>::from("matには可逆な行列を指定してください"))?;
    Ok(Shape::Matrix {
        matrix,
        inverse,
        distance_scale: matrix_scale_bound4(matrix, inverse),
        shape: Box::new(shape),
    })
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
