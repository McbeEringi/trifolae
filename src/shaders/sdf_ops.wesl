import package::sdf_utils::smooth_max;

public fn translate_point2(p: vec2<f32>, offset: vec2<f32>) -> vec2<f32> {
    return p - offset;
}

public fn translate_point3(p: vec3<f32>, offset: vec3<f32>) -> vec3<f32> {
    return p - offset;
}

public fn rotate_point2_inverse(p: vec2<f32>, radians: f32) -> vec2<f32> {
    let c = cos(radians);
    let s = sin(radians);
    return vec2<f32>(c * p.x + s * p.y, -s * p.x + c * p.y);
}

public fn scale_point2(p: vec2<f32>, factor: vec2<f32>) -> vec2<f32> {
    return p / factor;
}

public fn scale_point3(p: vec3<f32>, factor: vec3<f32>) -> vec3<f32> {
    return p / factor;
}

public fn matrix_point2(p: vec2<f32>, row0: vec3<f32>, row1: vec3<f32>) -> vec2<f32> {
    let v = vec3<f32>(p, 1.0);
    return vec2<f32>(dot(v, row0), dot(v, row1));
}

public fn matrix_point3(p: vec3<f32>, row0: vec4<f32>, row1: vec4<f32>, row2: vec4<f32>) -> vec3<f32> {
    let v = vec4<f32>(p, 1.0);
    return vec3<f32>(dot(v, row0), dot(v, row1), dot(v, row2));
}

public fn revolve_point(p: vec3<f32>, radial_offset: f32) -> vec2<f32> {
    return vec2<f32>(length(p.xy) - radial_offset, p.z);
}

public fn elongate_local2(p: vec2<f32>, half_length: vec2<f32>) -> vec2<f32> {
    return abs(p) - half_length;
}

public fn elongate_local3(p: vec3<f32>, half_length: vec3<f32>) -> vec3<f32> {
    return abs(p) - half_length;
}

public fn elongate_point2(p: vec2<f32>, local: vec2<f32>) -> vec2<f32> {
    return sign(p) * max(local, vec2<f32>(0.0));
}

public fn elongate_point3(p: vec3<f32>, local: vec3<f32>) -> vec3<f32> {
    return sign(p) * max(local, vec3<f32>(0.0));
}

public fn elongate_distance2(d: f32, local: vec2<f32>) -> f32 {
    return d + min(max(local.x, local.y), 0.0);
}

public fn elongate_distance3(d: f32, local: vec3<f32>) -> f32 {
    return d + min(max(local.x, max(local.y, local.z)), 0.0);
}

public fn scale_distance(d: f32, factor: f32) -> f32 {
    return factor * d;
}

public fn offset_distance(d: f32, amount: f32) -> f32 {
    return d - amount;
}

public fn shell_distance(d: f32, half_thickness: f32) -> f32 {
    return abs(d) - half_thickness;
}

public fn subtract_distance(a: f32, b: f32, k: f32) -> f32 {
    return smooth_max(a, -b, k);
}

public fn union_material_weight(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return select(0.0, 1.0, b < a);
    }
    return clamp(0.5 + 0.5 * (a - b) / k, 0.0, 1.0);
}

public fn intersection_material_weight(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return select(0.0, 1.0, b > a);
    }
    return clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
}

public struct SceneMaterial {
    rgba: vec4<f32>,
    ior: f32,
}

public fn set_material_color(material: vec4<f32>, color: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(color, material.a);
}

public fn set_material_opacity(material: vec4<f32>, opacity: f32) -> vec4<f32> {
    return vec4<f32>(material.rgb, opacity);
}
