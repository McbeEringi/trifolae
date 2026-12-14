use rhai::{Array, Dynamic, Engine, EvalAltResult};

use crate::scene::{Shape, Shape2};

use super::{
    EvalResult,
    values::{number, positive, vector, vector2_array, vector2_dynamic},
};

pub(super) fn register(engine: &mut Engine) {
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
}

fn make_revolve(profile: Shape2, radial_offset: f32) -> Shape {
    Shape::Revolve2 {
        profile: Box::new(profile),
        radial_offset,
        material: Default::default(),
    }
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
