import package::render::render_state::{viewport, GuideHit, camera_distance_fade, fog_guide_color};

const AXIS_COLORS = array(
    vec3<f32>(0.85, 0.2, 0.16),
    vec3<f32>(0.18, 0.72, 0.3),
    vec3<f32>(0.18, 0.4, 0.95),
);

public fn axis_hit(axis: u32, ray_origin: vec3<f32>, ray_dir: vec3<f32>, start_t: f32, camera_position: vec3<f32>, half_height: f32, orthographic: bool, ray_limit: f32) -> GuideHit {
    var perpendicular_origin = ray_origin;
    perpendicular_origin[axis] = 0.0;
    var perpendicular_dir = ray_dir;
    perpendicular_dir[axis] = 0.0;
    let axis_denominator = dot(perpendicular_dir, perpendicular_dir);
    if axis_denominator < 1.0e-6 { return GuideHit(ray_limit, vec4<f32>(0.0)); }
    let axis_t = -dot(perpendicular_origin, perpendicular_dir) / axis_denominator;
    let t = start_t + axis_t;
    if ((!orthographic || start_t > 0.0) && axis_t <= 0.0) || (!orthographic && t >= ray_limit) {
        return GuideHit(ray_limit, vec4<f32>(0.0));
    }
    let axis_point = ray_origin + ray_dir * axis_t;
    let radial_distance = length(perpendicular_origin + perpendicular_dir * axis_t);
    let perspective_pixel = 2.0 * t / (viewport.camera.y * viewport.reference.y);
    let pixel_world = max(select(perspective_pixel, 2.0 * half_height / viewport.reference.y, orthographic), 0.0005);
    let coverage = 1.0 - smoothstep(0.8 * pixel_world, 1.8 * pixel_world, radial_distance);
    if coverage <= 0.0 { return GuideHit(ray_limit, vec4<f32>(0.0)); }
    let distance_fade = camera_distance_fade(axis_point, camera_position, t, ray_limit);
    let opacity = mix(0.48, 0.62, smoothstep(1.0, 100.0, viewport.visual.x));
    let alpha = coverage * opacity * distance_fade;
    return GuideHit(t, fog_guide_color(AXIS_COLORS[axis], alpha, axis_point, t, orthographic));
}
