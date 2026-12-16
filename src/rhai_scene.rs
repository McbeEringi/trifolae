mod csg;
mod material;
mod primitives;
mod transforms;
mod values;

use std::{cell::RefCell, collections::VecDeque};

use rhai::{Array, Dynamic, Engine, EvalAltResult};

use crate::scene::{Scene, Shape, Shape2};

type EvalResult<T> = Result<T, Box<EvalAltResult>>;

thread_local! {
    static ENGINE: Engine = create_engine();
    static PRINT_OUTPUT: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
}

fn create_engine() -> Engine {
    let mut engine = Engine::new();
    engine.on_print(|message| {
        PRINT_OUTPUT.with_borrow_mut(|output| {
            if output.len() == 256 {
                output.pop_front();
            }
            output.push_back(message.to_string());
        });
    });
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
    let (result, output) = compile_with_output(source);
    #[cfg(not(target_arch = "wasm32"))]
    for message in output {
        eprintln!("{message}");
    }
    #[cfg(target_arch = "wasm32")]
    crate::notify_rhai_output(output);
    result
}

pub(crate) fn compile_with_output(source: &str) -> (Result<Scene, String>, VecDeque<String>) {
    csg::reset_smoothness();
    let result = ENGINE
        .with(|engine| engine.eval::<Dynamic>(source))
        .map_err(|error| format!("Rhai: {error}"))
        .and_then(|value| {
            into_scene_shape(value)
                .map(Scene::new)
                .map_err(|error| format!("Rhai: {error}"))
        });
    let output = PRINT_OUTPUT.with_borrow_mut(std::mem::take);
    (result, output)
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

#[cfg(test)]
mod tests {
    use super::{compile, compile_with_output};

    #[test]
    fn pie_rounds_convex_corners_with_both_argument_forms() {
        let positional = compile("pie(10, PI() / 2, 1)").unwrap();
        let named = compile("pie(#{r: 10, angle: PI() / 2, round: 1})").unwrap();
        assert_eq!(positional.wgsl(), named.wgsl());
        assert!(named.wgsl().contains("sd_round_pie2"));
        let (min, max) = named.bounds();
        assert!((min[1] - (2.0_f32.sqrt() - 1.0)).abs() < 1e-5);
        assert_eq!(max[1], 10.0);
        let (min, max) = compile("pie(10, PI() * 1.5, 1)").unwrap().bounds();
        assert_eq!((min[0], max[0]), (-10.0, 10.0));
        assert!(min[1] < 0.0);
        assert_eq!(
            compile("pie(10, 2 * PI(), 2)").unwrap().wgsl(),
            compile("pie(10, 2 * PI())").unwrap().wgsl()
        );
        assert!(compile("pie(10, PI() / 2, 5)").is_err());
        assert!(compile("pie(10, PI(), -1)").is_err());
    }

    #[test]
    fn cylinder_and_cone_share_map_options_and_keep_their_positional_forms() {
        let wgsl = |source| compile(source).unwrap().wgsl();
        assert_eq!(wgsl("cylinder()"), wgsl("cone()"));
        assert_eq!(wgsl("cylinder(4, 8)"), wgsl("cone(#{r1: 4, h: 8})"));
        assert_eq!(wgsl("cylinder(4, 8, 1)"), wgsl("cone(4, 4, 8, 1)"));
        assert_eq!(
            wgsl("cylinder(#{r1: 4, r2: 2, h: 8, round: 1})"),
            wgsl("cone(4, 2, 8, 1)")
        );
        assert_eq!(wgsl("cone(4, 0, 8)"), wgsl("cone(#{r1: 4, r2: 0, h: 8})"));
    }

    #[test]
    fn rounded_cone_accounts_for_a_shortened_tip_in_its_bounds() {
        let sharp = compile("cone(4, 0, 8)").unwrap();
        assert_eq!(sharp.bounds(), ([-4.0; 3], [4.0; 3]));
        let rounded = compile("cone(4, 0, 8, 1)").unwrap();
        let (min, max) = rounded.bounds();
        assert_eq!(min[2], -4.0);
        assert!(max[2] < 4.0);
        assert!(max[0] < 4.0);
        assert!(rounded.wgsl().contains("offset_distance"));
        assert!(compile("cone(4, 0, 8, 4)").is_err());
    }

    #[test]
    fn captures_prints_in_order_even_when_evaluation_fails() {
        let (scene, output) = compile_with_output(r#"print("first"); print(42); throw "stop";"#);
        assert!(scene.is_err());
        assert_eq!(output, ["first", "42"]);
        let (scene, output) = compile_with_output("sphere(1)");
        assert!(scene.is_ok());
        assert!(output.is_empty());
    }

    #[test]
    fn align_centers_a_composite_shape_when_requested() {
        let scene =
            compile("(cube(4).move([3, 4, 5]) + cube(2).move([10, 4, 5])).align([0, 0, 0])")
                .unwrap();
        assert_eq!(scene.bounds(), ([-5.0, -2.0, -2.0], [5.0, 2.0, 2.0]));
    }

    #[test]
    fn empty_align_keeps_position_and_outside_values_extrapolate() {
        let source = "(cube(4).move([3, 4, 5]) + cube(2).move([10, 4, 5]))";
        let original = compile(source).unwrap();
        for align in [".align()", ".align(#{})"] {
            let scene = compile(&format!("{source}{align}")).unwrap();
            assert_eq!(scene.bounds(), original.bounds());
            assert_eq!(scene.wgsl(), original.wgsl());
        }

        let scene = compile("cube([2, 4, 6]).move([10, 20, 30]).align(#{x: 2, z: -2})").unwrap();
        let translated = compile("cube([2, 4, 6]).move([10, 20, 30]).move([-12, 0, -24])").unwrap();
        assert_eq!(scene.bounds(), ([-3.0, 18.0, 3.0], [-1.0, 22.0, 9.0]));
        assert_eq!(scene.wgsl(), translated.wgsl());
        assert!(compile("cube(1e20).alignX(1e20)").is_err());
    }

    #[test]
    fn align_uses_aabb_positions_and_preserves_unselected_axes() {
        let scene = compile("cube([2, 4, 6]).move([10, 20, 30]).alignZ(-1)").unwrap();
        assert_eq!(scene.bounds(), ([9.0, 18.0, 0.0], [11.0, 22.0, 6.0]));
        let scene = compile("rect([2, 4]).align(#{x: -1, y: 1})").unwrap();
        assert_eq!(scene.bounds(), ([0.0, -4.0, -0.5], [2.0, 0.0, 0.5]));
        let scene = compile("cube([2, 4, 6]).align([0.5, 0, 0])").unwrap();
        assert_eq!(scene.bounds(), ([-1.5, -2.0, -3.0], [0.5, 2.0, 3.0]));
        assert!(compile("circle().align(#{z: 1})").is_err());
    }

    #[test]
    fn align_skips_unit_components() {
        let scene = compile("cube([2, 4, 6]).move([10, 20, 30]).align([(), 0, -1])").unwrap();
        assert_eq!(scene.bounds(), ([9.0, -2.0, 0.0], [11.0, 2.0, 6.0]));
        let scene =
            compile("rect([2, 4]).move([10, 20]).align(#{x: 1, y: ()}).alignY(())").unwrap();
        assert_eq!(scene.bounds(), ([-2.0, 18.0, -0.5], [0.0, 22.0, 0.5]));
        let scene = compile("sphere(1).move([10, 20, 30]).align([(), (), ()])").unwrap();
        assert_eq!(scene.bounds(), ([9.0, 19.0, 29.0], [11.0, 21.0, 31.0]));
        assert!(compile("circle().align([parse_float(\"NaN\"), ()])").is_err());
    }

    #[test]
    fn size_and_axis_getters_return_aabb_dimensions() {
        let scene = compile(
            "let a = cube([2, 4, 6]).move([10, 20, 30]);
             let b = rect([3, 5]).move([7, 9]);
             let s = a.size;
             cube([s.x + b.width, s.y + b.size.y, s.z]).move([a.width, a.height, a.depth]);",
        )
        .unwrap();
        assert_eq!(scene.bounds(), ([-0.5, -0.5, 3.0], [4.5, 8.5, 9.0]));
        assert!(compile("cube(rect().depth)").is_err());
    }
}
