use wesl::{CompileOptions, Compiler, resolver::VirtualResolver};

const SDF_IMPORT: &str = "import package::sdf_utils::{smooth_min, smooth_max, sphere, sd_box, \
    sd_cylinder_z, sd_circle2, sd_rect2, sd_pie2, sd_round_pie2, sd_polygon2, sd_line2, sd_arc2, sd_round_box3, \
    sd_edge_round_box3, sd_capped_cone_z, sd_torus_arc_z, sd_torus_knot, \
    sd_line3, sd_extrude2, rotate_xyz_inverse, bend_point, bend_point2};";

const SDF_OPS_IMPORT: &str = "import package::sdf_ops::{translate_point2, translate_point3, \
    rotate_point2_inverse, scale_point2, scale_point3, matrix_point2, matrix_point3, revolve_point, \
    elongate_local2, elongate_local3, elongate_point2, elongate_point3, elongate_distance2, \
    elongate_distance3, scale_distance, offset_distance, shell_distance, subtract_distance, \
    union_material_weight, intersection_material_weight, SceneMaterial, set_material_color, set_material_opacity};";

fn add_sdf_modules(resolver: &mut VirtualResolver) {
    for (name, source) in [
        ("package::sdf_utils", include_str!("shaders/sdf_utils.wesl")),
        ("package::sdf_ops", include_str!("shaders/sdf_ops.wesl")),
    ] {
        resolver.add_module(name.parse().expect("valid SDF module path"), source.into());
    }
}

pub fn compose(from: &str, to: &str) -> Result<String, String> {
    let scene_module = if from == to {
        // The first frame and the settled morph pipeline use the same scene for
        // both endpoints. Keep one expanded SDF body and alias the old endpoint
        // to it instead of embedding the entire scene twice in the shader.
        let to = rename_scene_functions(to, "to");
        format!(
            "{to}\n\
             public fn scene_sdf_from(p: vec3<f32>) -> f32 {{ return scene_sdf_to(p); }}\n\
             public fn scene_material_from(p: vec3<f32>) -> SceneMaterial {{ return scene_material_to(p); }}"
        )
    } else {
        let from = rename_scene_functions(from, "from");
        let to = rename_scene_functions(to, "to");
        format!("{from}\n{to}")
    };

    let mut resolver = VirtualResolver::new();
    for (name, source) in [
        (
            "package::render::main",
            include_str!("shaders/render/main.wesl"),
        ),
        (
            "package::render::camera",
            include_str!("shaders/render/camera.wesl"),
        ),
        (
            "package::render::scene_sampling",
            include_str!("shaders/render/scene_sampling.wesl"),
        ),
        (
            "package::render::surface",
            include_str!("shaders/render/surface.wesl"),
        ),
        (
            "package::render::raymarch",
            include_str!("shaders/render/raymarch.wesl"),
        ),
        (
            "package::render::axis",
            include_str!("shaders/render/axis.wesl"),
        ),
        (
            "package::render::grid",
            include_str!("shaders/render/grid.wesl"),
        ),
        (
            "package::render::guides",
            include_str!("shaders/render/guides.wesl"),
        ),
        (
            "package::render::render_state",
            include_str!("shaders/render/render_state.wesl"),
        ),
    ] {
        resolver.add_module(name.parse().expect("valid WESL module path"), source.into());
    }
    resolver.add_module(
        "package::render::scene"
            .parse()
            .expect("valid WESL module path"),
        format!("{SDF_IMPORT}\n{SDF_OPS_IMPORT}\n{scene_module}").into(),
    );
    add_sdf_modules(&mut resolver);

    let options = CompileOptions {
        keep_main: true,
        ..Default::default()
    };
    Compiler::new_with_resolver(options, resolver)
        .compile_module(
            &"package::render::main"
                .parse()
                .expect("valid WESL module path"),
        )
        .map(|compiled| compiled.syntax.to_string())
        .map_err(|error| format!("WESL: {error}"))
}

pub fn presentation() -> Result<String, String> {
    let mut resolver = VirtualResolver::new();
    resolver.add_module(
        "package::presentation::presentation"
            .parse()
            .expect("valid WESL module path"),
        include_str!("shaders/presentation/presentation.wesl").into(),
    );

    Compiler::new_with_resolver(
        CompileOptions {
            keep_main: true,
            ..Default::default()
        },
        resolver,
    )
    .compile_module(
        &"package::presentation::presentation"
            .parse()
            .expect("valid WESL module path"),
    )
    .map(|compiled| compiled.syntax.to_string())
    .map_err(|error| format!("WESL: {error}"))
}

pub fn mesh_evaluator(scene_functions: &str) -> Result<String, String> {
    let scene_module = scene_functions.replace("fn scene_sdf(", "public fn scene_sdf(");
    let mut resolver = VirtualResolver::new();
    resolver.add_module(
        "package::mesh::eval"
            .parse()
            .expect("valid WESL module path"),
        include_str!("shaders/mesh/eval.wesl").into(),
    );
    resolver.add_module(
        "package::mesh::scene"
            .parse()
            .expect("valid WESL module path"),
        format!("{SDF_IMPORT}\n{SDF_OPS_IMPORT}\n{scene_module}").into(),
    );
    add_sdf_modules(&mut resolver);

    Compiler::new_with_resolver(
        CompileOptions {
            keep_main: true,
            ..Default::default()
        },
        resolver,
    )
    .compile_module(
        &"package::mesh::eval"
            .parse()
            .expect("valid WESL module path"),
    )
    .map(|compiled| compiled.syntax.to_string())
    .map_err(|error| format!("WESL mesh evaluator: {error}"))
}

fn rename_scene_functions(functions: &str, suffix: &str) -> String {
    functions
        .replace("fn scene_sdf(", &format!("public fn scene_sdf_{suffix}("))
        .replace(
            "fn scene_material(",
            &format!("public fn scene_material_{suffix}("),
        )
}
