use crate::Camera;

pub(crate) struct SceneFrameTargets {
    textures: [wgpu::Texture; 2],
    views: [wgpu::TextureView; 2],
    scene_bind_group: wgpu::BindGroup,
    present_bind_group: wgpu::BindGroup,
    present_uniform: wgpu::Buffer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SceneTarget {
    FullResolution,
    Preview,
}

impl SceneFrameTargets {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        full_width: u32,
        full_height: u32,
        preview_width: u32,
        preview_height: u32,
        format: wgpu::TextureFormat,
        scene_layout: &wgpu::BindGroupLayout,
        present_layout: &wgpu::BindGroupLayout,
        resolution: &wgpu::Buffer,
        glyph_view: &wgpu::TextureView,
        glyph_sampler: &wgpu::Sampler,
    ) -> Self {
        let make_texture = |label: &'static str, width: u32, height: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let textures = [
            make_texture("full-resolution SDF frame A", full_width, full_height),
            make_texture("preview SDF frame B", preview_width, preview_height),
        ];
        let views = [
            textures[0].create_view(&Default::default()),
            textures[1].create_view(&Default::default()),
        ];
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("SDF presentation sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("SDF scene bindings"),
            layout: scene_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: resolution.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(glyph_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(glyph_sampler),
                },
            ],
        });
        let present_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("SDF frame presentation blend"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let present_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("SDF preview and full-resolution presentation binding"),
            layout: present_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: present_uniform.as_entire_binding(),
                },
            ],
        });

        // Start both render targets with a defined image before either is rendered.
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("initialize SDF render targets"),
        });
        for view in &views {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear SDF render target"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        queue.submit([encoder.finish()]);

        Self {
            textures,
            views,
            scene_bind_group,
            present_bind_group,
            present_uniform,
        }
    }

    pub(crate) fn view(&self, target: SceneTarget) -> &wgpu::TextureView {
        &self.views[Self::index(target)]
    }

    pub(crate) fn bind_group(&self) -> &wgpu::BindGroup {
        &self.scene_bind_group
    }

    pub(crate) fn present_bind_group(&self) -> &wgpu::BindGroup {
        &self.present_bind_group
    }

    pub(crate) fn texture(&self, target: SceneTarget) -> &wgpu::Texture {
        &self.textures[Self::index(target)]
    }

    pub(crate) fn set_full_resolution_blend(&self, queue: &wgpu::Queue, blend: f32) {
        let mut bytes = [0; 16];
        bytes[..4].copy_from_slice(&blend.clamp(0.0, 1.0).to_ne_bytes());
        queue.write_buffer(&self.present_uniform, 0, &bytes);
    }

    fn index(target: SceneTarget) -> usize {
        match target {
            SceneTarget::FullResolution => 0,
            SceneTarget::Preview => 1,
        }
    }
}

pub(crate) fn create_present_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("scene presentation layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("scene presentation pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("scene presentation shader"),
        source: wgpu::ShaderSource::Wgsl(
            r#"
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
    let preview = textureSample(preview_image, source_sampler, input.uv);
    let full_resolution = textureSample(full_resolution_image, source_sampler, input.uv);
    return mix(preview, full_resolution, presentation.x);
}
"#
            .into(),
        ),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("scene presentation pipeline"),
        layout: Some(&pipeline_layout),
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
    });
    (layout, pipeline)
}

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
    reference_width: u32,
    reference_height: u32,
    camera: Camera,
    show_guides: bool,
    animation_time: f32,
    background_color: egui::Color32,
) -> [u8; 112] {
    // The WGSL uniform is seven vec4<f32> values, serialized explicitly.
    let safe_reference_height = reference_height.max(1) as f32;
    let focal_scale = 1.0 / (camera.fov_degrees.to_radians() * 0.5).tan();
    let view_scale = if camera.orthographic {
        camera.ortho_half_height
    } else {
        camera.distance
    };
    let world_per_pixel = if camera.orthographic {
        2.0 * view_scale / safe_reference_height
    } else {
        2.0 * view_scale / (focal_scale * safe_reference_height)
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
        reference_width as f32,
        safe_reference_height,
        0.0,
        0.0,
    ];
    let mut bytes = [0; 112];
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
