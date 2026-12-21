import package::render::render_state::viewport;
import package::render::scene::{scene_sdf_from, scene_sdf_to, scene_material_from, scene_material_to};
import package::sdf_ops::SceneMaterial;

public fn scene_sdf(p: vec3<f32>) -> f32 {
    let blend = pow(viewport.camera.w, 0.3);
    // WGSL evaluates both arguments to mix, so branch after morphing to skip
    // the previous scene's potentially expensive SDF entirely.
    if blend >= 1.0 { return scene_sdf_to(p); }
    if blend <= 0.0 { return scene_sdf_from(p); }
    return mix(scene_sdf_from(p), scene_sdf_to(p), blend);
}

public fn scene_material(p: vec3<f32>) -> SceneMaterial {
    let blend = pow(viewport.camera.w, 0.3);
    if blend >= 1.0 { return scene_material_to(p); }
    if blend <= 0.0 { return scene_material_from(p); }
    let previous = scene_material_from(p);
    let next = scene_material_to(p);
    return SceneMaterial(mix(previous.rgba, next.rgba, blend), mix(previous.ior, next.ior, blend));
}
