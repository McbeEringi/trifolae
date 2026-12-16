public fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 { return min(a, b); }
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

public fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 { return max(a, b); }
    return -smooth_min(-a, -b, k);
}

public fn sphere(p: vec3<f32>, center: vec3<f32>, radius: f32) -> f32 {
    return length(p - center) - radius;
}

public fn sd_box(p: vec3<f32>, center: vec3<f32>, half_size: vec3<f32>) -> f32 {
    let q = abs(p - center) - half_size;
    return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0);
}

public fn sd_cylinder_z(p: vec3<f32>, radius: f32, half_height: f32) -> f32 {
    let d = vec2<f32>(length(p.xy) - radius, abs(p.z) - half_height);
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0);
}

public fn sd_circle2(p: vec2<f32>, radius: f32) -> f32 {
    return length(p) - radius;
}

public fn sd_rect2(p: vec2<f32>, half_size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let left_radius = select(radii.x, radii.w, p.y < 0.0);
    let right_radius = select(radii.y, radii.z, p.y < 0.0);
    let radius = select(left_radius, right_radius, p.x > 0.0);
    let q = abs(p) - half_size + vec2<f32>(radius);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - radius;
}

public fn sd_pie2(p_in: vec2<f32>, radius: f32, angle: f32) -> f32 {
    if angle >= 6.283175 { return length(p_in) - radius; }
    let p = vec2<f32>(abs(p_in.x), p_in.y);
    let c = vec2<f32>(sin(angle * 0.5), cos(angle * 0.5));
    let radial = length(p) - radius;
    let projection = clamp(dot(p, c), 0.0, radius);
    let side = c.y * p.x - c.x * p.y;
    let side_sign = select(-1.0, 1.0, side >= 0.0);
    return max(radial, length(p - c * projection) * side_sign);
}

public fn sd_round_pie2(
    p_in: vec2<f32>, rounding: f32, inset_radius: f32,
    edge_direction: vec2<f32>, edge_start: vec2<f32>, arc_end: vec2<f32>,
) -> f32 {
    let p = vec2<f32>(abs(p_in.x), p_in.y);
    let radius = length(p);
    let edge = arc_end - edge_start;
    let t = clamp(dot(p - edge_start, edge) / max(dot(edge, edge), 1e-20), 0.0, 1.0);
    let side_distance = length(p - mix(edge_start, arc_end, t));
    let on_outer_arc = arc_end.y * p.x <= arc_end.x * p.y && (arc_end.x > 0.0 || p.y >= 0.0);
    let outer_distance = select(length(p - arc_end), abs(radius - inset_radius), on_outer_arc);
    var distance = min(side_distance, outer_distance);
    var clearance = dot(p, vec2<f32>(-edge_direction.y, edge_direction.x));
    if edge_direction.y < 0.0 && dot(p, edge_direction) < 0.0 {
        // The inset of a reflex corner has an inner circular arc.
        distance = min(distance, abs(radius - rounding));
        clearance = radius;
    }
    let inside = clearance >= rounding && radius <= inset_radius;
    return select(distance, -distance, inside) - rounding;
}

public fn sd_polygon2(p: vec2<f32>, points: array<vec2<f32>, 32>, count: u32) -> f32 {
    var min_distance_sq = 1.0e30;
    var inside = false;
    var j = count - 1u;
    var i = 0u;
    loop {
        if i >= count { break; }
        let a = points[j];
        let b = points[i];
        let edge = b - a;
        let rel = p - a;
        let t = clamp(dot(rel, edge) / max(dot(edge, edge), 1.0e-20), 0.0, 1.0);
        let nearest = rel - edge * t;
        min_distance_sq = min(min_distance_sq, dot(nearest, nearest));
        if ((a.y > p.y) != (b.y > p.y)) && (p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x) {
            inside = !inside;
        }
        j = i;
        i += 1u;
    }
    let d = sqrt(min_distance_sq);
    return select(d, -d, inside);
}

fn sd_uneven_capsule(p: vec2<f32>, r1: f32, r2: f32, h: f32) -> f32 {
    let b = (r1 - r2) / h;
    let a = sqrt(max(1.0 - b * b, 0.0));
    let k = -b * p.x + a * p.y;
    if k < 0.0 { return length(p) - r1; }
    if k > a * h { return length(p - vec2<f32>(0.0, h)) - r2; }
    return a * p.x + b * p.y - r1;
}

public fn sd_line2(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, radii: vec2<f32>) -> f32 {
    let ba = b - a;
    let h = length(ba);
    let pa = p - a;
    if h <= 1.0e-8 || abs(radii.x - radii.y) >= h {
        // The larger endpoint ball contains the entire tapered segment.
        let use_end = radii.y > radii.x;
        return length(p - select(a, b, use_end)) - max(radii.x, radii.y);
    }
    let along = dot(pa, ba) / h;
    let across = abs(pa.x * ba.y - pa.y * ba.x) / h;
    return sd_uneven_capsule(vec2<f32>(across, along), radii.x, radii.y, h);
}

