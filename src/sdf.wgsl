struct Viewport {
    view: vec4<f32>, // width, height, yaw, pitch
    camera: vec4<f32>, // distance, perspective focal scale, orthographic flag, morph amount
    visual: vec4<f32>, // grid spacing, fog range, label spacing, grid crossfade
    scale: vec4<f32>, // label crossfade, next scales, and guide visibility
    focus_point: vec4<f32>, // orbit target / orthographic fog origin
    animation: vec4<f32>, // elapsed seconds for time-dependent scene functions
};

@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(0) @binding(1) var glyph_atlas: texture_2d<f32>;
@group(0) @binding(2) var glyph_sampler: sampler;

// Polynomial smooth minimum (k controls the width of the blend region).
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    return -smooth_min(-a, -b, k);
}

fn sphere(p: vec3<f32>, center: vec3<f32>, radius: f32) -> f32 {
    return length(p - center) - radius;
}

fn sd_box(p: vec3<f32>, center: vec3<f32>, half_size: vec3<f32>) -> f32 {
    let q = abs(p - center) - half_size;
    return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0);
}

fn sd_cylinder_z(p: vec3<f32>, radius: f32, half_height: f32) -> f32 {
    let d = vec2<f32>(length(p.xy) - radius, abs(p.z) - half_height);
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0);
}

fn rotate_xyz_inverse(p: vec3<f32>, degrees: vec3<f32>) -> vec3<f32> {
    let r = degrees * 0.017453292519943295;
    let cz = cos(r.z);
    let sz = sin(r.z);
    let z = vec3<f32>(cz * p.x + sz * p.y, -sz * p.x + cz * p.y, p.z);
    let cy = cos(r.y);
    let sy = sin(r.y);
    let y = vec3<f32>(cy * z.x - sy * z.z, z.y, sy * z.x + cy * z.z);
    let cx = cos(r.x);
    let sx = sin(r.x);
    return vec3<f32>(y.x, cx * y.y + sx * y.z, -sx * y.y + cx * y.z);
}

