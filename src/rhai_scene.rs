use rhai::{Array, Dynamic, Engine, ImmutableString};

/// Rhai helpers build the extended S-expression representation consumed by the
/// existing CPU distance evaluator and WGSL generator.
pub fn compile(source: &str) -> Result<String, String> {
    let mut engine = Engine::new();
    engine.register_fn("sphere", |radius: f64| {
        format!("(sphere (0 0 0) {})", number(radius))
    });
    engine.register_fn("cube", |size: Array| {
        let [x, y, z] = vector(&size);
        format!(
            "(box (0 0 0) ({} {} {}))",
            number(x * 0.5),
            number(y * 0.5),
            number(z * 0.5)
        )
    });
    engine.register_fn("cylinder", |height: f64, radius: f64| {
        format!("(cylinder (0 0 0) {} {})", number(radius), number(height))
    });

    engine.register_fn("translate", |shape: ImmutableString, offset: Array| {
        let [x, y, z] = vector(&offset);
        wrap(
            &format!("translate ({} {} {})", number(x), number(y), number(z)),
            &shape,
        )
    });
    engine.register_fn("scale", |shape: ImmutableString, scale: Array| {
        let [x, y, z] = vector(&scale);
        wrap(
            &format!("scale ({} {} {})", number(x), number(y), number(z)),
            &shape,
        )
    });
    engine.register_fn("rotate", |shape: ImmutableString, rotation: Array| {
        let [x, y, z] = vector(&rotation);
        wrap(
            &format!("rotate ({} {} {})", number(x), number(y), number(z)),
            &shape,
        )
    });
    engine.register_fn("offset", |shape: ImmutableString, amount: f64| {
        wrap(&format!("offset {}", number(amount)), &shape)
    });
    engine.register_fn("color", |shape: ImmutableString, r: f64, g: f64, b: f64| {
        wrap(
            &format!("material-color ({} {} {})", number(r), number(g), number(b)),
            &shape,
        )
    });
    engine.register_fn("opacity", |shape: ImmutableString, alpha: f64| {
        wrap(&format!("material-opacity {}", number(alpha)), &shape)
    });

    register_smooth_csg(&mut engine, "union", "union");
    register_smooth_csg(&mut engine, "smooth_union", "union");
    register_smooth_csg(&mut engine, "difference", "difference");
    register_smooth_csg(&mut engine, "intersection", "intersection");
    engine.register_fn("hull", |shapes: Array| operation("hull", None, shapes));
    engine.register_fn("minkowski", |shapes: Array| {
        operation("minkowski", None, shapes)
    });

    engine
        .eval::<ImmutableString>(source)
        .map(|shape| shape.to_string())
        .map_err(|error| format!("Rhai: {error}"))
}

fn register_smooth_csg(engine: &mut Engine, name: &'static str, op: &'static str) {
    engine.register_fn(name, move |smoothness: f64, shapes: Array| {
        operation(op, Some(smoothness), shapes)
    });
}

fn operation(name: &str, smoothness: Option<f64>, shapes: Array) -> String {
    let args = shapes
        .into_iter()
        .map(|shape| {
            shape
                .try_cast::<ImmutableString>()
                .map(|value| value.to_string())
                .unwrap_or_else(|| "(invalid-shape)".to_owned())
        })
        .collect::<Vec<_>>()
        .join(" ");
    match smoothness {
        Some(k) => format!("({name} {} {args})", number(k)),
        None => format!("({name} {args})"),
    }
}

fn wrap(transform: &str, shape: &str) -> String {
    format!("({transform} {shape})")
}

fn vector(values: &Array) -> [f64; 3] {
    if values.len() != 3 {
        return [f64::NAN; 3];
    }
    [
        as_number(&values[0]),
        as_number(&values[1]),
        as_number(&values[2]),
    ]
}

fn as_number(value: &Dynamic) -> f64 {
    value
        .as_float()
        .or_else(|_| value.as_int().map(|integer| integer as f64))
        .unwrap_or(f64::NAN)
}

fn number(value: f64) -> String {
    value.to_string()
}
