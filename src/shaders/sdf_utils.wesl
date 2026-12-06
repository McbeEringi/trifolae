public fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

public fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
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
