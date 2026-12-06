//! CPU implementations of the primitive maps mirrored in `shaders/sdf_utils.wesl`.

pub(crate) fn sphere3(p: [f32; 3], radius: f32) -> f32 {
    length3(p) - radius
}

pub(crate) fn box3(p: [f32; 3], half_size: [f32; 3]) -> f32 {
    let q = [
        p[0].abs() - half_size[0],
        p[1].abs() - half_size[1],
        p[2].abs() - half_size[2],
    ];
    length3([q[0].max(0.0), q[1].max(0.0), q[2].max(0.0)]) + q[0].max(q[1]).max(q[2]).min(0.0)
}

pub(crate) fn cylinder_z(p: [f32; 3], radius: f32, half_height: f32) -> f32 {
    let d = [length2([p[0], p[1]]) - radius, p[2].abs() - half_height];
    length2([d[0].max(0.0), d[1].max(0.0)]) + d[0].max(d[1]).min(0.0)
}

pub(crate) fn circle2(p: [f32; 2], radius: f32) -> f32 {
    length2(p) - radius
}

pub(crate) fn rect2(p: [f32; 2], half_size: [f32; 2], radii: [f32; 4]) -> f32 {
    let radius = if p[0] > 0.0 {
        if p[1] > 0.0 { radii[1] } else { radii[2] }
    } else if p[1] > 0.0 {
        radii[0]
    } else {
        radii[3]
    };
    let q = [
        p[0].abs() - half_size[0] + radius,
        p[1].abs() - half_size[1] + radius,
    ];
    q[0].max(q[1]).min(0.0) + length2([q[0].max(0.0), q[1].max(0.0)]) - radius
}

pub(crate) fn pie2(p: [f32; 2], radius: f32, angle: f32) -> f32 {
    if angle >= std::f32::consts::TAU - 1.0e-5 {
        return length2(p) - radius;
    }
    let p = [p[0].abs(), p[1]];
    let (s, c) = (angle * 0.5).sin_cos();
    let radial = length2(p) - radius;
    let projection = (p[0] * s + p[1] * c).clamp(0.0, radius);
    let q = [p[0] - s * projection, p[1] - c * projection];
    let side = c * p[0] - s * p[1];
    radial.max(length2(q) * sign_nonzero(side))
}

pub(crate) fn polygon2(p: [f32; 2], points: &[[f32; 2]]) -> f32 {
    if points.len() < 3 {
        return f32::INFINITY;
    }
    let mut min_distance_sq = f32::INFINITY;
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let a = points[j];
        let b = points[i];
        let edge = [b[0] - a[0], b[1] - a[1]];
        let rel = [p[0] - a[0], p[1] - a[1]];
        let denom = dot2(edge, edge).max(1.0e-20);
        let t = (dot2(rel, edge) / denom).clamp(0.0, 1.0);
        let nearest = [rel[0] - edge[0] * t, rel[1] - edge[1] * t];
        min_distance_sq = min_distance_sq.min(dot2(nearest, nearest));
        let crosses = (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
        inside ^= crosses;
        j = i;
    }
    let d = min_distance_sq.sqrt();
    if inside { -d } else { d }
}

pub(crate) fn line2(p: [f32; 2], a: [f32; 2], b: [f32; 2], radii: [f32; 2]) -> f32 {
    let ba = [b[0] - a[0], b[1] - a[1]];
    let h = length2(ba);
    let pa = [p[0] - a[0], p[1] - a[1]];
    if h <= 1.0e-8 || (radii[0] - radii[1]).abs() >= h {
        return segment_fallback2(pa, ba, h, radii);
    }
    let along = (pa[0] * ba[0] + pa[1] * ba[1]) / h;
    let across = (pa[0] * ba[1] - pa[1] * ba[0]).abs() / h;
    uneven_capsule([across, along], radii[0], radii[1], h)
}

pub(crate) fn arc2(p: [f32; 2], radius: f32, angle: f32) -> f32 {
    if angle >= std::f32::consts::TAU - 1.0e-5 {
        return (length2(p) - radius).abs();
    }
    let p = [p[0].abs(), p[1]];
    let (s, c) = (angle * 0.5).sin_cos();
    if c * p[0] > s * p[1] {
        length2([p[0] - s * radius, p[1] - c * radius])
    } else {
        (length2(p) - radius).abs()
    }
}

pub(crate) fn rounded_box3(p: [f32; 3], half_size: [f32; 3], radius: f32) -> f32 {
    let q = [
        p[0].abs() - half_size[0] + radius,
        p[1].abs() - half_size[1] + radius,
        p[2].abs() - half_size[2] + radius,
    ];
    length3([q[0].max(0.0), q[1].max(0.0), q[2].max(0.0)]) + q[0].max(q[1]).max(q[2]).min(0.0)
        - radius
}

pub(crate) fn rounded_cylinder_z(p: [f32; 3], radius: f32, half_height: f32, rounding: f32) -> f32 {
    let q = [
        length2([p[0], p[1]]) - radius + rounding,
        p[2].abs() - half_height + rounding,
    ];
    q[0].max(q[1]).min(0.0) + length2([q[0].max(0.0), q[1].max(0.0)]) - rounding
}