public fn sd_arc2(p_in: vec2<f32>, radius: f32, angle: f32) -> f32 {
    let p = vec2<f32>(abs(p_in.x), p_in.y);
    if angle >= 6.283175 { return abs(length(p_in) - radius); }
    let sc = vec2<f32>(sin(angle * 0.5), cos(angle * 0.5));
    if sc.y * p.x > sc.x * p.y {
        return length(p - sc * radius);
    }
    return abs(length(p) - radius);
}

public fn sd_round_box3(p: vec3<f32>, half_size: vec3<f32>, radius: f32) -> f32 {
    let q = abs(p) - half_size + vec3<f32>(radius);
    return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0) - radius;
}

// Intersect the rounded sections perpendicular to each edge direction.
public fn sd_edge_round_box3(
    p: vec3<f32>, half_size: vec3<f32>, rx: vec4<f32>, ry: vec4<f32>, rz: vec4<f32>
) -> f32 {
    let dx = sd_rect2(p.yz, half_size.yz, rx);
    let dy = sd_rect2(p.zx, half_size.zx, ry);
    let dz = sd_rect2(p.xy, half_size.xy, rz);
    return max(sd_box(p, vec3<f32>(0.0), half_size), max(dx, max(dy, dz)));
}

public fn sd_capped_cone_z(p: vec3<f32>, r_bottom: f32, r_top: f32, half_height: f32) -> f32 {
    let q = vec2<f32>(length(p.xy), p.z);
    let bottom = vec2<f32>(r_bottom, -half_height);
    let top = vec2<f32>(r_top, half_height);
    let side = top - bottom;
    let ca = vec2<f32>(q.x - min(q.x, select(r_top, r_bottom, q.y < 0.0)), abs(q.y) - half_height);
    let t = clamp(dot(q - bottom, side) / max(dot(side, side), 1.0e-20), 0.0, 1.0);
    let cb = q - (bottom + side * t);
    let sign_value = select(1.0, -1.0, cb.x < 0.0 && ca.y < 0.0);
    return sign_value * sqrt(min(dot(ca, ca), dot(cb, cb)));
}

public fn sd_torus_arc_z(p: vec3<f32>, radius: f32, angle: f32) -> f32 {
    let d = sd_arc2(p.xy, radius, angle);
    return length(vec2<f32>(d, p.z));
}

struct TorusKnotCurve {
    point: vec3<f32>,
    velocity: vec3<f32>,
    acceleration: vec3<f32>,
}

fn torus_knot_position(t: f32, major: f32, minor: f32, winding: vec2<i32>) -> vec3<f32> {
    let meridian = f32(winding.y) * t;
    let azimuth = f32(winding.x) * t;
    let radius = major + minor * cos(meridian);
    return vec3<f32>(
        radius * cos(azimuth),
        radius * sin(azimuth),
        minor * sin(meridian)
    );
}

fn torus_knot_curve(t: f32, major: f32, minor: f32, winding: vec2<i32>) -> TorusKnotCurve {
    let p = f32(winding.x);
    let q = f32(winding.y);
    let cq = cos(q * t);
    let sq = sin(q * t);
    let radius = major + minor * cq;
    let radius_velocity = -minor * q * sq;
    let radius_acceleration = -minor * q * q * cq;
    let azimuth = p * t;
    let ca = cos(azimuth);
    let sa = sin(azimuth);

    return TorusKnotCurve(
        vec3<f32>(radius * ca, radius * sa, minor * sq),
        vec3<f32>(
            radius_velocity * ca - radius * p * sa,
            radius_velocity * sa + radius * p * ca,
            minor * q * cq
        ),
        vec3<f32>(
            radius_acceleration * ca - 2.0 * radius_velocity * p * sa - radius * p * p * ca,
            radius_acceleration * sa + 2.0 * radius_velocity * p * ca - radius * p * p * sa,
            -minor * q * q * sq
        )
    );
}

fn torus_knot_seed_distance(probe: vec3<f32>, initial_t: f32, major: f32, minor: f32, winding: vec2<i32>) -> f32 {
    var t = initial_t;
    let max_step = 3.141592653589793 / f32(max(winding.x, winding.y));
    for (var step = 0; step < 3; step += 1) {
        let curve = torus_knot_curve(t, major, minor, winding);
        let offset = probe - curve.point;
        let gradient = -2.0 * dot(offset, curve.velocity);
        let curvature = 2.0 * (dot(curve.velocity, curve.velocity) - dot(offset, curve.acceleration));
        if abs(curvature) < 1.0e-6 { break; }
        t -= clamp(gradient / curvature, -max_step, max_step);
    }
    return length(probe - torus_knot_position(t, major, minor, winding));
}

