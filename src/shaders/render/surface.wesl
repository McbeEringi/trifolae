import package::render::render_state::MIN_TRANSMITTANCE;
import package::render::scene_sampling::scene_sdf;

const NORMAL_EPSILON: f32 = 0.001;
const BAYER_4X4 = array(
    0u, 8u, 2u, 10u,
    12u, 4u, 14u, 6u,
    3u, 11u, 1u, 9u,
    15u, 7u, 13u, 5u,
);

public fn near_fade_threshold(pixel: vec2<f32>) -> f32 {
    let cell = vec2<u32>(pixel) & vec2<u32>(3u);
    return (f32(BAYER_4X4[cell.y * 4u + cell.x]) + 0.5) / 16.0;
}

public fn surface_alpha(alpha: f32, near_fade: f32, far_fade: f32, near_threshold: f32) -> f32 {
    let transparent = 1.0 - alpha >= MIN_TRANSMITTANCE;
    let near_coverage = select(f32(near_fade >= near_threshold), near_fade, transparent);
    return alpha * (near_coverage * far_fade);
}

public fn normal_at(p: vec3<f32>, distance: f32) -> vec3<f32> {
    // Reuse the ray march's sample for the forward differences.
    let e = NORMAL_EPSILON;
    return normalize(vec3<f32>(
        scene_sdf(p + vec3<f32>(e, 0.0, 0.0)) - distance,
        scene_sdf(p + vec3<f32>(0.0, e, 0.0)) - distance,
        scene_sdf(p + vec3<f32>(0.0, 0.0, e)) - distance,
    ));
}

public fn shade_surface(color: vec3<f32>, normal: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    let light = normalize(vec3<f32>(-0.5, 0.8, 1.0));
    let diffuse = max(dot(normal, light), 0.0);
    let rim = pow(1.0 - max(dot(normal, -direction), 0.0), 3.0);
    return color * (0.18 + 0.82 * diffuse) + color * 0.18 * rim;
}
