@group(0) @binding(0) var full_resolution_image: texture_2d<f32>;
@group(0) @binding(1) var preview_image: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;
@group(0) @binding(3) var<uniform> presentation: vec4<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    var output: VertexOutput;
    output.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    output.uv = vec2<f32>(x, y);
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let blend = presentation.x;
    if blend >= 1.0 {
        return textureSampleLevel(full_resolution_image, source_sampler, input.uv, 0.0);
    }

    let size = textureDimensions(preview_image);
    let texel = vec2<i32>(floor(input.uv * vec2<f32>(size)));
    let coord = clamp(texel, vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
    let preview = textureLoad(preview_image, coord, 0);
    if blend <= 0.0 {
        return preview;
    }

    let full_resolution = textureSampleLevel(full_resolution_image, source_sampler, input.uv, 0.0);
    return mix(preview, full_resolution, blend);
}
