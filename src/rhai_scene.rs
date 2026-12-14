mod csg;
mod material;
mod primitives;
mod transforms;
mod values;

use rhai::{Dynamic, Engine, EvalAltResult};

use crate::scene::{Scene, Shape, Shape2};

type EvalResult<T> = Result<T, Box<EvalAltResult>>;

pub fn compile(source: &str) -> Result<Scene, String> {
    csg::reset_smoothness();
    let mut engine = Engine::new();
    engine.register_type_with_name::<Shape>("Shape");
    engine.register_type_with_name::<Shape2>("Sdf2");
    primitives::register(&mut engine);
    transforms::register(&mut engine);
    material::register(&mut engine);
    engine.register_fn("deg2rad", |degrees: Dynamic| -> EvalResult<f64> {
        Ok((values::number(&degrees)? as f64).to_radians())
    });
    csg::register(&mut engine);

    engine
        .eval::<Dynamic>(source)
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
        material: Default::default(),
    }
}
