public const MIN_TRANSMITTANCE: f32 = 0.01;

public struct Viewport {
    view: vec4<f32>, // width, height, yaw, pitch
    camera: vec4<f32>, // distance, perspective focal scale, orthographic flag, morph amount
    visual: vec4<f32>, // grid spacing, fog range, label spacing, grid crossfade
    scale: vec4<f32>, // label crossfade, next scales, and guide visibility
    focus_point: vec4<f32>, // orbit target / orthographic fog origin
    animation: vec4<f32>, // elapsed seconds for time-dependent scene functions
    reference: vec4<f32>, // native view width and height, aperture radius in native pixels
    ortho_depth: vec4<f32>, // start relative to focus point, primary length, refracted segment length
    grid_opacity: vec4<f32>, // XY, YZ, XZ
};

@group(0) @binding(0) public var<uniform> viewport: Viewport;
@group(0) @binding(1) public var glyph_atlas: texture_2d<f32>;
@group(0) @binding(2) public var glyph_sampler: sampler;

fn camera_near_fade_end() -> f32 {
    // Fade within a 20-degree-equivalent shell around the orbit distance.
    let near_span = max(viewport.camera.x * 0.17632698, 0.01);
    return max(viewport.camera.x - near_span, 0.01);
}

public fn camera_near_fade(position: vec3<f32>, camera_position: vec3<f32>) -> f32 {
    // The orthographic start plane follows the scene bounds.
    if viewport.camera.z > 0.5 { return 1.0; }
    return smoothstep(0.0, camera_near_fade_end(), length(position - camera_position));
}

public fn camera_far_fade(ray_distance: f32, ray_limit: f32) -> f32 {
    if viewport.camera.z > 0.5 { return 1.0; }
    let far_span = max(ray_limit * 0.17632698, 0.01);
    let far_start = max(ray_limit - far_span, camera_near_fade_end() + 0.01);
    return 1.0 - smoothstep(far_start, ray_limit, ray_distance);
}

public fn camera_distance_fade(position: vec3<f32>, camera_position: vec3<f32>, ray_distance: f32, ray_limit: f32) -> f32 {
    return camera_near_fade(position, camera_position) * camera_far_fade(ray_distance, ray_limit);
}

public struct GuideHit {
    t: f32,
    color: vec4<f32>,
}

public fn fog_guide_color(color: vec3<f32>, alpha: f32, position: vec3<f32>, distance: f32, orthographic: bool) -> vec4<f32> {
    let fog_distance = select(distance, length(position - viewport.focus_point.xyz), orthographic);
    let fade = exp(-fog_distance / viewport.visual.y);
    let fog_color = vec3<f32>(0.035, 0.045, 0.065);
    return vec4<f32>(mix(color, fog_color, 1.0 - fade), alpha * fade);
}
