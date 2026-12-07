use crate::Camera;

pub(crate) fn create_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layout: &wgpu::PipelineLayout,
    source: &str,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("SDF scene shader"),
        source: wgpu::ShaderSource::Wgsl(source.to_owned().into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("SDF fullscreen pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn camera_bytes(
    width: u32,
    height: u32,
    camera: Camera,
    show_guides: bool,
    animation_time: f32,
    background_color: egui::Color32,
) -> [u8; 96] {
    // The WGSL uniform is six vec4<f32> values, serialized explicitly.
    let safe_height = height.max(1) as f32;
    let focal_scale = 1.0 / (camera.fov_degrees.to_radians() * 0.5).tan();
    let view_scale = if camera.orthographic {
        camera.ortho_half_height
    } else {
        camera.distance
    };
    let world_per_pixel = if camera.orthographic {
        2.0 * view_scale / safe_height
    } else {
        2.0 * view_scale / (focal_scale * safe_height)
    };
    let target_spacing = (world_per_pixel * 64.0).max(0.01);
    let (grid_spacing, next_grid_spacing, grid_blend) = grid_scale_pair(target_spacing);
    let (label_spacing, next_label_spacing, label_blend) = label_scale_pair(target_spacing);
    let grid_fog_range = (view_scale * 2.5).max(grid_spacing * 8.0);
    let values = [
        width as f32,
        height as f32,
        camera.yaw,
        camera.pitch,
        camera.distance,
        focal_scale,
        if camera.orthographic { 1.0 } else { 0.0 },
        camera.morph,
        grid_spacing,
        grid_fog_range,
        label_spacing,
        grid_blend,
        label_blend,
        next_grid_spacing,
        next_label_spacing,
        if show_guides { 1.0 } else { 0.0 },
        camera.target[0],
        camera.target[1],
        camera.target[2],
        camera.ortho_half_height,
        animation_time,
        srgb_to_linear(background_color.r()),
        srgb_to_linear(background_color.g()),
        srgb_to_linear(background_color.b()),
    ];
    let mut bytes = [0; 96];
    for (i, value) in values.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_ne_bytes());
    }
    bytes
}

fn srgb_to_linear(channel: u8) -> f32 {
    let value = f32::from(channel) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn grid_scale_pair(target_spacing: f32) -> (f32, f32, f32) {
    let safe_target = target_spacing.max(0.01);
    let decade = 10.0_f32.powf(safe_target.log10().floor());
    let ratio = safe_target / decade;
    (decade, decade * 10.0, smoothstep(1.4, 4.0, ratio))
}

fn label_scale_pair(target_spacing: f32) -> (f32, f32, f32) {
    let safe_target = target_spacing.max(0.01);
    let decade = 10.0_f32.powf(safe_target.log10().floor());
    let ratio = safe_target / decade;
    if ratio < 2.0 {
        (decade, decade * 2.0, smoothstep(1.2, 1.8, ratio))
    } else {
        (decade * 2.0, decade * 10.0, smoothstep(2.6, 4.0, ratio))
    }
}

fn smoothstep(start: f32, end: f32, value: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn fit_distance_for_cube(
    camera: Camera,
    viewport_width: u32,
    viewport_height: u32,
    side_mm: f32,
    fill: f32,
) -> f32 {
    let (right, up) = camera.screen_axes();
    let projected_extent = |axis: [f32; 3]| side_mm * axis.into_iter().map(f32::abs).sum::<f32>();
    let focal_scale = 1.0 / (camera.fov_degrees.to_radians() * 0.5).tan();
    let aspect = viewport_width as f32 / viewport_height.max(1) as f32;
    let vertical_distance = projected_extent(up) * focal_scale / (2.0 * fill);
    let horizontal_distance = projected_extent(right) * focal_scale / (2.0 * aspect * fill);
    vertical_distance.max(horizontal_distance)
}