fn camera_distance_fade(distance: f32, ray_distance: f32, ray_limit: f32) -> f32 {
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

// SCENE_SDF_FUNCTION

fn normal_at(p: vec3<f32>) -> vec3<f32> {
    let e = 0.001;
    return normalize(vec3<f32>(
        scene_sdf(p + vec3<f32>(e, 0.0, 0.0)) - scene_sdf(p - vec3<f32>(e, 0.0, 0.0)),
        scene_sdf(p + vec3<f32>(0.0, e, 0.0)) - scene_sdf(p - vec3<f32>(0.0, e, 0.0)),
        scene_sdf(p + vec3<f32>(0.0, 0.0, e)) - scene_sdf(p - vec3<f32>(0.0, 0.0, e)),
    ));
}

fn y_axis_overlay(ray_origin: vec3<f32>, ray_dir: vec3<f32>, camera_position: vec3<f32>, fog_origin: vec3<f32>, fog_range: f32, half_height: f32, orthographic: bool, ray_limit: f32) -> vec4<f32> {
    let axis_denominator = dot(ray_dir.xz, ray_dir.xz);
    if axis_denominator < 1.0e-6 { return vec4<f32>(0.0); }
    let axis_t = -dot(ray_origin.xz, ray_dir.xz) / axis_denominator;
    if axis_t <= 0.0 { return vec4<f32>(0.0); }
    let axis_point = ray_origin + ray_dir * axis_t;
    let radial_distance = length(axis_point.xz);
    let perspective_pixel = 2.0 * axis_t / (viewport.camera.y * viewport.view.y);
    let pixel_world = max(select(perspective_pixel, 2.0 * half_height / viewport.view.y, orthographic), 0.0005);
    let coverage = 1.0 - smoothstep(pixel_world * 0.6, pixel_world * 1.4, radial_distance);
    if coverage <= 0.0 { return vec4<f32>(0.0); }
    let distance = length(axis_point - fog_origin);
    let fog = exp(-distance / fog_range);
    let distance_fade = camera_distance_fade(length(axis_point - camera_position), axis_t, ray_limit);
    return vec4<f32>(0.2, 0.82, 0.3, coverage * fog * distance_fade);
}

fn plane_number_ink(along: f32, across: f32, value: i32, font_spacing: f32) -> f32 {
    let signed_value = value < 0;
    let magnitude = abs(value);
    var digits = 1;
    if magnitude >= 10000 { digits = 5; }
    else if magnitude >= 1000 { digits = 4; }
    else if magnitude >= 100 { digits = 3; }
    else if magnitude >= 10 { digits = 2; }
    let character_count = digits + i32(signed_value);
    let glyph_height = font_spacing * 0.22;
    let advance = glyph_height * 0.78;
    let local_x = along / advance + f32(character_count) * 0.5;
    let local_y = 0.5 - across / glyph_height;
    let character = i32(floor(local_x));
    if character < 0 || character >= character_count || local_y < 0.0 || local_y >= 1.0 {
        return 0.0;
    }
    var code = 0;
    if signed_value && character == 0 {
        code = 10;
    } else {
        let digit_index = character - i32(signed_value);
        var divisor = 1;
        for (var i = 0; i < 4; i = i + 1) {
            if i < digits - digit_index - 1 { divisor *= 10; }
        }
        code = (magnitude / divisor) % 10;
    }
    let glyph_uv = vec2<f32>(
        (f32(code) * 32.0 + 4.0 + fract(local_x) * 24.0) / 512.0,
        (4.0 + local_y * 30.0) / 40.0,
    );
    return textureSampleLevel(glyph_atlas, glyph_sampler, glyph_uv, 0.0).r;
}

fn label_at_spacing(ground: vec3<f32>, label_spacing: f32, font_spacing: f32) -> f32 {
    let x_coordinate = round(ground.x / label_spacing) * label_spacing;
    let z_coordinate = round(ground.z / label_spacing) * label_spacing;
    let label_offset = font_spacing * 0.7;
    var ink = 0.0;
    if abs(x_coordinate) >= label_spacing * 0.5 {
        ink = max(ink, plane_number_ink(ground.x - x_coordinate, ground.z - label_offset, i32(round(x_coordinate)), font_spacing));
    }
    if abs(z_coordinate) >= label_spacing * 0.5 {
        ink = max(ink, plane_number_ink(ground.z - z_coordinate, ground.x - label_offset, i32(round(z_coordinate)), font_spacing));
    }
    return ink;
}

fn coordinate_labels(ground: vec3<f32>, label_spacing: f32, next_spacing: f32, blend: f32, font_spacing: f32) -> f32 {
    let current = label_at_spacing(ground, label_spacing, font_spacing);
    let next = label_at_spacing(ground, next_spacing, font_spacing);
    return mix(current, next, blend);
}

fn grid_mask(ground: vec3<f32>, spacing: f32) -> f32 {
    let grid_position = ground.xz / spacing;
    let cell = abs(fract(grid_position - vec2<f32>(0.5)) - vec2<f32>(0.5));
    let width = fwidth(grid_position) * 1.25;
    let line = 1.0 - min(min(smoothstep(0.0, width.x, cell.x), smoothstep(0.0, width.y, cell.y)), 1.0);
    let pixels_per_cell = 1.0 / max(max(fwidth(grid_position.x), fwidth(grid_position.y)), 1.0e-5);
    return line * smoothstep(0.8, 2.0, pixels_per_cell);
}

fn grid_layer(ground: vec3<f32>, distance: f32, spacing: f32, next_grid_spacing: f32, grid_blend: f32, label_spacing: f32, next_label_spacing: f32, label_blend: f32, fog_range: f32, focus_point: vec3<f32>, orthographic: bool) -> vec4<f32> {
    let grid = mix(grid_mask(ground, spacing), grid_mask(ground, next_grid_spacing), grid_blend);
    let x_axis_px = abs(ground.z) / max(fwidth(ground.z), 1.0e-5);
    let z_axis_px = abs(ground.x) / max(fwidth(ground.x), 1.0e-5);
    let x_axis = 1.0 - smoothstep(0.8, 1.8, x_axis_px);
    let z_axis = 1.0 - smoothstep(0.8, 1.8, z_axis_px);
    let font_spacing = spacing;
    let labels = coordinate_labels(ground, label_spacing, next_label_spacing, label_blend, font_spacing);

    let coarse_grid = smoothstep(1.0, 100.0, spacing);
    let grid_alpha = mix(0.15, 0.27, coarse_grid) * grid;
    let x_alpha = mix(0.48, 0.62, coarse_grid) * x_axis;
    let z_alpha = mix(0.48, 0.62, coarse_grid) * z_axis;
    var alpha = grid_alpha;
    var premultiplied = vec3<f32>(0.24, 0.27, 0.31) * grid_alpha;
    premultiplied = vec3<f32>(0.85, 0.2, 0.16) * x_alpha + premultiplied * (1.0 - x_alpha);
    alpha = x_alpha + alpha * (1.0 - x_alpha);
    premultiplied = vec3<f32>(0.18, 0.4, 0.95) * z_alpha + premultiplied * (1.0 - z_alpha);
    alpha = z_alpha + alpha * (1.0 - z_alpha);
    let label_alpha = labels * 0.92;
    premultiplied = vec3<f32>(0.76, 0.78, 0.82) * label_alpha + premultiplied * (1.0 - label_alpha);
    alpha = label_alpha + alpha * (1.0 - label_alpha);
    let fog_distance = select(distance, length(ground - focus_point), orthographic);
    let fade = exp(-fog_distance / fog_range);
    let fog_color = vec3<f32>(0.035, 0.045, 0.065);
    let line_color = premultiplied / max(alpha, 1.0e-5);
    let fogged_color = mix(line_color, fog_color, 1.0 - fade);
    return vec4<f32>(fogged_color, alpha * fade);
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (pixel.xy / viewport.view.xy) * 2.0 - vec2<f32>(1.0);
    let aspect = viewport.view.x / viewport.view.y;
    let yaw = viewport.view.z;
    let pitch = viewport.view.w;
    let focus_point = viewport.focus_point.xyz;
    let camera_position = focus_point + viewport.camera.x * vec3<f32>(sin(yaw) * cos(pitch), sin(pitch), cos(yaw) * cos(pitch));
    let forward = normalize(focus_point - camera_position);
    // Keep the camera basis defined at the poles so exact top/bottom views work.
    let right = vec3<f32>(cos(yaw), 0.0, -sin(yaw));
    let up = normalize(cross(right, forward));
    let orthographic = viewport.camera.z > 0.5;
    let half_height = select(viewport.camera.x / viewport.camera.y, viewport.focus_point.w, orthographic);
    let grid_spacing = viewport.visual.x;
    let grid_fog_range = viewport.visual.y;
    let perspective_ray_limit = viewport.camera.x * 3.0 + length(focus_point);
    let orthographic_ray_limit = viewport.camera.x + half_height * 3.0 + length(focus_point);
    let ray_limit = select(perspective_ray_limit, max(perspective_ray_limit, orthographic_ray_limit), orthographic);
    var ray_origin = camera_position;
    var ray_dir = normalize(forward * viewport.camera.y + right * uv.x * aspect + up * -uv.y);
    if orthographic {
        ray_origin = camera_position + right * (uv.x * aspect * half_height) + up * (-uv.y * half_height);
        ray_dir = forward;
    }

    let background = vec3<f32>(0.035, 0.045, 0.065);
    var color = vec3<f32>(0.0);
    var transmittance = 1.0;
    var first_hit_t = 1.0e20;
    var t = 0.0;
    var nearest_d = 1.0e20;
    var nearest_t = 0.0;
    var nearest_p = ray_origin;
    var armed_for_surface = true;
    var grid_t = 1.0e20;
    var grid_drawn = false;
    if abs(ray_dir.y) > 0.0001 {
        let t_to_grid = - ray_origin.y / ray_dir.y;
        if t_to_grid > 0.0 { grid_t = t_to_grid; }
    }
    let hit_epsilon = 0.001;

    // Front-to-back alpha compositing. Transparent surfaces do not terminate the ray.
    for (var i = 0; i < 256; i = i + 1) {
        if transmittance < 0.01 { break; }
        if viewport.scale.w > 0.5 && !grid_drawn && grid_t <= t && grid_t < first_hit_t {
            let grid_position = ray_origin + ray_dir * grid_t;
            let grid = grid_layer(grid_position, grid_t, grid_spacing, viewport.scale.y, viewport.visual.w, viewport.visual.z, viewport.scale.z, viewport.scale.x, grid_fog_range, focus_point, orthographic);
            let grid_alpha = grid.a * camera_distance_fade(length(grid_position - camera_position), grid_t, ray_limit);
            color += transmittance * grid_alpha * grid.rgb;
            transmittance *= 1.0 - grid_alpha;
            grid_drawn = true;
        }
        if t > ray_limit { break; }
        let p = ray_origin + ray_dir * t;
        let d = scene_sdf(p);
        if d > 0.0 && d < nearest_d {
            nearest_d = d;
            nearest_t = t;
            nearest_p = p;
        }
        if !armed_for_surface && abs(d) > hit_epsilon * 3.0 {
            armed_for_surface = true;
        }
        if armed_for_surface && abs(d) < hit_epsilon {
            if first_hit_t == 1.0e20 { first_hit_t = t; }
            let material = scene_material(p);
            let n = normal_at(p);
            let light = normalize(vec3<f32>(-0.5, 0.8, 1.0));
            let diffuse = max(dot(n, light), 0.0);
            let rim = pow(1.0 - max(dot(n, -ray_dir), 0.0), 3.0);
            let surface_color = material.rgb * (0.18 + 0.82 * diffuse) + material.rgb * 0.18 * rim;
            let surface_alpha = material.a * camera_distance_fade(length(p - camera_position), t, ray_limit);
            color += transmittance * surface_alpha * surface_color;
            transmittance *= 1.0 - surface_alpha;
            armed_for_surface = false;
            t += hit_epsilon * 2.5;
        } else {
            t += max(abs(d), hit_epsilon * 0.5);
        }
    }

    // A sub-pixel near miss contributes fractional coverage at the silhouette.
    if first_hit_t == 1.0e20 {
        let perspective_pixel = 2.0 * nearest_t / (viewport.camera.y * viewport.view.y);
        let pixel_world = max(select(perspective_pixel, 2.0 * half_height / viewport.view.y, orthographic), 0.0005);
        if nearest_d < pixel_world {
            let coverage = (1.0 - smoothstep(0.0, pixel_world, nearest_d))
                * camera_distance_fade(length(nearest_p - camera_position), nearest_t, ray_limit);
            let material = scene_material(nearest_p);
            let n = normal_at(nearest_p);
            let light = normalize(vec3<f32>(-0.5, 0.8, 1.0));
            let diffuse = max(dot(n, light), 0.0);
            let surface_color = material.rgb * (0.18 + 0.82 * diffuse);
            let near_alpha = coverage * material.a;
            color += transmittance * near_alpha * surface_color;
            transmittance *= 1.0 - near_alpha;
            first_hit_t = nearest_t;
        }
    }

    // A faint grid is part of the clear background; do not show this layer through models.
    var background_color = background;
    if viewport.scale.w > 0.5 && (first_hit_t == 1.0e20 || !grid_drawn) && grid_t > 0.0 && grid_t < ray_limit {
        let grid_position = ray_origin + ray_dir * grid_t;
        let backdrop_grid = grid_layer(grid_position, grid_t, grid_spacing, viewport.scale.y, viewport.visual.w, viewport.visual.z, viewport.scale.z, viewport.scale.x, grid_fog_range, focus_point, orthographic);
        background_color = mix(background_color, backdrop_grid.rgb, backdrop_grid.a * camera_distance_fade(length(grid_position - camera_position), grid_t, ray_limit));
    }

    color += transmittance * background_color;

    if viewport.scale.w > 0.5 {
        let fog_origin = select(camera_position, focus_point, orthographic);
        let y_axis = y_axis_overlay(ray_origin, ray_dir, camera_position, fog_origin, grid_fog_range, half_height, orthographic, ray_limit);
        if y_axis.a > 0.0 { color = mix(color, y_axis.rgb, y_axis.a * transmittance); }
    }

    // A changing time hash makes each actual SDF redraw visible during debugging.
    let marker_size = 16.0;
    if pixel.x >= viewport.view.x - marker_size && pixel.y < marker_size {
        let redraw_tick = floor(viewport.animation.x * 1000.0);
        let hash = fract(sin(redraw_tick * 12.9898 + 78.233) * 43758.5453);
        let marker_color = vec3<f32>(fract(hash * 17.0), fract(hash * 31.0), fract(hash * 47.0));
        return vec4<f32>(marker_color, 1.0);
    }
    return vec4<f32>(color, 1.0);
}