pub(crate) fn capped_cone_z(p: [f32; 3], r_bottom: f32, r_top: f32, half_height: f32) -> f32 {
    let q = [length2([p[0], p[1]]), p[2]];
    let k1 = [r_top, half_height];
    let k2 = [r_bottom - r_top, 2.0 * half_height];
    let ca = [
        q[0] - q[0].min(if q[1] < 0.0 { r_bottom } else { r_top }),
        q[1].abs() - half_height,
    ];
    let k1_minus_q = [k1[0] - q[0], k1[1] - q[1]];
    let t = (dot2(k1_minus_q, k2) / dot2(k2, k2).max(1.0e-20)).clamp(0.0, 1.0);
    let cb = [q[0] - k1[0] + k2[0] * t, q[1] - k1[1] + k2[1] * t];
    let sign = if cb[0] < 0.0 && ca[1] < 0.0 {
        -1.0
    } else {
        1.0
    };
    sign * dot2(ca, ca).min(dot2(cb, cb)).sqrt()
}

pub(crate) fn torus_arc_z(p: [f32; 3], radius: f32, angle: f32) -> f32 {
    let arc = arc2([p[0], p[1]], radius, angle);
    (arc * arc + p[2] * p[2]).sqrt()
}

pub(crate) fn torus_knot(p: [f32; 3], major: f32, minor: f32, winding: [i32; 2]) -> f32 {
    let steps = (32 * winding[0].max(winding[1])).clamp(128, 1024);
    let inv_steps = 1.0 / steps as f32;
    let (sin_p, cos_p) = (std::f32::consts::TAU * winding[0] as f32 * inv_steps).sin_cos();
    let (sin_q, cos_q) = (std::f32::consts::TAU * winding[1] as f32 * inv_steps).sin_cos();
    let (mut cp, mut sp, mut cq, mut sq) = (1.0, 0.0, 1.0, 0.0);
    let mut previous = [major + minor, 0.0, 0.0];
    let mut min_distance_sq = f32::INFINITY;

    for _ in 0..steps {
        let next_cp = cp * cos_p - sp * sin_p;
        let next_sp = sp * cos_p + cp * sin_p;
        let next_cq = cq * cos_q - sq * sin_q;
        let next_sq = sq * cos_q + cq * sin_q;
        let radius = major + minor * next_cq;
        let next = [radius * next_cp, radius * next_sp, minor * next_sq];
        min_distance_sq = min_distance_sq.min(point_segment_distance_sq(p, previous, next));
        previous = next;
        (cp, sp, cq, sq) = (next_cp, next_sp, next_cq, next_sq);
    }

    min_distance_sq.sqrt()
}

fn point_segment_distance_sq(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ba = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let pa = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let denominator = dot3(ba, ba).max(1.0e-20);
    let t = (dot3(pa, ba) / denominator).clamp(0.0, 1.0);
    let delta = [pa[0] - ba[0] * t, pa[1] - ba[1] * t, pa[2] - ba[2] * t];
    dot3(delta, delta)
}

pub(crate) fn line3(p: [f32; 3], a: [f32; 3], b: [f32; 3], radii: [f32; 2]) -> f32 {
    let ba = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let h = length3(ba);
    let pa = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    if h <= 1.0e-8 || (radii[0] - radii[1]).abs() >= h {
        let t = (dot3(pa, ba) / dot3(ba, ba).max(1.0e-20)).clamp(0.0, 1.0);
        let nearest = [pa[0] - ba[0] * t, pa[1] - ba[1] * t, pa[2] - ba[2] * t];
        return length3(nearest) - (radii[0] + (radii[1] - radii[0]) * t);
    }
    let along = dot3(pa, ba) / h;
    let radial_sq = (dot3(pa, pa) - along * along).max(0.0);
    uneven_capsule([radial_sq.sqrt(), along], radii[0], radii[1], h)
}

pub(crate) fn extrude2(distance: f32, z: f32, half_depth: f32) -> f32 {
    let q = [distance, z.abs() - half_depth];
    length2([q[0].max(0.0), q[1].max(0.0)]) + q[0].max(q[1]).min(0.0)
}

fn uneven_capsule(p: [f32; 2], r1: f32, r2: f32, h: f32) -> f32 {
    let b = (r1 - r2) / h;
    let a = (1.0 - b * b).max(0.0).sqrt();
    let k = -b * p[0] + a * p[1];
    if k < 0.0 {
        length2(p) - r1
    } else if k > a * h {
        length2([p[0], p[1] - h]) - r2
    } else {
        a * p[0] + b * p[1] - r1
    }
}

fn segment_fallback2(pa: [f32; 2], ba: [f32; 2], h: f32, radii: [f32; 2]) -> f32 {
    let t = if h > 1.0e-8 {
        ((pa[0] * ba[0] + pa[1] * ba[1]) / (h * h)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = [pa[0] - ba[0] * t, pa[1] - ba[1] * t];
    length2(q) - (radii[0] + (radii[1] - radii[0]) * t)
}

fn sign_nonzero(x: f32) -> f32 {
    if x < 0.0 { -1.0 } else { 1.0 }
}
fn dot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn length2(v: [f32; 2]) -> f32 {
    dot2(v, v).sqrt()
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn length3(v: [f32; 3]) -> f32 {
    dot3(v, v).sqrt()
}
