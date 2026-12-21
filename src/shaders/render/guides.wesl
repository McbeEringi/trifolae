import package::render::axis::axis_hit;
import package::render::camera::CameraRay;
import package::render::grid::{grid_axes, primary_grid, secondary_grid};
import package::render::render_state::{viewport, GuideHit};

public struct Guides {
    hits: array<GuideHit, 6>, // XY, YZ, XZ grids, then X, Y, Z axes
    drawn: u32,
}

public fn take_guides(guides: ptr<function, Guides>, depth: f32, include_grid: bool) -> vec4<f32> {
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

public fn primary_guides(camera: CameraRay) -> Guides {
    let missed_guide = GuideHit(camera.limit, vec4<f32>(0.0));
    var guides = Guides(array(missed_guide, missed_guide, missed_guide, missed_guide, missed_guide, missed_guide), 0u);
    if viewport.scale.w > 0.5 {
        update_axis_hits(&guides, camera.guide_origin, camera.guide_direction, 0.0, camera.position, camera.half_height, camera.orthographic, camera.limit);
        for (var plane = 0u; plane < 3u; plane += 1u) {
            let opacity = viewport.grid_opacity[plane];
            if opacity > 0.0 {
                let axes = grid_axes(plane, camera.grid_orientation);
                guides.hits[plane] = primary_grid(axes, opacity, camera.guide_origin, camera.guide_direction, camera.limit, camera.position, camera.orthographic, camera.half_height);
            }
        }
    }
    return guides;
}

public fn update_refracted_guides(guides: ptr<function, Guides>, camera: CameraRay, origin: vec3<f32>, direction: vec3<f32>, start_t: f32, ray_limit: f32) {
    if viewport.scale.w > 0.5 {
        for (var plane = 0u; plane < 3u; plane += 1u) {
            let opacity = viewport.grid_opacity[plane];
            if opacity > 0.0 && ((*guides).drawn & (1u << plane)) == 0u {
                let axes = grid_axes(plane, camera.grid_orientation);
                (*guides).hits[plane] = secondary_grid(axes, opacity, origin, direction, start_t, ray_limit, camera.position, camera.orthographic, camera.half_height);
            }
        }
        update_axis_hits(guides, origin, direction, start_t, camera.position, camera.half_height, camera.orthographic, ray_limit);
    }
}

public fn take_remaining_guides(guides: ptr<function, Guides>, ray_limit: f32, orthographic: bool) -> vec4<f32> {
    var guide_limit = ray_limit;
    if orthographic {
        for (var guide = 0u; guide < 6u; guide += 1u) {
            guide_limit = max(guide_limit, (*guides).hits[guide].t);
        }
    }
    return take_guides(guides, guide_limit, true);
}
