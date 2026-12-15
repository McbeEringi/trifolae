use rhai::{Array, Dynamic, Engine, EvalAltResult, Map};

use super::EvalResult;

pub(super) fn nonnegative(value: f32) -> EvalResult<f32> {
    if value < 0.0 {
        return Err("値は0以上にしてください".into());
    }
    Ok(value)
}

pub(super) fn array(value: &Dynamic) -> EvalResult<Array> {
    value
        .clone()
        .try_cast::<Array>()
        .ok_or_else(|| "配列を指定してください".into())
}

pub(super) fn numbers(values: &Array) -> EvalResult<Vec<f32>> {
    values.iter().map(number).collect()
}

pub(super) fn vector<const N: usize>(value: &Dynamic) -> EvalResult<[f32; N]> {
    numbers(&array(value)?)?
        .try_into()
        .map_err(|_| format!("{N}要素のベクトルを指定してください").into())
}

pub(super) fn splat<const N: usize>(value: &Dynamic) -> EvalResult<[f32; N]> {
    if value.is_array() {
        vector(value)
    } else {
        Ok([number(value)?; N])
    }
}

pub(super) fn options(map: &Map, keys: &[&str]) -> EvalResult<()> {
    if let Some(key) = map.keys().find(|key| !keys.contains(&key.as_str())) {
        return Err(format!("未知の引数: {key}").into());
    }
    Ok(())
}

pub(super) fn required<'a>(map: &'a Map, key: &str) -> EvalResult<&'a Dynamic> {
    map.get(key)
        .ok_or_else(|| format!("引数 {key} を指定してください").into())
}

pub(super) fn num_option(map: &Map, key: &str, fallback: f32) -> EvalResult<f32> {
    map.get(key).map_or(Ok(fallback), number)
}

pub(super) fn read_swizzles(engine: &mut Engine) {
    for alphabet in [b"xyzw", b"rgba"] {
        for len in 1..=4 {
            for selector in 0..4_usize.pow(len as u32) {
                let indices: [usize; 4] = std::array::from_fn(|i| (selector >> (2 * i)) & 3);
                let name: String = indices[..len]
                    .iter()
                    .map(|&i| alphabet[i] as char)
                    .collect();
                engine.register_get(name, move |values: &mut Array| -> EvalResult<Dynamic> {
                    if !(2..=4).contains(&values.len()) {
                        return Err("swizzleには2〜4要素の数値配列を指定してください".into());
                    }
                    let component = |index: usize| -> EvalResult<Dynamic> {
                        let value = values.get(index).ok_or_else(|| {
                            Box::<EvalAltResult>::from("ベクトルに指定された成分がありません")
                        })?;
                        number(value)?;
                        Ok(value.clone())
                    };
                    if len == 1 {
                        component(indices[0])
                    } else {
                        indices[..len]
                            .iter()
                            .copied()
                            .map(component)
                            .collect::<EvalResult<Array>>()
                            .map(Dynamic::from)
                    }
                });
            }
        }
    }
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
