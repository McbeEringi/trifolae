import package::render::scene::{scene_sdf_from, scene_sdf_to, scene_material_from, scene_material_to};
import package::render::axis::axis_hit;
import package::render::grid::{GridAxes, grid_axes, grid_coordinates, grid_layer};
import package::render::render_state::{viewport, GuideHit, camera_distance_fade, camera_near_fade, camera_far_fade};
import package::sdf_ops::SceneMaterial;
import package::sdf_utils::{smooth_min, smooth_max, sphere, sd_box, sd_cylinder_z, rotate_xyz_inverse};

const HIT_EPSILON: f32 = 0.001;
const NORMAL_EPSILON: f32 = 0.001;
const BAYER_4X4 = array(
    0u, 8u, 2u, 10u,
    12u, 4u, 14u, 6u,
    3u, 11u, 1u, 9u,
    15u, 7u, 13u, 5u,
);

fn near_fade_threshold(pixel: vec2<f32>) -> f32 {
    let cell = vec2<u32>(pixel) & vec2<u32>(3u);
    return (f32(BAYER_4X4[cell.y * 4u + cell.x]) + 0.5) / 16.0;
}

fn scene_sdf(p: vec3<f32>) -> f32 {
    let blend = pow(viewport.camera.w, 0.3);
    // WGSL evaluates both arguments to mix, so branch after morphing to skip
    // the previous scene's potentially expensive SDF entirely.
    if blend >= 1.0 { return scene_sdf_to(p); }
    if blend <= 0.0 { return scene_sdf_from(p); }
    return mix(scene_sdf_from(p), scene_sdf_to(p), blend);
}

fn scene_material(p: vec3<f32>) -> SceneMaterial {
    let blend = pow(viewport.camera.w, 0.3);
    if blend >= 1.0 { return scene_material_to(p); }
    if blend <= 0.0 { return scene_material_from(p); }
    let previous = scene_material_from(p);
    let next = scene_material_to(p);
    return SceneMaterial(mix(previous.rgba, next.rgba, blend), mix(previous.ior, next.ior, blend));
}

fn normal_at(p: vec3<f32>, distance: f32) -> vec3<f32> {
    // Reuse the ray march's sample for the forward differences.
    let e = NORMAL_EPSILON;
    return normalize(vec3<f32>(
        scene_sdf(p + vec3<f32>(e, 0.0, 0.0)) - distance,
        scene_sdf(p + vec3<f32>(0.0, e, 0.0)) - distance,
        scene_sdf(p + vec3<f32>(0.0, 0.0, e)) - distance,
    ));
}

