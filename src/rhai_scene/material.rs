use rhai::{Array, Dynamic, Engine, EvalAltResult, Map};

use crate::scene::{Material, Shape, Shape2};

use super::{
    EvalResult,
    values::{num_option, number, options, positive, vector},
};

macro_rules! register_material {
    ($engine:expr, $kind:ident) => {
        $engine.register_fn("color", |shape: $kind| set_color(shape, default_color()));
        $engine.register_fn("color", |shape: $kind, value: Array| -> EvalResult<$kind> {
            Ok(set_color(shape, color(&Dynamic::from(value))?))
        });
        $engine.register_fn(
            "color",
            |shape: $kind, value: String| -> EvalResult<$kind> {
                Ok(set_color(shape, parse_color(&value)?))
            },
        );
        $engine.register_fn("color", |shape: $kind, args: Map| -> EvalResult<$kind> {
            options(&args, &["color"])?;
            Ok(set_color(
                shape,
                args.get("color")
                    .map_or_else(|| Ok(default_color()), color)?,
            ))
        });
        for name in ["opacity", "alpha"] {
            $engine.register_fn(name, |shape: $kind| {
                shape.with_opacity(Material::default().opacity)
            });
            $engine.register_fn(name, |shape: $kind, value: Dynamic| -> EvalResult<$kind> {
                set_opacity(shape, number(&value)?)
            });
        }
        $engine.register_fn("opacity", |shape: $kind, args: Map| -> EvalResult<$kind> {
            options(&args, &["value"])?;
            set_opacity(
                shape,
                num_option(&args, "value", Material::default().opacity)?,
            )
        });
        $engine.register_fn("refract", |shape: $kind| shape.with_refraction(1.0));
        $engine.register_fn(
            "refract",
            |shape: $kind, value: Dynamic| -> EvalResult<$kind> {
                Ok(shape.with_refraction(positive(number(&value)?)?))
            },
        );
        $engine.register_fn("refract", |shape: $kind, args: Map| -> EvalResult<$kind> {
            options(&args, &["value"])?;
            Ok(shape.with_refraction(positive(num_option(&args, "value", 1.0)?)?))
        });
    };
}

pub(super) fn register(engine: &mut Engine) {
    register_material!(engine, Shape2);
    register_material!(engine, Shape);
    engine.register_fn("hex2rgba", |hex: String| -> EvalResult<Array> {
        let rgba = parse_hex_rgba(&hex).map_err(Box::<EvalAltResult>::from)?;
        Ok(rgba
            .into_iter()
            .map(|v| Dynamic::from_float(v as f64))
            .collect())
    });
}

struct Color {
    rgb: [f32; 3],
    alpha: Option<f32>,
}

fn default_color() -> Color {
    Color {
        rgb: Material::default().color,
        alpha: None,
    }
}

fn color(value: &Dynamic) -> EvalResult<Color> {
    if let Ok(hex) = value.clone().into_string() {
        return parse_color(&hex);
    }
    let [r, g, b, a] = vector(value)?;
    Ok(Color {
        rgb: [r, g, b].map(|v| v.clamp(0.0, 1.0)),
        alpha: Some(a.clamp(0.0, 1.0)),
    })
}

fn parse_color(hex: &str) -> EvalResult<Color> {
    let [r, g, b, a] = parse_hex_rgba(hex).map_err(Box::<EvalAltResult>::from)?;
    Ok(Color {
        rgb: [r, g, b],
        alpha: matches!(hex.len(), 5 | 9).then_some(a),
    })
}

trait MaterialShape: Sized {
    fn with_color(self, color: [f32; 3]) -> Self;
    fn with_opacity(self, opacity: f32) -> Self;
    fn with_refraction(self, ior: f32) -> Self;
}

macro_rules! impl_material_shape {
    ($kind:ident) => {
        impl MaterialShape for $kind {
            fn with_color(self, color: [f32; 3]) -> Self {
                Self::MaterialColor {
                    color,
                    shape: Box::new(self),
                }
            }
            fn with_opacity(self, opacity: f32) -> Self {
                Self::MaterialOpacity {
                    opacity,
                    shape: Box::new(self),
                }
            }
            fn with_refraction(self, ior: f32) -> Self {
                Self::MaterialRefraction {
                    ior,
                    shape: Box::new(self),
                }
            }
        }
    };
}
impl_material_shape!(Shape);
impl_material_shape!(Shape2);

fn set_color<S: MaterialShape>(shape: S, color: Color) -> S {
    let shape = shape.with_color(color.rgb);
    if let Some(alpha) = color.alpha {
        shape.with_opacity(alpha)
    } else {
        shape
    }
}

fn set_opacity<S: MaterialShape>(shape: S, value: f32) -> EvalResult<S> {
    if !(0.0..=1.0).contains(&value) {
        return Err("不透明度は0〜1にしてください".into());
    }
    Ok(shape.with_opacity(value))
}

fn parse_hex_rgba(hex: &str) -> Result<[f32; 4], &'static str> {
    let digits = hex
        .strip_prefix('#')
        .ok_or("カラーコードは#から始めてください")?;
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
