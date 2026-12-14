use rhai::{Array, Dynamic, Engine, EvalAltResult};

use crate::scene::Shape;

use super::{
    EvalResult,
    values::{number, unit},
};

pub(super) fn register(engine: &mut Engine) {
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
