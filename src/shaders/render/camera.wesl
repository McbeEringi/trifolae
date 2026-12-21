import package::render::render_state::viewport;

public struct CameraRay {
    origin: vec3<f32>,
    direction: vec3<f32>,
    limit: f32,
    guide_origin: vec3<f32>,
    guide_direction: vec3<f32>,
    position: vec3<f32>,
    half_height: f32,
    orthographic: bool,
    grid_orientation: vec3<f32>,
}

fn aperture_sample(pixel: vec2<f32>) -> vec2<f32> {
    // Hash the render pixel without time so an idle view keeps the same sample.
    let index = u32(pixel.x) + u32(pixel.y) * u32(viewport.view.x);
    let state = index * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    let sample_bits = (word >> 22u) ^ word;
    let radius = sqrt((f32(sample_bits & 65535u) + 0.5) / 65536.0);
    let angle = (f32(sample_bits >> 16u) + 0.5) * (6.283185307 / 65536.0);
    return radius * vec2<f32>(cos(angle), sin(angle));
}

public fn camera_ray(pixel: vec2<f32>) -> CameraRay {
    let uv = (pixel / viewport.view.xy) * 2.0 - vec2<f32>(1.0);
    let aspect = viewport.view.x / viewport.view.y;
    let yaw = viewport.view.z;
    let pitch = viewport.view.w;
    let focus_point = viewport.focus_point.xyz;
    let orbit_direction = vec3<f32>(cos(yaw) * cos(pitch), sin(yaw) * cos(pitch), sin(pitch));
    let orthographic = viewport.camera.z > 0.5;
    let camera_position = focus_point + orbit_direction * select(viewport.camera.x, -viewport.ortho_depth.x, orthographic);
    var forward = -orbit_direction;
    if !orthographic { forward = normalize(focus_point - camera_position); }
    // Keep the camera basis defined at the poles so exact top/bottom views work.
    let right = vec3<f32>(-sin(yaw), cos(yaw), 0.0);
    let up = normalize(cross(right, forward));
    let half_height = select(viewport.camera.x / viewport.camera.y, viewport.focus_point.w, orthographic);
    let perspective_ray_limit = viewport.camera.x * 3.0 + length(focus_point);
    var ray_limit = select(perspective_ray_limit, viewport.ortho_depth.y, orthographic);
    var ray_origin = camera_position;
    var ray_dir = normalize(forward * viewport.camera.y + right * uv.x * aspect + up * -uv.y);
    if orthographic {
        ray_origin = camera_position + right * (uv.x * aspect * half_height) + up * (-uv.y * half_height);
        ray_dir = forward;
    }
    let guide_origin = ray_origin;
    let guide_direction = ray_dir;
    let aperture_pixels = viewport.reference.z;
    if aperture_pixels > 0.0 {
        let sample = aperture_sample(pixel);
        let aperture_radius = aperture_pixels * (2.0 * half_height / viewport.reference.y);
        let aperture_offset = aperture_radius * (right * sample.x + up * sample.y);
        let focus_depth = dot(focus_point - ray_origin, forward);
        if orthographic {
            // Tilt around the focal plane rather than around the bounds-dependent start plane.
            let slope = aperture_offset / max(half_height, 0.001);
            ray_origin -= slope * focus_depth;
            ray_dir = normalize(forward + slope);
            ray_limit /= dot(ray_dir, forward);
        } else {
            let focus_hit = ray_origin + ray_dir * (focus_depth / dot(ray_dir, forward));
            ray_origin += aperture_offset;
            ray_dir = normalize(focus_hit - ray_origin);
        }
    }
    let grid_orientation = select(vec3<f32>(0.0, 0.0, 1.0), orbit_direction, orthographic);
    return CameraRay(ray_origin, ray_dir, ray_limit, guide_origin, guide_direction, camera_position, half_height, orthographic, grid_orientation);
}
