import package::render::render_state::{viewport, glyph_atlas, glyph_sampler, fog_guide_color};

public struct GridAxes {
    right: vec3<f32>,
    up: vec3<f32>,
}

public fn grid_axes(plane: u32, orbit_direction: vec3<f32>) -> GridAxes {
    let x = vec3<f32>(1.0, 0.0, 0.0);
    let y = vec3<f32>(0.0, 1.0, 0.0);
    let z = vec3<f32>(0.0, 0.0, 1.0);
    if plane == 1u { return GridAxes(select(-y, y, orbit_direction.x >= 0.0), z); }
    if plane == 2u { return GridAxes(select(x, -x, orbit_direction.y >= 0.0), z); }
    return GridAxes(x, select(-y, y, orbit_direction.z >= 0.0));
}

fn label_character(character: i32, value: i32, digit_count: i32, decimal_digits: i32, value_scale: i32) -> i32 {
    if value < 0 && character == 0 { return 10; }
    let index = character - i32(value < 0);
    let magnitude = abs(value);
    let integer = magnitude / value_scale;
    if index < digit_count {
        var divisor = 1;
        for (var i = 0; i < 9; i = i + 1) {
            if i < digit_count - index - 1 { divisor *= 10; }
        }
        return (integer / divisor) % 10;
    }
    if decimal_digits == 0 { return 0; }
    if index == digit_count { return 11; }
    if decimal_digits == 1 { return (magnitude / 10) % 10; }
    if index == digit_count + 1 { return (magnitude / 10) % 10; }
    return magnitude % 10;
}

fn plane_number_ink(along: f32, across: f32, value: i32, glyph_height: f32, decimal_digits: i32, value_scale: i32) -> f32 {
    let magnitude = abs(value) / value_scale;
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
    let code = label_character(character, value, digits, decimal_digits, value_scale);
    let glyph_uv = vec2<f32>(
        (f32(code) * 32.0 + 4.0 + fract(local_x) * 24.0) / 576.0,
        (4.0 + local_y * 30.0) / 40.0,
    );
    return textureSampleLevel(glyph_atlas, glyph_sampler, glyph_uv, 0.0).r;
}

fn label_at_spacing(ground: vec2<f32>, label_spacing: f32, glyph_height: f32, coordinate_sign: vec2<f32>, has_z_labels: bool) -> f32 {
    let x_coordinate = round(ground.x / label_spacing) * label_spacing;
    let y_coordinate = round(ground.y / label_spacing) * label_spacing;
    let value_scale = select(1, 100, label_spacing < 1.0);
    let x_value = i32(round(x_coordinate * coordinate_sign.x * f32(value_scale)));
    let y_value = i32(round(y_coordinate * coordinate_sign.y * f32(value_scale)));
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
        ink = max(ink, plane_number_ink(ground.y, -(ground.x - x_coordinate), x_value, glyph_height, x_decimal_digits, value_scale));
    }
    if abs(y_coordinate) >= label_spacing * 0.5 {
        let along = select(-ground.x, ground.x, has_z_labels);
        let across = ground.y - y_coordinate;
        ink = max(ink, plane_number_ink(along, select(-across, across, has_z_labels), y_value, glyph_height, y_decimal_digits, value_scale));
    }
    return ink;
}

fn coordinate_labels(ground: vec2<f32>, label_spacing: f32, next_spacing: f32, blend: f32, glyph_height: f32, coordinate_sign: vec2<f32>, has_z_labels: bool) -> f32 {
    let current = label_at_spacing(ground, label_spacing, glyph_height, coordinate_sign, has_z_labels);
    let next = label_at_spacing(ground, next_spacing, glyph_height, coordinate_sign, has_z_labels);
    return mix(current, next, blend);
}

fn grid_mask(ground: vec2<f32>, footprint: vec2<f32>, spacing: f32) -> f32 {
    let grid_position = ground / spacing;
    let cell = abs(fract(grid_position - vec2<f32>(0.5)) - vec2<f32>(0.5));
    let grid_derivative = footprint / spacing;
    let width = grid_derivative * 1.25;
    let lines = 1.0 - smoothstep(vec2<f32>(0.0), width, cell);
    // The lines through the origin are drawn by the separate world axes.
    let grid_lines = select(vec2<f32>(0.0), lines, abs(grid_position) >= vec2<f32>(0.5));
    let pixels_per_cell = 1.0 / max(max(grid_derivative.x, grid_derivative.y), 1.0e-5);
    return max(grid_lines.x, grid_lines.y) * smoothstep(0.8, 2.0, pixels_per_cell);
}

public fn grid_coordinates(position: vec3<f32>, axes: GridAxes) -> vec2<f32> {
    return vec2<f32>(dot(position, axes.right), dot(position, axes.up));
}

public fn grid_layer(axes: GridAxes, position: vec3<f32>, ground: vec2<f32>, footprint: vec2<f32>, distance: f32, orthographic: bool, half_height: f32) -> vec4<f32> {
    let spacing = viewport.visual.x;
    let grid = mix(grid_mask(ground, footprint, spacing), grid_mask(ground, footprint, viewport.scale.y), viewport.visual.w);
    let world_per_pixel = 2.0 * half_height / viewport.reference.y;
    let glyph_height = world_per_pixel * 14.0;
    let coordinate_sign = grid_coordinates(vec3<f32>(1.0), axes);
    let labels = coordinate_labels(ground, viewport.visual.z, viewport.scale.z, viewport.scale.x, glyph_height, coordinate_sign, axes.up.z != 0.0);

    let coarse_grid = smoothstep(1.0, 100.0, spacing);
    let grid_alpha = mix(0.15, 0.27, coarse_grid) * grid;
    let label_alpha = labels * 0.92;
    let premultiplied = vec3<f32>(0.76, 0.78, 0.82) * label_alpha
        + vec3<f32>(0.24, 0.27, 0.31) * grid_alpha * (1.0 - label_alpha);
    let alpha = label_alpha + grid_alpha * (1.0 - label_alpha);
    let line_color = premultiplied / max(alpha, 1.0e-5);
    return fog_guide_color(line_color, alpha, position, distance, orthographic);
}
