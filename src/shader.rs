use wesl::{CompileOptions, Compiler, resolver::VirtualResolver};

pub fn compose(from: &str, to: &str) -> Result<String, String> {
    let scene_module = if from == to {
        // The first frame and the settled morph pipeline use the same scene for
        // both endpoints. Keep one expanded SDF body and alias the old endpoint
        // to it instead of embedding the entire scene twice in the shader.
        let to = rename_scene_functions(to, "to");
        format!(
            "{to}\n\
             public fn scene_sdf_from(p: vec3<f32>) -> f32 {{ return scene_sdf_to(p); }}\n\
             public fn scene_material_from(p: vec3<f32>) -> vec4<f32> {{ return scene_material_to(p); }}"
        )
    } else {
        let from = rename_scene_functions(from, "from");
        let to = rename_scene_functions(to, "to");
        format!("{from}\n{to}")
    };

    let mut resolver = VirtualResolver::new();
    resolver.add_module(
        "package::render::main"
            .parse()
            .expect("valid WESL module path"),
        include_str!("shaders/render/main.wesl").into(),
    );
    resolver.add_module(
        "package::render::scene"
            .parse()
            .expect("valid WESL module path"),
        format!(
            "import package::render::sdf_utils::{{smooth_min, smooth_max, sphere, sd_box, sd_cylinder_z, sd_circle2, sd_rect2, sd_pie2, sd_polygon2, sd_line2, sd_arc2, sd_round_box3, sd_round_cylinder_z, sd_capped_cone_z, sd_torus_arc_z, sd_torus_knot, sd_line3, sd_extrude2, rotate_xyz_inverse, bend_point, bend_point2}};\n{scene_module}"
        )
        .into(),
    );
    resolver.add_module(
        "package::render::sdf_utils"
            .parse()
            .expect("valid WESL module path"),
        include_str!("shaders/render/sdf_utils.wesl").into(),
    );
    resolver.add_module(
        "package::render::grid"
            .parse()
            .expect("valid WESL module path"),
        include_str!("shaders/render/grid.wesl").into(),
    );
    resolver.add_module(
        "package::render::render_state"
            .parse()
            .expect("valid WESL module path"),
        include_str!("shaders/render/render_state.wesl").into(),
    );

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
        format!(
            "import package::render::sdf_utils::{{smooth_min, smooth_max, sphere, sd_box, sd_cylinder_z, sd_circle2, sd_rect2, sd_pie2, sd_polygon2, sd_line2, sd_arc2, sd_round_box3, sd_round_cylinder_z, sd_capped_cone_z, sd_torus_arc_z, sd_torus_knot, sd_line3, sd_extrude2, rotate_xyz_inverse, bend_point, bend_point2}};\n{scene_module}"
        )
        .into(),
    );
    resolver.add_module(
        "package::render::sdf_utils"
            .parse()
            .expect("valid WESL module path"),
        include_str!("shaders/render/sdf_utils.wesl").into(),
    );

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
