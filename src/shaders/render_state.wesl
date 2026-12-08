public struct Viewport {
    view: vec4<f32>, // width, height, yaw, pitch
    camera: vec4<f32>, // distance, perspective focal scale, orthographic flag, morph amount
    visual: vec4<f32>, // grid spacing, fog range, label spacing, grid crossfade
    scale: vec4<f32>, // label crossfade, next scales, and guide visibility
    focus_point: vec4<f32>, // orbit target / orthographic fog origin
    animation: vec4<f32>, // elapsed seconds for time-dependent scene functions
    reference: vec4<f32>, // native view width and height for screen-stable grid styling
};

@group(0) @binding(0) public var<uniform> viewport: Viewport;
@group(0) @binding(1) public var glyph_atlas: texture_2d<f32>;
@group(0) @binding(2) public var glyph_sampler: sampler;
@group(0) @binding(3) public var previous_frame: texture_2d<f32>;
@group(0) @binding(4) public var previous_frame_sampler: sampler;

public fn sample_previous_frame(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(previous_frame, previous_frame_sampler, uv);
}

public fn camera_distance_fade(distance: f32, ray_distance: f32, ray_limit: f32) -> f32 {
    let near_span = max(viewport.camera.x * 0.17632698, 0.01);
    let far_span = max(ray_limit * 0.17632698, 0.01);
    // Fade within a 20-degree-equivalent shell around the orbit distance.
    // Comparing against span alone made the model stay opaque until the camera
    // was almost inside it, since the ray distance is normally close to camera.x.
    let near_end = max(viewport.camera.x - near_span, 0.01);
    let far_start = max(ray_limit - far_span, near_end + 0.01);
    let near_fade = smoothstep(0.0, near_end, distance);
    let far_fade = 1.0 - smoothstep(far_start, ray_limit, ray_distance);
    return near_fade * far_fade;
}

