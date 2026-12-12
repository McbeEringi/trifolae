import package::mesh::scene::scene_sdf;

struct EvalParams {
    count: u32,
    operation: u32,
    iterations: u32,
    step_limit: f32,
}

@group(0) @binding(0) var<storage, read> points: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> values: array<vec4<f32>>;
@group(0) @binding(2) var<uniform> params: EvalParams;

fn scene_gradient(point: vec3<f32>) -> vec3<f32> {
    let epsilon = 0.001;
    let gradient = vec3<f32>(
        scene_sdf(point + vec3<f32>(epsilon, 0.0, 0.0)) - scene_sdf(point - vec3<f32>(epsilon, 0.0, 0.0)),
        scene_sdf(point + vec3<f32>(0.0, epsilon, 0.0)) - scene_sdf(point - vec3<f32>(0.0, epsilon, 0.0)),
        scene_sdf(point + vec3<f32>(0.0, 0.0, epsilon)) - scene_sdf(point - vec3<f32>(0.0, 0.0, epsilon)),
    );
    return gradient / max(length(gradient), 1.0e-20);
}

@compute @workgroup_size(64)
fn eval_sdf(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let index = invocation.x;
    if index >= params.count { return; }

    if params.operation == 2u {
        let base = index * 2u;
        var lo = points[base].xyz;
        var hi = points[base + 1u].xyz;
        var distance_lo = points[base].w;
        for (var iteration = 0u; iteration < params.iterations; iteration += 1u) {
            let midpoint = (lo + hi) * 0.5;
            let distance_mid = scene_sdf(midpoint);
            if (distance_mid <= 0.0) == (distance_lo <= 0.0) {
                lo = midpoint;
                distance_lo = distance_mid;
            } else {
                hi = midpoint;
            }
        }
        let root = (lo + hi) * 0.5;
        values[base] = vec4<f32>(root, 0.0);
        values[base + 1u] = vec4<f32>(scene_gradient(root), 0.0);
        return;
    }

    if params.operation == 3u {
        let input_base = index * 3u;
        let output_base = index * 2u;
        var point = points[input_base].xyz;
        let lower = points[input_base + 1u].xyz;
        let upper = points[input_base + 2u].xyz;
        for (var iteration = 0u; iteration < params.iterations; iteration += 1u) {
            let distance = scene_sdf(point);
            if abs(distance) < 1.0e-6 { break; }
            let gradient = scene_gradient(point);
            let gradient_sq = dot(gradient, gradient);
            if gradient_sq < 1.0e-10 { break; }
            let step = clamp(distance / gradient_sq, -params.step_limit, params.step_limit);
            point = clamp(point - step * gradient, lower, upper);
        }
        values[output_base] = vec4<f32>(point, 0.0);
        values[output_base + 1u] = vec4<f32>(scene_gradient(point), 0.0);
        return;
    }

    let point = points[index].xyz;
    let distance = scene_sdf(point);
    if params.operation == 0u {
        values[index] = vec4<f32>(distance, 0.0, 0.0, 0.0);
        return;
    }
    values[index] = vec4<f32>(distance, scene_gradient(point));
}
