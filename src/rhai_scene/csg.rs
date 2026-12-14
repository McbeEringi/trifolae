use rhai::{Array, Dynamic, Engine, EvalAltResult, FnPtr, NativeCallContext};

use crate::scene::{Shape, Shape2};

use std::cell::Cell;

use super::{
    EvalResult, extrude_profile,
    values::{nonnegative, number},
};

thread_local! {
    static OPERATOR_SMOOTHNESS: Cell<f32> = const { Cell::new(0.0) };
}

struct SmoothnessGuard(f32);

impl SmoothnessGuard {
    fn push(value: f32) -> Self {
        Self(OPERATOR_SMOOTHNESS.with(|current| current.replace(value)))
    }
}

impl Drop for SmoothnessGuard {
    fn drop(&mut self) {
        OPERATOR_SMOOTHNESS.with(|current| current.set(self.0));
    }
}

pub(super) fn reset_smoothness() {
    OPERATOR_SMOOTHNESS.with(|value| value.set(0.0));
}

pub(super) fn register(engine: &mut Engine) {
    engine.register_fn(
        "morph",
        |a: Shape, b: Shape, amount: Dynamic| -> EvalResult<Shape> {
            Ok(Shape::Morph {
                a: Box::new(a),
                b: Box::new(b),
                x: number(&amount)?,
            })
        },
    );
    engine.register_fn(
        "morph",
        |a: Shape2, b: Shape2, amount: Dynamic| -> EvalResult<Shape2> {
            Ok(Shape2::Morph {
                a: Box::new(a),
                b: Box::new(b),
                x: number(&amount)?,
            })
        },
    );
    engine.register_fn(
        "smoothness",
        |context: NativeCallContext, value: Dynamic, callback: FnPtr| -> EvalResult<Dynamic> {
            let value = nonnegative(number(&value)?)?;
            let _guard = SmoothnessGuard::push(value);
            callback.call_within_context(&context, ())
        },
    );

    register_csg(
        engine,
        "union",
        |k, shapes| Shape::SmoothUnion { k, shapes },
        |k, shapes| Shape2::SmoothUnion { k, shapes },
    );
    register_csg(
        engine,
        "uni",
        |k, shapes| Shape::SmoothUnion { k, shapes },
        |k, shapes| Shape2::SmoothUnion { k, shapes },
    );
    register_csg(
        engine,
        "smooth_union",
        |k, shapes| Shape::SmoothUnion { k, shapes },
        |k, shapes| Shape2::SmoothUnion { k, shapes },
    );
    register_csg(
        engine,
        "difference",
        |k, shapes| Shape::SmoothDifference { k, shapes },
        |k, shapes| Shape2::SmoothDifference { k, shapes },
    );
    register_csg(
        engine,
        "intersection",
        |k, shapes| Shape::SmoothIntersection { k, shapes },
        |k, shapes| Shape2::SmoothIntersection { k, shapes },
    );
    register_csg(
        engine,
        "int",
        |k, shapes| Shape::SmoothIntersection { k, shapes },
        |k, shapes| Shape2::SmoothIntersection { k, shapes },
    );
    register_shape_operators(engine);
    engine.register_fn(
        "difference",
        |base: Shape, rest: Array| -> EvalResult<Dynamic> {
            build_difference_csg(
                shape_and_rest(Dynamic::from(base), rest),
                OPERATOR_SMOOTHNESS.with(Cell::get),
            )
        },
    );
    engine.register_fn(
        "difference",
        |base: Shape2, rest: Array| -> EvalResult<Dynamic> {
            build_difference_csg(
                shape_and_rest(Dynamic::from(base), rest),
                OPERATOR_SMOOTHNESS.with(Cell::get),
            )
        },
    );
    engine.register_fn(
        "difference",
        |base: Shape, rest: Array, smoothness: Dynamic| -> EvalResult<Dynamic> {
            build_difference_csg(
                shape_and_rest(Dynamic::from(base), rest),
                nonnegative(number(&smoothness)?)?,
            )
        },
    );
    engine.register_fn(
        "difference",
        |base: Shape2, rest: Array, smoothness: Dynamic| -> EvalResult<Dynamic> {
            build_difference_csg(
                shape_and_rest(Dynamic::from(base), rest),
                nonnegative(number(&smoothness)?)?,
            )
        },
    );
    engine.register_fn("dif", |base: Shape, rest: Array| -> EvalResult<Dynamic> {
        build_difference_csg(
            shape_and_rest(Dynamic::from(base), rest),
            OPERATOR_SMOOTHNESS.with(Cell::get),
        )
    });
    engine.register_fn("dif", |base: Shape2, rest: Array| -> EvalResult<Dynamic> {
        build_difference_csg(
            shape_and_rest(Dynamic::from(base), rest),
            OPERATOR_SMOOTHNESS.with(Cell::get),
        )
    });
    engine.register_fn("hull", |items: Array| -> EvalResult<Shape> {
        Ok(Shape::hull(shapes(items)?))
    });
    engine.register_fn("minkowski", |items: Array| -> EvalResult<Shape> {
        Ok(Shape::minkowski(shapes(items)?))
    });
}

