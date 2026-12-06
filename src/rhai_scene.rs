use rhai::{Array, Dynamic, Engine, EvalAltResult};

use crate::scene::{Scene, Shape};

type EvalResult<T> = Result<T, Box<EvalAltResult>>;

pub fn compile(source: &str) -> Result<Scene, String> {
    let mut engine = Engine::new();
    engine.register_type_with_name::<Shape>("Shape");
    engine.register_fn("sphere", |radius: Dynamic| -> EvalResult<Shape> {
        Ok(Shape::Sphere {
            center: [0.0; 3],
            radius: positive(number(&radius)?)?,
            material: Default::default(),
        })
    });
    engine.register_fn("cube", |size: Array| -> EvalResult<Shape> {
        let [x, y, z] = vector(&size)?;
        Ok(Shape::Box {
            center: [0.0; 3],
            half_size: [positive(x)? * 0.5, positive(y)? * 0.5, positive(z)? * 0.5],
            material: Default::default(),
        })
    });
    engine.register_fn(
        "cylinder",
        |height: Dynamic, radius: Dynamic| -> EvalResult<Shape> {
            Ok(Shape::Cylinder {
                center: [0.0; 3],
                radius: positive(number(&radius)?)?,
                height: positive(number(&height)?)?,
                material: Default::default(),
            })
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
        "rotate",
        |shape: Shape, rotation: Array| -> EvalResult<Shape> {
            Ok(Shape::Rotate {
                degrees: vector(&rotation)?,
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
        "color",
        |shape: Shape, values: Array| -> EvalResult<Shape> {
            let [r, g, b] = values.as_slice() else {
                return Err("colorには正規化RGBの配列 [r, g, b] を指定してください".into());
            };
            Ok(Shape::MaterialColor {
                color: [unit(r)?, unit(g)?, unit(b)?],
                shape: Box::new(shape),
            })
        },
    );
    engine.register_fn("rgb", |hex: String| -> EvalResult<Array> {
        let color = parse_hex_rgb(&hex).map_err(Box::<EvalAltResult>::from)?;
        Ok(color
            .into_iter()
            .map(|channel| Dynamic::from_float(channel as f64))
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

    let union = |k, shapes| Shape::SmoothUnion { k, shapes };
    register_csg(&mut engine, "union", union);
    register_csg(&mut engine, "smooth_union", union);
    register_csg(&mut engine, "difference", |k, shapes| {
        Shape::SmoothDifference { k, shapes }
    });
    register_csg(&mut engine, "intersection", |k, shapes| {
        Shape::SmoothIntersection { k, shapes }
    });
    engine.register_fn("hull", |items: Array| -> EvalResult<Shape> {
        Ok(Shape::hull(shapes(items)?))
    });
    engine.register_fn("minkowski", |items: Array| -> EvalResult<Shape> {
        Ok(Shape::minkowski(shapes(items)?))
    });

    engine
        .eval::<Shape>(source)
        .map(Scene::new)
        .map_err(|error| format!("Rhai: {error}"))
}

fn register_csg(engine: &mut Engine, name: &str, build: fn(f32, Vec<Shape>) -> Shape) {
    engine.register_fn(
        name,
        move |smoothness: Dynamic, items: Array| -> EvalResult<Shape> {
            Ok(build(positive(number(&smoothness)?)?, shapes(items)?))
        },
    );
}

fn shapes(items: Array) -> EvalResult<Vec<Shape>> {
    if items.len() < 2 {
        return Err("形状を2つ以上指定してください".into());
    }
    items
        .into_iter()
        .map(|item| {
            item.try_cast::<Shape>()
                .ok_or_else(|| "配列に形状を指定してください".into())
        })
        .collect()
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
    let digits = hex.strip_prefix('#').unwrap_or(hex);
    if !digits.is_ascii() {
        return Err("不正な16進カラーコードです");
    }
    let channels = match digits.len() {
        3 => {
            let mut channels = [0_u8; 3];
            for (index, character) in digits.chars().enumerate() {
                let nibble = character.to_digit(16).ok_or("不正な16進カラーコードです")? as u8;
                channels[index] = nibble * 17;
            }
            channels
        }
        6 => {
            let mut channels = [0_u8; 3];
            for (index, channel) in channels.iter_mut().enumerate() {
                *channel = u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16)
                    .map_err(|_| "不正な16進カラーコードです")?;
            }
            channels
        }
        _ => return Err("カラーコードは #RGB または #RRGGBB 形式にしてください"),
    };
    Ok(channels.map(|channel| channel as f32 / 255.0))
}
