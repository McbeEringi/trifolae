import package::render::scene::{scene_sdf_from, scene_sdf_to, scene_material_from, scene_material_to};
import package::render::grid::{z_axis_overlay, grid_layer};
import package::render::render_state::{viewport, camera_distance_fade};
import package::sdf_utils::{smooth_min, smooth_max, sphere, sd_box, sd_cylinder_z, rotate_xyz_inverse};

fn scene_sdf(p: vec3<f32>) -> f32 {
    let blend = pow(viewport.camera.w, 0.3);
    // WGSL evaluates both arguments to mix, so branch after morphing to skip
    // the previous scene's potentially expensive SDF entirely.
    if blend >= 1.0 { return scene_sdf_to(p); }
    if blend <= 0.0 { return scene_sdf_from(p); }
    return mix(scene_sdf_from(p), scene_sdf_to(p), blend);
}

fn scene_material(p: vec3<f32>) -> vec4<f32> {
    let blend = pow(viewport.camera.w, 0.3);
    if blend >= 1.0 { return scene_material_to(p); }
    if blend <= 0.0 { return scene_material_from(p); }
    return mix(scene_material_from(p), scene_material_to(p), blend);
}

fn normal_at(p: vec3<f32>) -> vec3<f32> {
    let e = 0.001;
    return normalize(vec3<f32>(
        scene_sdf(p + vec3<f32>(e, 0.0, 0.0)) - scene_sdf(p - vec3<f32>(e, 0.0, 0.0)),
        scene_sdf(p + vec3<f32>(0.0, e, 0.0)) - scene_sdf(p - vec3<f32>(0.0, e, 0.0)),
        scene_sdf(p + vec3<f32>(0.0, 0.0, e)) - scene_sdf(p - vec3<f32>(0.0, 0.0, e)),
    ));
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
    let camera_position = focus_point + viewport.camera.x * vec3<f32>(cos(yaw) * cos(pitch), sin(yaw) * cos(pitch), sin(pitch));
    let forward = normalize(focus_point - camera_position);
    // Keep the camera basis defined at the poles so exact top/bottom views work.
    let right = vec3<f32>(-sin(yaw), cos(yaw), 0.0);
    let up = normalize(cross(right, forward));
    let orthographic = viewport.camera.z > 0.5;
    let half_height = select(viewport.camera.x / viewport.camera.y, viewport.focus_point.w, orthographic);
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

    let background = viewport.animation.yzw;
    var color = vec3<f32>(0.0);
    var transmittance = 1.0;
    var first_hit_t = 1.0e20;
    var t = 0.0;
    var nearest_d = 1.0e20;
    var nearest_t = 0.0;
    var nearest_p = ray_origin;
    var armed_for_surface = true;
    let abs_grid_direction = max(abs(ray_dir.z), 0.0001);
    let grid_direction = select(-abs_grid_direction, abs_grid_direction, ray_dir.z >= 0.0);
    let t_to_grid = -ray_origin.z / grid_direction;
    let hits_grid = abs(ray_dir.z) > 0.0001 && t_to_grid > 0.0 && t_to_grid < ray_limit;
    let grid_t = select(1.0e20, t_to_grid, hits_grid);
    var grid_drawn = false;
    var grid = vec4<f32>(0.0);
    if viewport.scale.w > 0.5 {
        // Neighboring fragments must also supply derivatives when their rays miss the grid.
        let grid_position = ray_origin + ray_dir * clamp(t_to_grid, 0.0, ray_limit);
        let grid_footprint = fwidth(grid_position.xy) * (viewport.view.y / viewport.reference.y);
        if hits_grid {
            grid = grid_layer(grid_position, grid_footprint, grid_t, orthographic, half_height);
            grid.a *= camera_distance_fade(length(grid_position - camera_position), grid_t, ray_limit);
        }
    }
    let hit_epsilon = 0.001;

    // Front-to-back alpha compositing. Transparent surfaces do not terminate the ray.
    for (var i = 0; i < 256; i = i + 1) {
        if transmittance < 0.01 { break; }
        if grid.a > 0.0 && !grid_drawn && grid_t <= t && grid_t < first_hit_t {
            color += transmittance * grid.a * grid.rgb;
            transmittance *= 1.0 - grid.a;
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

    let background_color = mix(background, grid.rgb, select(grid.a, 0.0, grid_drawn));
    color += transmittance * background_color;

    if viewport.scale.w > 0.5 {
        let fog_origin = select(camera_position, focus_point, orthographic);
        let z_axis = z_axis_overlay(ray_origin, ray_dir, camera_position, fog_origin, grid_fog_range, half_height, orthographic, ray_limit);
        if z_axis.a > 0.0 { color = mix(color, z_axis.rgb, z_axis.a * transmittance); }
    }

    // A changing time hash makes each actual SDF redraw visible during debugging.
    // let marker_size = 16.0;
    // if pixel.x >= viewport.view.x - marker_size && pixel.y < marker_size {
    //     let redraw_tick = floor(viewport.animation.x * 1000.0);
    //     let hash = fract(sin(redraw_tick * 12.9898 + 78.233) * 43758.5453);
    //     let marker_color = vec3<f32>(fract(hash * 17.0), fract(hash * 31.0), fract(hash * 47.0));
    //     return vec4<f32>(marker_color, 1.0);
    // }
    return vec4<f32>(color, 1.0);
}