fn into_shape3(value: Dynamic) -> EvalResult<Shape> {
    if let Some(shape) = value.clone().try_cast::<Shape>() {
        Ok(shape)
    } else if let Some(profile) = value.try_cast::<Shape2>() {
        Ok(extrude_profile(profile, 1.0))
    } else {
        Err("配列にはSdf2またはSdf3形状を指定してください".into())
    }
}

fn register_shape_operators(engine: &mut Engine) {
    for op in ["+", "-", "*"] {
        engine.register_fn(op, move |a: Shape, b: Shape| -> Shape {
            combine_shapes(op, a, b)
        });
        engine.register_fn(op, move |a: Shape, b: Shape2| -> Shape {
            combine_shapes(op, a, extrude_profile(b, 1.0))
        });
        engine.register_fn(op, move |a: Shape2, b: Shape| -> Shape {
            combine_shapes(op, extrude_profile(a, 1.0), b)
        });
        engine.register_fn(op, move |a: Shape2, b: Shape2| -> Shape2 {
            combine_shapes2(op, a, b)
        });
    }
}

fn combine_shapes2(op: &str, a: Shape2, b: Shape2) -> Shape2 {
    let k = OPERATOR_SMOOTHNESS.with(Cell::get);
    let shapes = vec![a, b];
    match op {
        "+" => Shape2::SmoothUnion { k, shapes },
        "-" => Shape2::SmoothDifference { k, shapes },
        _ => Shape2::SmoothIntersection { k, shapes },
    }
}

fn combine_shapes(op: &str, a: Shape, b: Shape) -> Shape {
    let k = OPERATOR_SMOOTHNESS.with(Cell::get);
    let shapes = vec![a, b];
    match op {
        "+" => Shape::SmoothUnion { k, shapes },
        "-" => Shape::SmoothDifference { k, shapes },
        _ => Shape::SmoothIntersection { k, shapes },
    }
}

fn register_csg(
    engine: &mut Engine,
    name: &str,
    build3: fn(f32, Vec<Shape>) -> Shape,
    build2: fn(f32, Vec<Shape2>) -> Shape2,
) {
    engine.register_fn(
        name,
        move |smoothness: Dynamic, items: Array| -> EvalResult<Dynamic> {
            build_csg(nonnegative(number(&smoothness)?)?, items, build3, build2)
        },
    );
    engine.register_fn(name, move |items: Array| -> EvalResult<Dynamic> {
        let smoothness = OPERATOR_SMOOTHNESS.with(Cell::get);
        build_csg(smoothness, items, build3, build2)
    });
    engine.register_fn(
        name,
        move |items: Array, smoothness: Dynamic| -> EvalResult<Dynamic> {
            build_csg(nonnegative(number(&smoothness)?)?, items, build3, build2)
        },
    );
}

fn build_csg(
    smoothness: f32,
    items: Array,
    build3: fn(f32, Vec<Shape>) -> Shape,
    build2: fn(f32, Vec<Shape2>) -> Shape2,
) -> EvalResult<Dynamic> {
    if items.len() == 1 {
        return Ok(items.into_iter().next().expect("one input shape"));
    }
    if items.is_empty() {
        return Err("形状配列を空にできません".into());
    }
    if items.iter().all(|item| item.is::<Shape2>()) {
        let shapes = items
            .into_iter()
            .map(|item| {
                item.try_cast::<Shape2>()
                    .ok_or_else(|| Box::<EvalAltResult>::from("配列に2D形状を指定してください"))
            })
            .collect::<EvalResult<Vec<_>>>()?;
        return Ok(Dynamic::from(build2(smoothness, shapes)));
    }
    Ok(Dynamic::from(build3(smoothness, shapes(items)?)))
}

fn shape_and_rest(base: Dynamic, rest: Array) -> Array {
    let mut items = Vec::with_capacity(rest.len() + 1);
    items.push(base);
    items.extend(rest);
    items
}

fn build_difference_csg(items: Array, smoothness: f32) -> EvalResult<Dynamic> {
    build_csg(
        smoothness,
        items,
        |k, shapes| Shape::SmoothDifference { k, shapes },
        |k, shapes| Shape2::SmoothDifference { k, shapes },
    )
}

fn shapes(items: Array) -> EvalResult<Vec<Shape>> {
    items.into_iter().map(into_shape3).collect()
}
