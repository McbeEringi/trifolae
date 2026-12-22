use crate::camera::Camera;

#[cfg(target_arch = "wasm32")]
mod web_scene;
#[cfg(target_arch = "wasm32")]
pub(crate) use web_scene::{ScenePipeline, ScenePipelineContext};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type ScenePipeline = wgpu::RenderPipeline;

pub(crate) struct SceneFrameTargets {
    _textures: [wgpu::Texture; 2],
    views: [wgpu::TextureView; 2],
    #[cfg(not(target_arch = "wasm32"))]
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
        #[cfg(not(target_arch = "wasm32"))] scene_layout: &wgpu::BindGroupLayout,
        present_layout: &wgpu::BindGroupLayout,
        #[cfg(not(target_arch = "wasm32"))] resolution: &wgpu::Buffer,
        #[cfg(not(target_arch = "wasm32"))] glyph_view: &wgpu::TextureView,
        #[cfg(not(target_arch = "wasm32"))] glyph_sampler: &wgpu::Sampler,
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
        #[cfg(not(target_arch = "wasm32"))]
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
            _textures: textures,
            views,
            #[cfg(not(target_arch = "wasm32"))]
            scene_bind_group,
            present_bind_group,
            present_uniform,
        }
    }

    pub(crate) fn view(&self, target: SceneTarget) -> &wgpu::TextureView {
        &self.views[Self::index(target)]
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn bind_group(&self) -> &wgpu::BindGroup {
        &self.scene_bind_group
    }

    pub(crate) fn present_bind_group(&self) -> &wgpu::BindGroup {
        &self.present_bind_group
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn texture(&self, target: SceneTarget) -> &wgpu::Texture {
        &self._textures[Self::index(target)]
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
    let shader_source = crate::shader::presentation().expect("compile WESL presentation shader");
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("scene presentation shader"),
        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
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

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn create_checked_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layout: &wgpu::PipelineLayout,
    source: &str,
) -> Result<wgpu::RenderPipeline, wgpu::Error> {
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipeline = create_pipeline(device, format, layout, source);
    for error in [validation.pop(), internal.pop(), memory.pop()] {
        if let Some(error) = pollster::block_on(error) {
            return Err(error);
        }
    }
    Ok(pipeline)
}

// Nine vec4<f32> values, serialized in the same order as the WGSL uniform.
pub(crate) const CAMERA_UNIFORM_SIZE: usize = 144;

pub(crate) fn camera_bytes(
    width: u32,
    height: u32,
    reference_width: u32,
    reference_height: u32,
    camera: Camera,
    scene_bounds: ([f32; 3], [f32; 3]),
    grid_opacity: [f32; 3],
    show_guides: bool,
    focus_blur: f32,
    animation_time: f32,
    background_color: [u8; 3],
) -> [u8; CAMERA_UNIFORM_SIZE] {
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
    let [start_depth, primary_limit, secondary_limit] = if camera.orthographic {
        camera.orthographic_depth(scene_bounds)
    } else {
        [0.0; 3]
    };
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
        srgb_to_linear(background_color[0]),
        srgb_to_linear(background_color[1]),
        srgb_to_linear(background_color[2]),
        reference_width as f32,
        safe_reference_height,
        focus_blur,
        0.0,
        start_depth,
        primary_limit,
        secondary_limit,
        0.0,
        grid_opacity[0],
        grid_opacity[1],
        grid_opacity[2],
        0.0,
    ];
    let mut bytes = [0; CAMERA_UNIFORM_SIZE];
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
