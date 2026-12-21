import package::render::camera::CameraRay;
import package::render::guides::{primary_guides, take_guides, update_refracted_guides, take_remaining_guides};
import package::render::render_state::{viewport, MIN_TRANSMITTANCE, camera_near_fade, camera_far_fade};
import package::render::scene_sampling::{scene_sdf, scene_material};
import package::render::surface::{near_fade_threshold, normal_at, shade_surface, surface_alpha};

const HIT_EPSILON: f32 = 0.001;

public fn trace_scene(camera: CameraRay, pixel: vec2<f32>) -> vec3<f32> {
    let ray_origin = camera.origin;
    var ray_dir = camera.direction;
    var ray_limit = camera.limit;
    let camera_position = camera.position;
    let half_height = camera.half_height;
    let orthographic = camera.orthographic;
    let background = viewport.animation.yzw;
    let near_threshold = near_fade_threshold(pixel);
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
    var guides = primary_guides(camera);
    // Front-to-back alpha compositing. Transparent surfaces do not terminate the ray.
    for (var i = 0; i < 128; i = i + 1) {
        if transmittance < MIN_TRANSMITTANCE { break; }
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
            let material = scene_material(p);
            if material.rgba.a > 0.0 {
                let foreground = take_guides(&guides, t, orthographic || first_hit_t == 1.0e20 || segment_start_t > 0.0);
                color += transmittance * foreground.rgb;
                transmittance *= 1.0 - foreground.a;
                if first_hit_t == 1.0e20 { first_hit_t = t; }
                let n = normal_at(p, d);
                let surface_color = shade_surface(material.rgba.rgb, n, ray_dir);
                let alpha = surface_alpha(material.rgba.a, camera_near_fade(p, camera_position), camera_far_fade(t, ray_limit), near_threshold);
                color += transmittance * alpha * surface_color;
                transmittance *= 1.0 - alpha;
                if transmittance >= MIN_TRANSMITTANCE {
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
                        update_refracted_guides(&guides, camera, p, ray_dir, t, ray_limit);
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
        if nearest_d < pixel_world {
            let nearest_p = ray_origin + ray_dir * nearest_t;
            let material = scene_material(nearest_p);
            let alpha = surface_alpha(material.rgba.a, camera_near_fade(nearest_p, camera_position), camera_far_fade(nearest_t, ray_limit), near_threshold);
            let coverage = 1.0 - smoothstep(0.0, pixel_world, nearest_d);
            let near_alpha = coverage * alpha;
            if near_alpha >= MIN_TRANSMITTANCE {
                let foreground = take_guides(&guides, nearest_t, true);
                color += transmittance * foreground.rgb;
                transmittance *= 1.0 - foreground.a;
                let n = normal_at(nearest_p, nearest_d);
                let light = normalize(vec3<f32>(-0.5, 0.8, 1.0));
                let diffuse = max(dot(n, light), 0.0);
                let surface_color = material.rgba.rgb * (0.18 + 0.82 * diffuse);
                color += transmittance * near_alpha * surface_color;
                transmittance *= 1.0 - near_alpha;
            }
        }
    }

    let remaining_guides = take_remaining_guides(&guides, ray_limit, orthographic);
    color += transmittance * (remaining_guides.rgb + (1.0 - remaining_guides.a) * background);

    // A changing time hash makes each actual SDF redraw visible during debugging.
    // let marker_size = 16.0;
    // if pixel.x >= viewport.view.x - marker_size && pixel.y < marker_size {
    //     let redraw_tick = floor(viewport.animation.x * 1000.0);
    //     let hash = fract(sin(redraw_tick * 12.9898 + 78.233) * 43758.5453);
    //     let marker_color = vec3<f32>(fract(hash * 17.0), fract(hash * 31.0), fract(hash * 47.0));
    //     return marker_color;
    // }
    return color;
}
