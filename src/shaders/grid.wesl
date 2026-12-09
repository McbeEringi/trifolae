import package::render_state::{viewport, glyph_atlas, glyph_sampler, camera_distance_fade};

fn viewport_pixel_ratio() -> f32 {
    return viewport.view.y / viewport.reference.y;
}

public fn z_axis_overlay(ray_origin: vec3<f32>, ray_dir: vec3<f32>, camera_position: vec3<f32>, fog_origin: vec3<f32>, fog_range: f32, half_height: f32, orthographic: bool, ray_limit: f32) -> vec4<f32> {
    let axis_denominator = dot(ray_dir.xy, ray_dir.xy);
    if axis_denominator < 1.0e-6 { return vec4<f32>(0.0); }
    let axis_t = -dot(ray_origin.xy, ray_dir.xy) / axis_denominator;
    if axis_t <= 0.0 { return vec4<f32>(0.0); }
    let axis_point = ray_origin + ray_dir * axis_t;
    let radial_distance = length(axis_point.xy);
    let perspective_pixel = 2.0 * axis_t / (viewport.camera.y * viewport.reference.y);
    let pixel_world = max(select(perspective_pixel, 2.0 * half_height / viewport.reference.y, orthographic), 0.0005);
    let coverage = 1.0 - smoothstep(pixel_world * 0.6, pixel_world * 1.4, radial_distance);
    if coverage <= 0.0 { return vec4<f32>(0.0); }
    let distance = length(axis_point - fog_origin);
    let fog = exp(-distance / fog_range);
    let distance_fade = camera_distance_fade(length(axis_point - camera_position), axis_t, ray_limit);
    return vec4<f32>(0.18, 0.4, 0.95, coverage * fog * distance_fade);
}

fn label_character(character: i32, value: i32, digit_count: i32, decimal_digits: i32) -> i32 {
    if value < 0 && character == 0 { return 10; }
    let index = character - i32(value < 0);
    if decimal_digits > 0 {
        let magnitude = abs(value);
        let integer = magnitude / 100;
        if index < digit_count {
            var divisor = 1;
            for (var i = 0; i < 9; i = i + 1) {
                if i < digit_count - index - 1 { divisor *= 10; }
            }
            return (integer / divisor) % 10;
        }
        if index == digit_count { return 11; }
        if decimal_digits == 1 { return (magnitude / 10) % 10; }
        if index == digit_count + 1 { return (magnitude / 10) % 10; }
        return magnitude % 10;
    }
    var divisor = 1;
    for (var i = 0; i < 4; i = i + 1) {
        if i < digit_count - index - 1 { divisor *= 10; }
    }
    return (abs(value) / divisor) % 10;
}

fn plane_number_ink(along: f32, across: f32, value: i32, glyph_height: f32, decimal_digits: i32) -> f32 {
    let magnitude = abs(value) / select(1, 100, decimal_digits > 0);
    var digits = 1;
    var divisor = 10;
    for (var i = 1; i < 10; i = i + 1) {
        if magnitude >= divisor {
            digits += 1;
            divisor *= 10;
        }
    }
    let character_count = digits + i32(value < 0) + decimal_digits + i32(decimal_digits > 0);
    let advance = glyph_height * (24.0 / 30.0);
    let local_x = along / advance - 1.0;
    let local_y = 0.5 - across / glyph_height;
    let character = i32(floor(local_x));
    if character < 0 || character >= character_count || local_y < 0.0 || local_y >= 1.0 {
        return 0.0;
    }
    let code = label_character(character, value, digits, decimal_digits);
    let glyph_uv = vec2<f32>(
        (f32(code) * 32.0 + 4.0 + fract(local_x) * 24.0) / 576.0,
        (4.0 + local_y * 30.0) / 40.0,
    );
    return textureSampleLevel(glyph_atlas, glyph_sampler, glyph_uv, 0.0).r;
}

