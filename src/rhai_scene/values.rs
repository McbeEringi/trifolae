use rhai::{Array, Dynamic, EvalAltResult};

use super::EvalResult;

pub(super) fn nonnegative(value: f32) -> EvalResult<f32> {
    if value < 0.0 {
        return Err("値は0以上にしてください".into());
    }
    Ok(value)
}

pub(super) fn vector2_dynamic(value: &Dynamic) -> EvalResult<[f32; 2]> {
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

pub(super) fn vector2_array(values: &Array) -> EvalResult<[f32; 2]> {
    let [x, y] = values.as_slice() else {
        return Err("2Dベクトルには2つの値が必要です".into());
    };
    Ok([number(x)?, number(y)?])
}

pub(super) fn vector3_dynamic(value: &Dynamic) -> EvalResult<[f32; 3]> {
    if let Ok(scalar) = number(value) {
        return Ok([scalar, scalar, scalar]);
    }
    let values = value
        .clone()
        .try_cast::<Array>()
        .ok_or_else(|| Box::<EvalAltResult>::from("3D寸法は数値または[x,y,z]で指定してください"))?;
    vector(&values)
}

pub(super) fn vector_dynamic_array(values: &Array) -> EvalResult<Vec<f32>> {
    values.iter().map(number).collect()
}

pub(super) fn radii_dynamic(value: &Dynamic) -> EvalResult<[f32; 2]> {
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

pub(super) fn vector(values: &Array) -> EvalResult<[f32; 3]> {
    let [x, y, z] = values.as_slice() else {
        return Err("座標にはx, y, zの3つの値が必要です".into());
    };
    Ok([number(x)?, number(y)?, number(z)?])
}

pub(super) fn number(value: &Dynamic) -> EvalResult<f32> {
    let number = value
        .as_float()
        .or_else(|_| value.as_int().map(|integer| integer as f64))
        .map_err(|_| Box::<EvalAltResult>::from("数値を指定してください"))? as f32;
    if !number.is_finite() {
        return Err("数値は有限値にしてください".into());
    }
    Ok(number)
}

pub(super) fn positive(value: f32) -> EvalResult<f32> {
    if value <= 0.0 {
        return Err("値は0より大きくしてください".into());
    }
    Ok(value)
}

pub(super) fn unit(value: &Dynamic) -> EvalResult<f32> {
    let value = number(value)?;
    if !(0.0..=1.0).contains(&value) {
        return Err("色と不透明度は0〜1にしてください".into());
    }
    Ok(value)
}