// Finds the closest point on the periodic centerline using azimuthal and
// meridional projections as Newton seeds. Coordinates use +Z as the up axis.
public fn sd_torus_knot(p: vec3<f32>, major: f32, minor: f32, winding: vec2<i32>) -> f32 {
    let radial = length(p.xy);
    let azimuth = atan2(p.y, p.x);
    let meridian = atan2(p.z, radial - major);
    let tau = 6.283185307179586;
    // Azimuthal projection is degenerate for p=1 at low meridional winding.
    let fallback_seeds = select(0, max(45 / winding.y, 1), winding.x <= 1);
    let candidate_count = winding.x + winding.y + fallback_seeds;

    // For a very small seed set, refinement is cheaper than sorting candidates.
    if candidate_count <= 5 {
        var best = 1.0e20;
        for (var i = 0; i < candidate_count; i += 1) {
            var t = 0.0;
            if i < winding.x {
                t = (azimuth + tau * f32(i)) / f32(winding.x);
            } else if i < winding.x + winding.y {
                let j = i - winding.x;
                t = (meridian + tau * f32(j)) / f32(winding.y);
            } else {
                let j = i - winding.x - winding.y;
                t = tau * f32(j) / f32(fallback_seeds);
            }
            best = min(best, torus_knot_seed_distance(p, t, major, minor, winding));
        }
        return best;
    }

    // Score every projection seed cheaply, then run Newton refinement only
    // from the four closest candidates instead of refining every seed.
    var closest_t: array<f32, 4>;
    var closest_distance: array<f32, 4>;
    for (var i = 0; i < 4; i += 1) {
        closest_t[i] = 0.0;
        closest_distance[i] = 1.0e20;
    }
    for (var i = 0; i < candidate_count; i += 1) {
        var t = 0.0;
        if i < winding.x {
            t = (azimuth + tau * f32(i)) / f32(winding.x);
        } else if i < winding.x + winding.y {
            let j = i - winding.x;
            t = (meridian + tau * f32(j)) / f32(winding.y);
        } else {
            let j = i - winding.x - winding.y;
            t = tau * f32(j) / f32(fallback_seeds);
        }
        let d = length(p - torus_knot_position(t, major, minor, winding));
        if d < closest_distance[0] {
            closest_t[3] = closest_t[2];
            closest_distance[3] = closest_distance[2];
            closest_t[2] = closest_t[1];
            closest_distance[2] = closest_distance[1];
            closest_t[1] = closest_t[0];
            closest_distance[1] = closest_distance[0];
            closest_t[0] = t;
            closest_distance[0] = d;
        } else if d < closest_distance[1] {
            closest_t[3] = closest_t[2];
            closest_distance[3] = closest_distance[2];
            closest_t[2] = closest_t[1];
            closest_distance[2] = closest_distance[1];
            closest_t[1] = t;
            closest_distance[1] = d;
        } else if d < closest_distance[2] {
            closest_t[3] = closest_t[2];
            closest_distance[3] = closest_distance[2];
            closest_t[2] = t;
            closest_distance[2] = d;
        } else if d < closest_distance[3] {
            closest_t[3] = t;
            closest_distance[3] = d;
        }
    }

    var best = 1.0e20;
    for (var i = 0; i < 4; i += 1) {
        best = min(best, torus_knot_seed_distance(p, closest_t[i], major, minor, winding));
    }
    return best;
}

public fn sd_line3(p: vec3<f32>, a: vec3<f32>, b: vec3<f32>, radii: vec2<f32>) -> f32 {
    let ba = b - a;
    let h = length(ba);
    let pa = p - a;
    if h <= 1.0e-8 || abs(radii.x - radii.y) >= h {
        let use_end = radii.y > radii.x;
        return length(p - select(a, b, use_end)) - max(radii.x, radii.y);
    }
    let along = dot(pa, ba) / h;
    let across = sqrt(max(dot(pa, pa) - along * along, 0.0));
    return sd_uneven_capsule(vec2<f32>(across, along), radii.x, radii.y, h);
}

public fn sd_extrude2(distance: f32, z: f32, half_depth: f32) -> f32 {
    let q = vec2<f32>(distance, abs(z) - half_depth);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
}

public fn rotate_xyz_inverse(p: vec3<f32>, degrees: vec3<f32>) -> vec3<f32> {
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

public fn bend_point(p: vec3<f32>, amount: vec3<f32>) -> vec3<f32> {
    var q = p;
    var angle = amount.x * q.y;
    var c = cos(angle);
    var s = sin(angle);
    q = vec3<f32>(q.x, c * q.y + s * q.z, -s * q.y + c * q.z);
    angle = amount.y * q.x;
    c = cos(angle);
    s = sin(angle);
    q = vec3<f32>(c * q.x + s * q.z, q.y, -s * q.x + c * q.z);
    angle = amount.z * q.x;
    c = cos(angle);
    s = sin(angle);
    return vec3<f32>(c * q.x + s * q.y, -s * q.x + c * q.y, q.z);
}

public fn bend_point2(p: vec2<f32>, amount: vec2<f32>) -> vec2<f32> {
    let angle = dot(amount, p);
    let c = cos(angle);
    let s = sin(angle);
    return vec2<f32>(c * p.x + s * p.y, -s * p.x + c * p.y);
}