fn shade_surface(color: vec3<f32>, normal: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    let light = normalize(vec3<f32>(-0.5, 0.8, 1.0));
    let diffuse = max(dot(normal, light), 0.0);
    let rim = pow(1.0 - max(dot(normal, -direction), 0.0), 3.0);
    return color * (0.18 + 0.82 * diffuse) + color * 0.18 * rim;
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

struct Guides {
    hits: array<GuideHit, 6>, // XY, YZ, XZ grids, then X, Y, Z axes
    drawn: u32,
}

fn take_guides(guides: ptr<function, Guides>, depth: f32, include_grid: bool) -> vec4<f32> {
    var pending = 0u;
    for (var i = select(3u, 0u, include_grid); i < 6u; i += 1u) {
        let hit = (*guides).hits[i];
        let bit = 1u << i;
        if ((*guides).drawn & bit) == 0u && hit.color.a > 0.0 && hit.t <= depth {
            pending |= bit;
        }
    }
    (*guides).drawn |= pending;

    // Composite only the guides that intersect this pixel before the next surface.
    var color = vec4<f32>(0.0);
    while pending != 0u {
        var nearest = firstTrailingBit(pending);
        var remaining = pending & (pending - 1u);
        while remaining != 0u {
            let i = firstTrailingBit(remaining);
            if (*guides).hits[i].t < (*guides).hits[nearest].t { nearest = i; }
            remaining &= remaining - 1u;
        }
        let layer = (*guides).hits[nearest].color;
        color += vec4<f32>(layer.rgb * layer.a, layer.a) * (1.0 - color.a);
        pending &= ~(1u << nearest);
    }
    return color;
}

fn update_axis_hits(guides: ptr<function, Guides>, origin: vec3<f32>, direction: vec3<f32>, start_t: f32, camera_position: vec3<f32>, half_height: f32, orthographic: bool, ray_limit: f32) {
    for (var axis = 0u; axis < 3u; axis += 1u) {
        let guide = axis + 3u;
        if ((*guides).drawn & (1u << guide)) == 0u {
            (*guides).hits[guide] = axis_hit(axis, origin, direction, start_t, camera_position, half_height, orthographic, ray_limit);
        }
    }
}

fn primary_grid(axes: GridAxes, opacity: f32, origin: vec3<f32>, direction: vec3<f32>, ray_limit: f32, camera_position: vec3<f32>, orthographic: bool, half_height: f32) -> GuideHit {
    let normal = cross(axes.right, axes.up);
    let direction_normal = dot(direction, normal);
    let abs_grid_direction = max(abs(direction_normal), 0.0001);
    let grid_direction = select(-abs_grid_direction, abs_grid_direction, direction_normal >= 0.0);
    let t = -dot(origin, normal) / grid_direction;
    let hits_grid = abs(direction_normal) > 0.0001 && (orthographic || (t > 0.0 && t < ray_limit));
    // Neighboring fragments must also supply derivatives when their rays miss the grid.
    // In orthographic mode the guides can lie on either side of the model's depth interval.
    let grid_t = select(clamp(t, 0.0, ray_limit), t, orthographic);
    let position = origin + direction * grid_t;
    let grid_xy = grid_coordinates(position, axes);
    let footprint = fwidth(grid_xy) * (viewport.view.y / viewport.reference.y);
    if !hits_grid { return GuideHit(ray_limit, vec4<f32>(0.0)); }
    var grid = grid_layer(axes, position, grid_xy, footprint, t, orthographic, half_height);
    grid.a *= camera_distance_fade(position, camera_position, t, ray_limit) * opacity;
    return GuideHit(t, grid);
}

fn secondary_grid(axes: GridAxes, opacity: f32, origin: vec3<f32>, direction: vec3<f32>, start_t: f32, ray_limit: f32, camera_position: vec3<f32>, orthographic: bool, half_height: f32) -> GuideHit {
    let normal = cross(axes.right, axes.up);
    let direction_normal = dot(direction, normal);
    if abs(direction_normal) <= 0.0001 {
        return GuideHit(ray_limit, vec4<f32>(0.0));
    }
    let distance = -dot(origin, normal) / direction_normal;
    let t = start_t + distance;
    if distance <= 0.0 || (!orthographic && t >= ray_limit) {
        return GuideHit(ray_limit, vec4<f32>(0.0));
    }
    let position = origin + direction * distance;
    // Estimate footprint without derivatives inside a ray-dependent branch.
    let perspective_pixel = 2.0 * t / (viewport.camera.y * viewport.reference.y);
    let pixel_world = select(perspective_pixel, 2.0 * half_height / viewport.reference.y, orthographic);
    let footprint = pixel_world * (vec2<f32>(1.0) + abs(grid_coordinates(direction, axes) / direction_normal));
    var grid = grid_layer(axes, position, grid_coordinates(position, axes), footprint, t, orthographic, half_height);
    grid.a *= camera_distance_fade(position, camera_position, t, ray_limit) * opacity;
    return GuideHit(t, grid);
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
        let sample = aperture_sample(pixel.xy);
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

    let background = viewport.animation.yzw;
    let near_threshold = near_fade_threshold(pixel.xy);
    var color = vec3<f32>(0.0);
    var transmittance = 1.0;
    var first_hit_t = 1.0e20;
    var crossed_surface = false;
    var t = 0.0;
    var segment_origin = ray_origin;
    var segment_start_t = 0.0;
    var medium_ior = 1.0;
    var nearest_d = 1.0e20;
    var nearest_t = 0.0;
    var armed_for_surface = true;
    let grid_orientation = select(vec3<f32>(0.0, 0.0, 1.0), orbit_direction, orthographic);
    let missed_guide = GuideHit(ray_limit, vec4<f32>(0.0));
    var guides = Guides(array(missed_guide, missed_guide, missed_guide, missed_guide, missed_guide, missed_guide), 0u);
    if viewport.scale.w > 0.5 {
        update_axis_hits(&guides, guide_origin, guide_direction, 0.0, camera_position, half_height, orthographic, ray_limit);
        for (var plane = 0u; plane < 3u; plane += 1u) {
            let opacity = viewport.grid_opacity[plane];
            if opacity > 0.0 {
                let axes = grid_axes(plane, grid_orientation);
                guides.hits[plane] = primary_grid(axes, opacity, guide_origin, guide_direction, ray_limit, camera_position, orthographic, half_height);
            }
        }
    }
    // Front-to-back alpha compositing. Transparent surfaces do not terminate the ray.
    for (var i = 0; i < 128; i = i + 1) {
        if transmittance < 0.01 { break; }
        if t > ray_limit { break; }
        let p = segment_origin + ray_dir * (t - segment_start_t);
        let d = scene_sdf(p);
        if !crossed_surface && d > 0.0 && d < nearest_d {
            nearest_d = d;
            nearest_t = t;
        }
        if !armed_for_surface && abs(d) > HIT_EPSILON * 3.0 {
            armed_for_surface = true;
        }
        if armed_for_surface && abs(d) < HIT_EPSILON {
            crossed_surface = true;
            if camera_near_fade(p, camera_position) < near_threshold {
                armed_for_surface = false;
                t += HIT_EPSILON * 2.5;
                continue;
            }
            let foreground = take_guides(&guides, t, orthographic || first_hit_t == 1.0e20 || segment_start_t > 0.0);
            color += transmittance * foreground.rgb;
            transmittance *= 1.0 - foreground.a;
            if first_hit_t == 1.0e20 { first_hit_t = t; }
            let material = scene_material(p);
            let n = normal_at(p, d);
            let fade = camera_far_fade(t, ray_limit);
            let surface_color = shade_surface(material.rgba.rgb, n, ray_dir);
            let surface_alpha = material.rgba.a * fade;
            color += transmittance * surface_alpha * surface_color;
            transmittance *= 1.0 - surface_alpha;
            if transmittance >= 0.01 {
                let entering = dot(ray_dir, n) < 0.0;
                let surface_ior = max(material.ior, 1.0e-6);
                let incident_ior = select(medium_ior, surface_ior, !entering && first_hit_t == t);
                let next_ior = select(1.0, surface_ior, entering);
                if incident_ior != next_ior {
                    let normal = select(-n, n, entering);
                    let ratio = min(incident_ior / next_ior, 1.0e6);
                    let direction = refract(ray_dir, normal, ratio);
                    if dot(direction, direction) > 0.0 {
                        ray_dir = normalize(direction);
                        medium_ior = next_ior;
                    } else {
                        ray_dir = reflect(ray_dir, normal);
                        medium_ior = incident_ior;
                    }
                    segment_origin = p;
                    segment_start_t = t;
                    if orthographic {
                        ray_limit = t + viewport.ortho_depth.z;
                    }
                    if viewport.scale.w > 0.5 {
                        for (var plane = 0u; plane < 3u; plane += 1u) {
                            let opacity = viewport.grid_opacity[plane];
                            if opacity > 0.0 && (guides.drawn & (1u << plane)) == 0u {
                                let axes = grid_axes(plane, grid_orientation);
                                guides.hits[plane] = secondary_grid(axes, opacity, p, ray_dir, t, ray_limit, camera_position, orthographic, half_height);
                            }
                        }
                        update_axis_hits(&guides, p, ray_dir, t, camera_position, half_height, orthographic, ray_limit);
                    }
                }
            }
            armed_for_surface = false;
            t += HIT_EPSILON * 2.5;
        } else {
            t += max(abs(d), HIT_EPSILON * 0.5);
        }
    }

    // Use a native-resolution pixel for silhouette coverage at every render scale.
    if !crossed_surface {
        let perspective_pixel = 2.0 * nearest_t / (viewport.camera.y * viewport.reference.y);
        let pixel_world = max(select(perspective_pixel, 2.0 * half_height / viewport.reference.y, orthographic), 0.0005);
        let nearest_p = ray_origin + ray_dir * nearest_t;
        if nearest_d < pixel_world && camera_near_fade(nearest_p, camera_position) >= near_threshold {
            let foreground = take_guides(&guides, nearest_t, true);
            color += transmittance * foreground.rgb;
            transmittance *= 1.0 - foreground.a;
            let coverage = (1.0 - smoothstep(0.0, pixel_world, nearest_d))
                * camera_far_fade(nearest_t, ray_limit);
            let material = scene_material(nearest_p);
            let n = normal_at(nearest_p, nearest_d);
            let light = normalize(vec3<f32>(-0.5, 0.8, 1.0));
            let diffuse = max(dot(n, light), 0.0);
            let surface_color = material.rgba.rgb * (0.18 + 0.82 * diffuse);
            let near_alpha = coverage * material.rgba.a;
            color += transmittance * near_alpha * surface_color;
            transmittance *= 1.0 - near_alpha;
        }
    }

    var guide_limit = ray_limit;
    if orthographic {
        for (var guide = 0u; guide < 6u; guide += 1u) {
            guide_limit = max(guide_limit, guides.hits[guide].t);
        }
    }
    let remaining_guides = take_guides(&guides, guide_limit, true);
    color += transmittance * (remaining_guides.rgb + (1.0 - remaining_guides.a) * background);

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
