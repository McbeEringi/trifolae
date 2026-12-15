mod csg;
mod material;
mod primitives;
mod transforms;
mod values;

use rhai::{Array, Dynamic, Engine, EvalAltResult};

use crate::scene::{Scene, Shape, Shape2};

type EvalResult<T> = Result<T, Box<EvalAltResult>>;

thread_local! {
    static ENGINE: Engine = create_engine();
}

fn create_engine() -> Engine {
    let mut engine = Engine::new();
    #[cfg(target_arch = "wasm32")]
    engine.set_max_operations(250_000);
    engine.register_type_with_name::<Shape>("Sdf3");
    engine.register_type_with_name::<Shape2>("Sdf2");
    primitives::register(&mut engine);
    transforms::register(&mut engine);
    material::register(&mut engine);
    engine.register_fn("deg2rad", |degrees: Dynamic| -> EvalResult<f64> {
        Ok((values::number(&degrees)? as f64).to_radians())
    });
    engine.register_fn("deg2rad", |degrees: Array| -> EvalResult<Array> {
        degrees
            .iter()
            .map(|value| {
                Ok(Dynamic::from_float(
                    (values::number(value)? as f64).to_radians(),
                ))
            })
            .collect()
    });
    values::read_swizzles(&mut engine);
    csg::register(&mut engine);
    engine
}

pub fn compile(source: &str) -> Result<Scene, String> {
    csg::reset_smoothness();
    ENGINE
        .with(|engine| engine.eval::<Dynamic>(source))
        .map_err(|error| format!("Rhai: {error}"))
        .and_then(|value| {
            into_scene_shape(value)
                .map(Scene::new)
                .map_err(|error| format!("Rhai: {error}"))
        })
}

fn into_scene_shape(value: Dynamic) -> EvalResult<Shape> {
    if let Some(shape) = value.clone().try_cast::<Shape>() {
        Ok(shape)
    } else if let Some(profile) = value.try_cast::<Shape2>() {
        Ok(extrude_profile(profile, 1.0))
    } else {
        Err("シーンの最後の式はSdf2またはSdf3形状にしてください".into())
    }
}

fn extrude_profile(profile: Shape2, depth: f32) -> Shape {
    Shape::Extrude2 {
        profile: Box::new(profile),
        half_depth: depth * 0.5,
    }
}