fn label_at_spacing(ground: vec3<f32>, label_spacing: f32, glyph_height: f32) -> f32 {
    let x_coordinate = round(ground.x / label_spacing) * label_spacing;
    let y_coordinate = round(ground.y / label_spacing) * label_spacing;
    let fractional_scale = select(1.0, 100.0, label_spacing < 1.0);
    let x_value = i32(round(x_coordinate * fractional_scale));
    let y_value = i32(round(y_coordinate * fractional_scale));
    var x_decimal_digits = 0;
    var y_decimal_digits = 0;
    if label_spacing < 1.0 {
        if x_value % 100 != 0 { x_decimal_digits = 1; }
        if x_value % 10 != 0 { x_decimal_digits = 2; }
        if y_value % 100 != 0 { y_decimal_digits = 1; }
        if y_value % 10 != 0 { y_decimal_digits = 2; }
    }
    var ink = 0.0;
    if abs(x_coordinate) >= label_spacing * 0.5 {
        ink = max(ink, plane_number_ink(ground.y, -(ground.x - x_coordinate), x_value, glyph_height, x_decimal_digits));
    }
    if abs(y_coordinate) >= label_spacing * 0.5 {
        ink = max(ink, plane_number_ink(-ground.x, -(ground.y - y_coordinate), y_value, glyph_height, y_decimal_digits));
    }
    return ink;
}

fn coordinate_labels(ground: vec3<f32>, label_spacing: f32, next_spacing: f32, blend: f32, glyph_height: f32) -> f32 {
    let current = label_at_spacing(ground, label_spacing, glyph_height);
    let next = label_at_spacing(ground, next_spacing, glyph_height);
    return mix(current, next, blend);
}

fn grid_mask(ground: vec3<f32>, spacing: f32) -> f32 {
    let grid_position = ground.xy / spacing;
    let cell = abs(fract(grid_position - vec2<f32>(0.5)) - vec2<f32>(0.5));
    let grid_derivative = fwidth(grid_position) * viewport_pixel_ratio();
    let width = grid_derivative * 1.25;
    let line = 1.0 - min(min(smoothstep(0.0, width.x, cell.x), smoothstep(0.0, width.y, cell.y)), 1.0);
    let pixels_per_cell = 1.0 / max(max(grid_derivative.x, grid_derivative.y), 1.0e-5);
    return line * smoothstep(0.8, 2.0, pixels_per_cell);
}

public fn grid_layer(ground: vec3<f32>, distance: f32, orthographic: bool, half_height: f32) -> vec4<f32> {
    let spacing = viewport.visual.x;
    let grid = mix(grid_mask(ground, spacing), grid_mask(ground, viewport.scale.y), viewport.visual.w);
    let axis_pixel_ratio = viewport_pixel_ratio();
    let x_axis_px = abs(ground.y) / max(fwidth(ground.y) * axis_pixel_ratio, 1.0e-5);
    let y_axis_px = abs(ground.x) / max(fwidth(ground.x) * axis_pixel_ratio, 1.0e-5);
    let x_axis = 1.0 - smoothstep(0.8, 1.8, x_axis_px);
    let y_axis = 1.0 - smoothstep(0.8, 1.8, y_axis_px);
    let world_per_pixel = 2.0 * half_height / viewport.reference.y;
    let glyph_height = world_per_pixel * 14.0;
    let labels = coordinate_labels(ground, viewport.visual.z, viewport.scale.z, viewport.scale.x, glyph_height);

    let coarse_grid = smoothstep(1.0, 100.0, spacing);
    let grid_alpha = mix(0.15, 0.27, coarse_grid) * grid;
    let x_alpha = mix(0.48, 0.62, coarse_grid) * x_axis;
    let y_alpha = mix(0.48, 0.62, coarse_grid) * y_axis;
    var alpha = grid_alpha;
    var premultiplied = vec3<f32>(0.24, 0.27, 0.31) * grid_alpha;
    premultiplied = vec3<f32>(0.85, 0.2, 0.16) * x_alpha + premultiplied * (1.0 - x_alpha);
    alpha = x_alpha + alpha * (1.0 - x_alpha);
    premultiplied = vec3<f32>(0.18, 0.72, 0.3) * y_alpha + premultiplied * (1.0 - y_alpha);
    alpha = y_alpha + alpha * (1.0 - y_alpha);
    let label_alpha = labels * 0.92;
    premultiplied = vec3<f32>(0.76, 0.78, 0.82) * label_alpha + premultiplied * (1.0 - label_alpha);
    alpha = label_alpha + alpha * (1.0 - label_alpha);
    let fog_distance = select(distance, length(ground - viewport.focus_point.xyz), orthographic);
    let fade = exp(-fog_distance / viewport.visual.y);
    let fog_color = vec3<f32>(0.035, 0.045, 0.065);
    let line_color = premultiplied / max(alpha, 1.0e-5);
    let fogged_color = mix(line_color, fog_color, 1.0 - fade);
    return vec4<f32>(fogged_color, alpha * fade);
}


