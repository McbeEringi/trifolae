mod mesh;
mod rhai_scene;
mod sexpr;

use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

#[cfg(target_os = "linux")]
use std::process::Command;

use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

const MIN_CAMERA_DISTANCE: f32 = 0.5;
const MAX_CAMERA_DISTANCE: f32 = 5000.0;
const MAX_CAMERA_PITCH: f32 = std::f32::consts::FRAC_PI_2;
const REFERENCE_CUBE_SIZE_MM: f32 = 50.0;
const GLYPH_ATLAS_WIDTH: u32 = 512;
const GLYPH_CELL_WIDTH: u32 = 32;
const GLYPH_CELL_HEIGHT: u32 = 40;
const GLYPH_FONT_SIZE: f32 = 28.0;

struct State {
    // Drop UI/clipboard handles first, then GPU resources, and keep the window alive
    // until after the surface has been released.
    egui_winit: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    egui_ctx: egui::Context,
    pipeline: wgpu::RenderPipeline,
    pipeline_layout: wgpu::PipelineLayout,
    bind_group: wgpu::BindGroup,
    resolution: wgpu::Buffer,
    surface: wgpu::Surface<'static>,
    queue: wgpu::Queue,
    device: wgpu::Device,
    config: wgpu::SurfaceConfiguration,
    logs: VecDeque<String>,
    scene_view_height: u32,
    scene_path: PathBuf,
    last_input_source: String,
    last_source: String,
    current_functions: String,
    morph_started: Instant,
    morph_duration: Duration,
    last_modified: Option<SystemTime>,
    last_reload_check: Instant,
    camera: Camera,
    reset_camera: Camera,
    show_guides: bool,
    dragging: bool,
    panning: bool,
    last_cursor: Option<(f64, f64)>,
    last_cursor_at: Option<Instant>,
    orbit_velocity: [f32; 2],
    last_orbit_input: Option<Instant>,
    orbit_input_distance: f32,
    zoom_velocity: f32,
    last_zoom_input: Option<Instant>,
    last_frame: Instant,
    wgpu_frames: u32,
    fps_updated_at: Instant,
    next_fps_update_at: Instant,
    fps: f32,
    fps_limit: u32,
    next_frame_at: Instant,
    fps_refresh_only: bool,
    redraw_requested: bool,
    animation_active: bool,
    animation_started: Instant,
    window: Arc<Window>,
}

#[derive(Clone, Copy)]
struct Camera {
    target: [f32; 3],
    yaw: f32,
    pitch: f32,
    distance: f32,
    ortho_half_height: f32,
    fov_degrees: f32,
    orthographic: bool,
    morph: f32,
}

#[derive(Clone, Copy)]
enum CameraView {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}

#[derive(Default)]
struct PanelActions {
    reset_camera: bool,
    fps_limit: Option<u32>,
    fov_degrees: Option<f32>,
    orthographic: Option<bool>,
    show_guides: Option<bool>,
    camera_view: Option<CameraView>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: [0.0; 3],
            yaw: 0.0,
            pitch: 0.25,
            distance: 80.0,
            ortho_half_height: 40.0,
            fov_degrees: 55.0,
            orthographic: false,
            morph: 1.0,
        }
    }
}

impl State {
    async fn new(window: Arc<Window>) -> Self {
        let size = window.inner_size();
        let scene_path = active_scene_path();
        let source = fs::read_to_string(&scene_path).expect("read scene source");
        let compiled_source = compile_scene_source(&scene_path, &source).expect("compile scene");
        let scene = sexpr::parse(&compiled_source).expect("parse scene");
        let scene_function = scene.wgsl();
        let (scene_min, scene_max) = scene.bounds();
        let scene_frame_size = (0..3)
            .map(|axis| scene_max[axis] - scene_min[axis])
            .fold(REFERENCE_CUBE_SIZE_MM, f32::max);
        let initial_scene_view_height = size
            .height
            .saturating_sub((132.0 * window.scale_factor() as f32) as u32)
            .max(1);
        let mut initial_camera = Camera::default();
        initial_camera.distance = fit_distance_for_cube(
            initial_camera,
            size.width,
            initial_scene_view_height,
            scene_frame_size,
            0.72,
        );
        let initial_focal = 1.0 / (initial_camera.fov_degrees.to_radians() * 0.5).tan();
        initial_camera.ortho_half_height = initial_camera.distance / initial_focal;
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window.clone())
            .expect("create surface");
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .expect("no compatible GPU adapter found");
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .expect("create GPU device");

        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("surface is not supported by this adapter");
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&device, &config);

        let (_glyph_texture, glyph_view, glyph_sampler) = create_glyph_atlas(&device, &queue);

        let resolution = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport and visual scales"),
            size: 96,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &resolution,
            0,
            &camera_bytes(
                config.width,
                initial_scene_view_height,
                initial_camera,
                true,
                0.0,
            ),
        );

        let mut logs = VecDeque::new();
        logs.push_back("アプリケーションを起動しました".to_string());

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SDF uniforms and coordinate glyph atlas"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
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
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("SDF uniforms and coordinate glyph atlas"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: resolution.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&glyph_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&glyph_sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("SDF pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader_source = scene_shader_source(&scene_function, &scene_function);
        let pipeline = create_pipeline(&device, config.format, &pipeline_layout, &shader_source);
        let egui_ctx = egui::Context::default();
        install_japanese_font(&egui_ctx);
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let egui_renderer = egui_wgpu::Renderer::new(
            &device,
            config.format,
            egui_wgpu::RendererOptions::default(),
        );

        // Keep the bind group alive by storing it with the pipeline's resources.
        Self {
            egui_winit,
            egui_renderer,
            egui_ctx,
            pipeline,
            pipeline_layout,
            bind_group,
            resolution,
            surface,
            queue,
            device,
            config,
            logs,
            scene_view_height: initial_scene_view_height,
            scene_path,
            last_input_source: source,
            last_source: compiled_source,
            current_functions: scene_function,
            morph_started: Instant::now(),
            morph_duration: Duration::from_millis(100),
            last_modified: None,
            last_reload_check: Instant::now(),
            camera: initial_camera,
            reset_camera: initial_camera,
            show_guides: true,
            dragging: false,
            panning: false,
            last_cursor: None,
            last_cursor_at: None,
            orbit_velocity: [0.0; 2],
            last_orbit_input: None,
            orbit_input_distance: 0.0,
            zoom_velocity: 0.0,
            last_zoom_input: None,
            last_frame: Instant::now(),
            wgpu_frames: 0,
            fps_updated_at: Instant::now(),
            next_fps_update_at: Instant::now() + Duration::from_millis(250),
            fps: 0.0,
            fps_limit: 60,
            next_frame_at: Instant::now(),
            fps_refresh_only: false,
            redraw_requested: true,
            animation_active: false,
            animation_started: Instant::now(),
            window,
        }
    }

    fn reload_scene_if_changed(&mut self) {
        if self.last_reload_check.elapsed() < Duration::from_millis(200) {
            return;
        }
        self.last_reload_check = Instant::now();
        let modified = fs::metadata(&self.scene_path)
            .and_then(|m| m.modified())
            .ok();
        if modified == self.last_modified {
            return;
        }
        let source = match fs::read_to_string(&self.scene_path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{}の読み込みに失敗: {error}", self.scene_path.display());
                self.push_log(&format!(
                    "{}の読み込みに失敗: {error}",
                    self.scene_path.display()
                ));
                return;
            }
        };
        self.last_modified = modified;
        if source == self.last_input_source {
            return;
        }
        match compile_scene_source(&self.scene_path, &source)
            .and_then(|compiled| sexpr::compile(&compiled).map(|functions| (compiled, functions)))
        {
            Ok((compiled_source, scene_function)) => {
                let shader_source = scene_shader_source(&self.current_functions, &scene_function);
                self.pipeline = create_pipeline(
                    &self.device,
                    self.config.format,
                    &self.pipeline_layout,
                    &shader_source,
                );
                self.current_functions = scene_function;
                self.last_input_source = source;
                self.last_source = compiled_source;
                self.camera.morph = 0.0;
                self.morph_started = Instant::now();
                self.update_camera();
                eprintln!("{}を再読み込みしました", self.scene_path.display());
                self.push_log(&format!(
                    "{}を再読み込みしました",
                    self.scene_path.display()
                ));
            }
            Err(error) => {
                eprintln!("シーン記述のエラー（前回の表示を維持）: {error}");
                self.push_log(&format!("シーン記述のエラー: {error}"));
            }
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.queue.write_buffer(
            &self.resolution,
            0,
            &camera_bytes(
                width,
                self.scene_view_height.min(height).max(1),
                self.camera,
                self.show_guides,
                self.animation_started.elapsed().as_secs_f32(),
            ),
        );
        self.redraw_requested = true;
        self.fps_refresh_only = false;
    }

    fn update_camera(&mut self) {
        self.queue.write_buffer(
            &self.resolution,
            0,
            &camera_bytes(
                self.config.width,
                self.scene_view_height.min(self.config.height).max(1),
                self.camera,
                self.show_guides,
                self.animation_started.elapsed().as_secs_f32(),
            ),
        );
        self.redraw_requested = true;
        self.fps_refresh_only = false;
    }

    fn pan_by_pixels(&mut self, dx: f32, dy: f32) {
        let (sin_yaw, cos_yaw) = self.camera.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.camera.pitch.sin_cos();
        let right = [cos_yaw, 0.0, -sin_yaw];
        let forward = [-sin_yaw * cos_pitch, -sin_pitch, -cos_yaw * cos_pitch];
        let up = [
            right[1] * forward[2] - right[2] * forward[1],
            right[2] * forward[0] - right[0] * forward[2],
            right[0] * forward[1] - right[1] * forward[0],
        ];
        let focal_scale = 1.0 / (self.camera.fov_degrees.to_radians() * 0.5).tan();
        let world_per_pixel = if self.camera.orthographic {
            2.0 * self.camera.ortho_half_height / self.scene_view_height.max(1) as f32
        } else {
            2.0 * self.camera.distance / (focal_scale * self.scene_view_height.max(1) as f32)
        };
        for axis in 0..3 {
            self.camera.target[axis] += (-right[axis] * dx + up[axis] * dy) * world_per_pixel;
        }
        self.update_camera();
    }

    fn set_fov_degrees(&mut self, requested: f32) {
        self.camera.fov_degrees = requested.clamp(1.0, 120.0);
        self.update_camera();
    }

    fn toggle_projection(&mut self) {
        let focal_scale = 1.0 / (self.camera.fov_degrees.to_radians() * 0.5).tan();
        if self.camera.orthographic {
            self.camera.distance = (self.camera.ortho_half_height * focal_scale)
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            self.camera.orthographic = false;
        } else {
            self.camera.ortho_half_height = self.camera.distance / focal_scale;
            self.camera.orthographic = true;
        }
        self.update_camera();
    }

    fn set_camera_view(&mut self, view: CameraView) {
        let (yaw, pitch) = match view {
            CameraView::PositiveX => (std::f32::consts::FRAC_PI_2, 0.0),
            CameraView::NegativeX => (-std::f32::consts::FRAC_PI_2, 0.0),
            CameraView::PositiveY => (self.camera.yaw, MAX_CAMERA_PITCH),
            CameraView::NegativeY => (self.camera.yaw, -MAX_CAMERA_PITCH),
            CameraView::PositiveZ => (0.0, 0.0),
            CameraView::NegativeZ => (std::f32::consts::PI, 0.0),
        };
        self.camera.yaw = yaw;
        self.camera.pitch = pitch;
        self.orbit_velocity = [0.0; 2];
        self.zoom_velocity = 0.0;
        self.update_camera();
    }

    fn zoom_by_log(&mut self, log_delta: f32) {
        if self.camera.orthographic {
            self.camera.ortho_half_height = (self.camera.ortho_half_height * log_delta.exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
        } else {
            self.camera.distance = (self.camera.distance * log_delta.exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
        }
        let now = Instant::now();
        if log_delta.abs() >= 0.003 {
            let elapsed = self
                .last_zoom_input
                .map(|t| now.duration_since(t).as_secs_f32().clamp(0.01, 0.25))
                .unwrap_or(0.05);
            self.zoom_velocity = (log_delta / elapsed).clamp(-4.0, 4.0);
        } else {
            self.zoom_velocity = 0.0;
        }
        self.last_zoom_input = Some(now);
        self.update_camera();
    }

    fn orbit_by_pixels(&mut self, dx: f32, dy: f32, elapsed: f32) {
        let now = Instant::now();
        if self
            .last_orbit_input
            .is_none_or(|last| now.duration_since(last) > Duration::from_millis(250))
        {
            self.orbit_input_distance = 0.0;
        }
        self.camera.yaw -= dx * 0.008;
        self.camera.pitch =
            (self.camera.pitch + dy * 0.008).clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        self.orbit_input_distance += dx.hypot(dy);
        if self.orbit_input_distance >= 4.0 {
            self.orbit_velocity = [
                (-dx * 0.008 / elapsed).clamp(-8.0, 8.0),
                (dy * 0.008 / elapsed).clamp(-8.0, 8.0),
            ];
        } else {
            self.orbit_velocity = [0.0; 2];
        }
        self.last_orbit_input = Some(now);
        self.update_camera();
    }

    fn render(&mut self) {
        self.redraw_requested = false;
        self.advance_camera();
        if self.animation_active {
            self.update_camera();
        }
        self.queue.write_buffer(
            &self.resolution,
            0,
            &camera_bytes(
                self.config.width,
                self.scene_view_height.min(self.config.height).max(1),
                self.camera,
                self.show_guides,
                self.animation_started.elapsed().as_secs_f32(),
            ),
        );
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return,
        };
        let raw_input = self.egui_winit.take_egui_input(&self.window);
        let mut scene_height_points = 0.0;
        let mut panel_actions = PanelActions::default();
        let output = self.egui_ctx.run_ui(raw_input, |ui| {
            (scene_height_points, panel_actions) = show_log_panel(
                ui,
                self.fps,
                self.fps_limit,
                &self.logs,
                self.camera,
                self.show_guides,
            );
            if self.show_guides {
                panel_actions.camera_view =
                    show_camera_indicator(&self.egui_ctx, scene_height_points, self.camera);
            }
        });
        let scene_view_height = (scene_height_points * output.pixels_per_point)
            .round()
            .clamp(1.0, self.config.height as f32) as u32;
        if scene_view_height != self.scene_view_height {
            self.scene_view_height = scene_view_height;
            self.update_camera();
        }
        if panel_actions.reset_camera {
            self.camera = self.reset_camera;
            self.orbit_velocity = [0.0; 2];
            self.zoom_velocity = 0.0;
            self.update_camera();
        }
        if let Some(fps_limit) = panel_actions.fps_limit {
            self.fps_limit = fps_limit;
            self.next_frame_at = Instant::now();
            self.redraw_requested = true;
        }
        if let Some(fov_degrees) = panel_actions.fov_degrees {
            self.set_fov_degrees(fov_degrees);
        }
        if let Some(orthographic) = panel_actions.orthographic {
            if self.camera.orthographic != orthographic {
                self.toggle_projection();
            }
        }
        if let Some(show_guides) = panel_actions.show_guides {
            self.show_guides = show_guides;
            self.update_camera();
        }
        if let Some(view) = panel_actions.camera_view {
            self.set_camera_view(view);
        }
        self.egui_winit
            .handle_platform_output(&self.window, output.platform_output);
        let paint_jobs = self
            .egui_ctx
            .tessellate(output.shapes, output.pixels_per_point);
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                self.egui_renderer
                    .update_texture(&self.device, &self.queue, *id, delta);
            }
        }
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: output.pixels_per_point,
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("SDF frame"),
            });
        let callback_buffers = self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &paint_jobs,
            &screen_descriptor,
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ray-marched SDF"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_viewport(
                0.0,
                0.0,
                self.config.width as f32,
                self.scene_view_height as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(0, 0, self.config.width, self.scene_view_height);
            pass.draw(0..3, 0..1);
            if !self.fps_refresh_only {
                self.wgpu_frames += 1;
            }
        }
        self.fps_refresh_only = false;
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.egui_renderer
                .render(&mut pass.forget_lifetime(), &paint_jobs, &screen_descriptor);
        }
        self.queue
            .submit(callback_buffers.into_iter().chain([encoder.finish()]));
        for id in &output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }
        self.queue.present(frame);
    }

    fn advance_camera(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        let morphing = self.camera.morph < 1.0;
        if morphing {
            self.camera.morph = (now.duration_since(self.morph_started).as_secs_f32()
                / self.morph_duration.as_secs_f32())
            .clamp(0.0, 1.0);
        }
        if self.dragging || self.panning || dt <= 0.0 {
            if morphing {
                self.update_camera();
            }
            return;
        }
        let moving = self.orbit_velocity[0].abs() >= 0.005 || self.orbit_velocity[1].abs() >= 0.005;
        let zooming = self.zoom_velocity.abs() >= 0.002;
        if !moving && !zooming && !morphing {
            self.orbit_velocity = [0.0; 2];
            self.zoom_velocity = 0.0;
            return;
        }
        if moving {
            self.camera.yaw += self.orbit_velocity[0] * dt;
            self.camera.pitch = (self.camera.pitch + self.orbit_velocity[1] * dt)
                .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        }
        if zooming {
            if self.camera.orthographic {
                self.camera.ortho_half_height = (self.camera.ortho_half_height
                    * (self.zoom_velocity * dt).exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            } else {
                self.camera.distance = (self.camera.distance * (self.zoom_velocity * dt).exp())
                    .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            }
        }
        let damping = (-5.0 * dt).exp();
        self.orbit_velocity[0] *= damping;
        self.orbit_velocity[1] *= damping;
        self.zoom_velocity *= (-6.0 * dt).exp();
        if moving || zooming || morphing {
            self.update_camera();
        }
    }

    fn push_log(&mut self, message: &str) {
        self.logs.push_back(message.to_string());
        self.logs.truncate(256);
        self.redraw_requested = true;
        self.fps_refresh_only = false;
    }

    fn export_mesh(&mut self) {
        let scene = match sexpr::parse(&self.last_source) {
            Ok(scene) => scene,
            Err(error) => {
                eprintln!("有効なシーンをエクスポートできません: {error}");
                self.push_log(&format!("シーンをエクスポートできません: {error}"));
                return;
            }
        };
        match mesh::export_obj_and_stl(
            &scene,
            64,
            std::path::Path::new("scene.obj"),
            std::path::Path::new("scene.stl"),
        ) {
            Ok((vertices, faces)) => {
                eprintln!(
                    "scene.obj / scene.stl を出力しました（頂点 {vertices}, 三角形 {faces}）"
                );
                self.push_log(&format!(
                    "scene.obj / scene.stl を出力しました（頂点 {vertices}、三角形 {faces}）"
                ));
            }
            Err(error) => {
                eprintln!("メッシュ出力に失敗: {error}");
                self.push_log(&format!("メッシュ出力に失敗: {error}"));
            }
        }
    }
}

fn show_log_panel(
    ui: &mut egui::Ui,
    fps: f32,
    fps_limit: u32,
    logs: &VecDeque<String>,
    camera: Camera,
    show_guides: bool,
) -> (f32, PanelActions) {
    let mut actions = PanelActions::default();
    let mut fov_degrees = camera.fov_degrees;
    let mut guides = show_guides;
    let mut orthographic = camera.orthographic;
    let mut fps_limit = fps_limit as i32;
    let panel = egui::Panel::bottom("log_panel")
        .resizable(true)
        .default_size(132.0)
        .size_range(76.0..=320.0)
        .frame(
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(15, 19, 28))
                .inner_margin(egui::Margin::same(8)),
        )
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("ログ");
                ui.separator();
                ui.label(format!("wgpu FPS {:.0}", fps));
                ui.separator();
                let fps_slider = ui.add_sized(
                    [190.0, ui.spacing().interact_size.y],
                    egui::Slider::new(&mut fps_limit, 0..=120)
                        .step_by(5.0)
                        .custom_formatter(|value, _| {
                            if value == 0.0 {
                                "制限なし".to_owned()
                            } else {
                                format!("{value:.0} FPS")
                            }
                        })
                        .text("FPS上限"),
                );
                if fps_slider.changed() {
                    actions.fps_limit = Some(fps_limit as u32);
                }
                ui.separator();
                actions.reset_camera = ui.button("カメラリセット").clicked();
                let slider = ui
                    .add_enabled_ui(!orthographic, |ui| {
                        ui.add_sized(
                            [220.0, ui.spacing().interact_size.y],
                            egui::Slider::new(&mut fov_degrees, 1.0..=120.0)
                                .text("視野角")
                                .max_decimals(1),
                        )
                    })
                    .inner;
                if slider.changed() {
                    actions.fov_degrees = Some(fov_degrees);
                }
                if ui.checkbox(&mut orthographic, "正投影").changed() {
                    actions.orthographic = Some(orthographic);
                }
                if ui.checkbox(&mut guides, "グリッド・軸").changed() {
                    actions.show_guides = Some(guides);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for message in logs {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(message)
                                    .monospace()
                                    .color(egui::Color32::from_rgb(205, 215, 230)),
                            )
                            .selectable(true),
                        );
                    }
                });
        });
    (panel.response.rect.top(), actions)
}

fn show_camera_indicator(
    ctx: &egui::Context,
    viewport_bottom: f32,
    camera: Camera,
) -> Option<CameraView> {
    let area_size = egui::vec2(116.0, 116.0);
    let position = egui::pos2(12.0, (viewport_bottom - area_size.y - 12.0).max(0.0));
    let (sin_yaw, cos_yaw) = camera.yaw.sin_cos();
    let (sin_pitch, cos_pitch) = camera.pitch.sin_cos();
    let right = [cos_yaw, 0.0, -sin_yaw];
    let forward = [-sin_yaw * cos_pitch, -sin_pitch, -cos_yaw * cos_pitch];
    let up = [
        right[1] * forward[2] - right[2] * forward[1],
        right[2] * forward[0] - right[0] * forward[2],
        right[0] * forward[1] - right[1] * forward[0],
    ];
    let axes = [
        (
            "X",
            [1.0, 0.0, 0.0],
            egui::Color32::from_rgb(255, 62, 54),
            egui::Color32::from_rgb(116, 47, 48),
            CameraView::PositiveX,
            CameraView::NegativeX,
        ),
        (
            "Y",
            [0.0, 1.0, 0.0],
            egui::Color32::from_rgb(72, 235, 104),
            egui::Color32::from_rgb(48, 113, 67),
            CameraView::PositiveY,
            CameraView::NegativeY,
        ),
        (
            "Z",
            [0.0, 0.0, 1.0],
            egui::Color32::from_rgb(70, 153, 255),
            egui::Color32::from_rgb(45, 79, 127),
            CameraView::PositiveZ,
            CameraView::NegativeZ,
        ),
    ];
    let mut selected = None;
    egui::Area::new(egui::Id::unique("camera_indicator"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(area_size, egui::Sense::hover());
            let painter = ui.painter().with_clip_rect(rect);
            let center = rect.center();
            for (name, axis, positive_color, negative_color, positive_view, negative_view) in axes {
                let projected_x = axis[0] * right[0] + axis[1] * right[1] + axis[2] * right[2];
                let projected_y = axis[0] * up[0] + axis[1] * up[1] + axis[2] * up[2];
                let screen_axis = egui::vec2(projected_x, -projected_y) * 27.0;
                let positive_tip = center + screen_axis;
                let negative_tip = center - screen_axis;
                painter.line_segment(
                    [center, positive_tip],
                    egui::Stroke::new(2.2, positive_color),
                );
                painter.line_segment(
                    [center, negative_tip],
                    egui::Stroke::new(1.7, negative_color),
                );
                painter.circle_filled(center, 3.0, egui::Color32::from_gray(220));

                for (sign, tip, color, view) in [
                    ("+", positive_tip, positive_color, positive_view),
                    ("−", negative_tip, negative_color, negative_view),
                ] {
                    let hit_rect = egui::Rect::from_center_size(tip, egui::vec2(18.0, 18.0));
                    let response = ui.interact(
                        hit_rect,
                        egui::Id::unique(("camera-axis", name, sign)),
                        egui::Sense::click(),
                    );
                    painter.circle_filled(tip, if response.hovered() { 5.4 } else { 4.2 }, color);
                    painter.circle_stroke(
                        tip,
                        if response.hovered() { 5.4 } else { 4.2 },
                        egui::Stroke::new(1.0, egui::Color32::from_gray(235)),
                    );
                    if response.clicked() {
                        selected = Some(view);
                    }
                }
            }
        });
    selected
}

fn install_japanese_font(ctx: &egui::Context) {
    let mut installed = 0;
    for (path, index) in system_japanese_fonts() {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let mut data = egui::FontData::from_owned(bytes);
        data.index = index;
        let font_name = format!("system-japanese-{installed}");
        ctx.add_font(egui::FontInsert::new(
            &font_name,
            data,
            vec![
                egui::InsertFontFamily {
                    family: egui::FontFamily::Proportional,
                    priority: egui::FontPriority::Lowest,
                },
                egui::InsertFontFamily {
                    family: egui::FontFamily::Monospace,
                    priority: egui::FontPriority::Lowest,
                },
            ],
        ));
        eprintln!("日本語フォントを読み込みました: {}", path.display());
        installed += 1;
    }
    if installed == 0 {
        eprintln!("日本語フォントが見つかりません。ログ表示に豆腐が出る場合があります。");
    }
}

fn create_glyph_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let atlas = rasterize_glyph_atlas();
    if let Err(error) = export_glyph_atlas_png(&atlas) {
        eprintln!("グリフテクスチャのPNG出力に失敗しました: {error}");
    }

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("coordinate glyph atlas"),
        size: wgpu::Extent3d {
            width: GLYPH_ATLAS_WIDTH,
            height: GLYPH_CELL_HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &atlas,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(GLYPH_ATLAS_WIDTH),
            rows_per_image: Some(GLYPH_CELL_HEIGHT),
        },
        wgpu::Extent3d {
            width: GLYPH_ATLAS_WIDTH,
            height: GLYPH_CELL_HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("coordinate glyph sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    (texture, view, sampler)
}

fn rasterize_glyph_atlas() -> Vec<u8> {
    use ab_glyph::{Font, FontRef, ScaleFont, point};

    let candidates = system_japanese_fonts();
    let mut atlas = vec![0_u8; (GLYPH_ATLAS_WIDTH * GLYPH_CELL_HEIGHT) as usize];
    let mut font_loaded = false;
    for (path, index) in candidates {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(font) = FontRef::try_from_slice_and_index(&bytes, index) else {
            continue;
        };
        let scaled = font.as_scaled(GLYPH_FONT_SIZE);
        for (glyph_index, character) in "0123456789-".chars().enumerate() {
            let glyph_id = font.glyph_id(character);
            if glyph_id.0 == 0 {
                continue;
            }
            let glyph = glyph_id.with_scale_and_position(GLYPH_FONT_SIZE, point(0.0, 0.0));
            if let Some(outlined) = scaled.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let glyph_width = bounds.width().ceil() as u32;
                let glyph_height = bounds.height().ceil() as u32;
                let left = GLYPH_CELL_WIDTH.saturating_sub(glyph_width) / 2;
                let top = GLYPH_CELL_HEIGHT.saturating_sub(glyph_height) / 2;
                outlined.draw(|x, y, coverage| {
                    let atlas_x = glyph_index as u32 * GLYPH_CELL_WIDTH + left + x;
                    let atlas_y = top + y;
                    if atlas_x < (glyph_index as u32 + 1) * GLYPH_CELL_WIDTH
                        && atlas_y < GLYPH_CELL_HEIGHT
                    {
                        let index = (atlas_y * GLYPH_ATLAS_WIDTH + atlas_x) as usize;
                        atlas[index] = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                });
            }
        }
        eprintln!("座標ラベル用フォントを読み込みました: {}", path.display());
        font_loaded = true;
        break;
    }
    if !font_loaded {
        eprintln!("座標ラベル用フォントが見つからず、組み込みの数字を使用します");
        rasterize_builtin_glyphs(&mut atlas);
    }
    atlas
}

fn export_glyph_atlas_png(atlas: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let file = fs::File::create("glyph_atlas.png")?;
    let mut encoder = png::Encoder::new(file, GLYPH_ATLAS_WIDTH, GLYPH_CELL_HEIGHT);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(atlas)?;
    eprintln!("グリフテクスチャをglyph_atlas.pngへ出力しました");
    Ok(())
}

fn rasterize_builtin_glyphs(atlas: &mut [u8]) {
    const DIGITS: [[u8; 7]; 11] = [
        [14, 17, 19, 21, 25, 17, 14],
        [4, 12, 4, 4, 4, 4, 14],
        [14, 17, 1, 2, 4, 8, 31],
        [30, 1, 1, 14, 1, 1, 30],
        [2, 6, 10, 18, 31, 2, 2],
        [31, 16, 16, 30, 1, 1, 30],
        [14, 16, 16, 30, 17, 17, 14],
        [31, 1, 2, 4, 8, 8, 8],
        [14, 17, 17, 14, 17, 17, 14],
        [14, 17, 17, 15, 1, 1, 14],
        [0, 0, 0, 14, 0, 0, 0],
    ];
    for (glyph, rows) in DIGITS.iter().enumerate() {
        for (y, bits) in rows.iter().enumerate() {
            for x in 0..5 {
                if bits & (1 << (4 - x)) != 0 {
                    let px = glyph as u32 * GLYPH_CELL_WIDTH + x + 4;
                    let py = y as u32 + 10;
                    atlas[(py * GLYPH_ATLAS_WIDTH + px) as usize] = 255;
                }
            }
        }
    }
}

fn system_japanese_fonts() -> Vec<(PathBuf, u32)> {
    let mut fonts = Vec::new();
    if let Some(path) = std::env::var_os("SDF_JAPANESE_FONT") {
        fonts.push((PathBuf::from(path), 0));
    }

    #[cfg(target_os = "linux")]
    for pattern in ["monospace:lang=ja", "sans-serif:lang=ja"] {
        if let Ok(output) = Command::new("fc-match")
            .args(["-s", "-f", "%{index}\\n%{file}\\n", pattern])
            .output()
        {
            let lines = String::from_utf8_lossy(&output.stdout);
            let mut lines = lines.lines();
            for _ in 0..2 {
                let (Some(index), Some(path)) = (lines.next(), lines.next()) else {
                    break;
                };
                let index = index.parse().unwrap_or(0);
                let path = PathBuf::from(path);
                if path.is_file() && !fonts.iter().any(|(candidate, _)| candidate == &path) {
                    fonts.push((path, index));
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    for path in [
        "/System/Library/Fonts/SFMono-Regular.otf",
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    ] {
        fonts.push((PathBuf::from(path), 0));
    }

    #[cfg(target_os = "windows")]
    if let Some(windows_dir) = std::env::var_os("WINDIR") {
        for name in ["msgothic.ttc", "YuGothM.ttc", "YuGothR.ttc", "meiryo.ttc"] {
            fonts.push((PathBuf::from(&windows_dir).join("Fonts").join(name), 0));
        }
    }

    fonts
}

fn create_pipeline(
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

fn camera_bytes(
    width: u32,
    height: u32,
    camera: Camera,
    show_guides: bool,
    animation_time: f32,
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
    let target_spacing = (world_per_pixel * 64.0).max(1.0);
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
        0.0,
        0.0,
        0.0,
    ];
    let mut bytes = [0; 96];
    for (i, value) in values.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_ne_bytes());
    }
    bytes
}

fn grid_scale_pair(target_spacing: f32) -> (f32, f32, f32) {
    let safe_target = target_spacing.max(1.0);
    let decade = 10.0_f32.powf(safe_target.log10().floor());
    let ratio = safe_target / decade;
    (decade, decade * 10.0, smoothstep(1.4, 4.0, ratio))
}

fn label_scale_pair(target_spacing: f32) -> (f32, f32, f32) {
    let safe_target = target_spacing.max(1.0);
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

fn fit_distance_for_cube(
    camera: Camera,
    viewport_width: u32,
    viewport_height: u32,
    side_mm: f32,
    fill: f32,
) -> f32 {
    let (sin_yaw, cos_yaw) = camera.yaw.sin_cos();
    let (sin_pitch, cos_pitch) = camera.pitch.sin_cos();
    let right = [cos_yaw, 0.0, -sin_yaw];
    let forward = [-sin_yaw * cos_pitch, -sin_pitch, -cos_yaw * cos_pitch];
    let up = [
        right[1] * forward[2] - right[2] * forward[1],
        right[2] * forward[0] - right[0] * forward[2],
        right[0] * forward[1] - right[1] * forward[0],
    ];
    let projected_extent = |axis: [f32; 3]| side_mm * axis.into_iter().map(f32::abs).sum::<f32>();
    let focal_scale = 1.0 / (camera.fov_degrees.to_radians() * 0.5).tan();
    let aspect = viewport_width as f32 / viewport_height.max(1) as f32;
    let vertical_distance = projected_extent(up) * focal_scale / (2.0 * fill);
    let horizontal_distance = projected_extent(right) * focal_scale / (2.0 * aspect * fill);
    vertical_distance.max(horizontal_distance)
}

fn scene_shader_source(from: &str, to: &str) -> String {
    let rename = |functions: &str, suffix: &str| {
        functions
            .replace("fn scene_sdf(", &format!("fn scene_sdf_{suffix}("))
            .replace(
                "fn scene_material(",
                &format!("fn scene_material_{suffix}("),
            )
    };
    let functions = format!(
        "{}\n{}\n\
         fn scene_sdf(p: vec3<f32>) -> f32 {{\n\
             let blend = pow(viewport.camera.w, 0.3);\n\
             return mix(scene_sdf_from(p), scene_sdf_to(p), blend);\n\
         }}\n\
         fn scene_material(p: vec3<f32>) -> vec4<f32> {{\n\
             let blend = pow(viewport.camera.w, 0.3);\n\
             return mix(scene_material_from(p), scene_material_to(p), blend);\n\
         }}",
        rename(from, "from"),
        rename(to, "to")
    );
    include_str!("sdf.wgsl").replace("// SCENE_SDF_FUNCTION", &functions)
}

fn active_scene_path() -> PathBuf {
    if let Some(path) = std::env::var_os("SDF_SCENE") {
        return PathBuf::from(path);
    }
    let rhai_path = PathBuf::from("scene.rhai");
    if rhai_path.is_file() {
        rhai_path
    } else {
        PathBuf::from("scene.sdf")
    }
}

fn compile_scene_source(path: &std::path::Path, source: &str) -> Result<String, String> {
    if path.extension().and_then(|extension| extension.to_str()) == Some("rhai") {
        rhai_scene::compile(source)
    } else {
        Ok(source.to_owned())
    }
}

#[derive(Default)]
struct App {
    state: Option<State>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes().with_title("Trifolae"),
                )
                .expect("create window"),
        );
        self.state = Some(pollster::block_on(State::new(window)));
        event_loop.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else {
            return;
        };
        let is_redraw = matches!(&event, WindowEvent::RedrawRequested);
        let is_cursor_move = matches!(&event, WindowEvent::CursorMoved { .. });
        let egui_response = state.egui_winit.on_window_event(&state.window, &event);
        let continuing_camera_drag = (state.dragging || state.panning)
            && matches!(
                event,
                WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseInput {
                        button: MouseButton::Left | MouseButton::Right,
                        state: ElementState::Released,
                        ..
                    }
            );
        let starts_camera_drag = matches!(
            event,
            WindowEvent::MouseInput {
                button: MouseButton::Left | MouseButton::Right,
                state: ElementState::Pressed,
                ..
            }
        ) && !state.egui_ctx.is_pointer_over_egui();
        if egui_response.consumed
            && !continuing_camera_drag
            && !starts_camera_drag
            && !matches!(
                event,
                WindowEvent::CloseRequested
                    | WindowEvent::Resized(_)
                    | WindowEvent::RedrawRequested
            )
        {
            if egui_response.repaint {
                state.redraw_requested = true;
                state.fps_refresh_only = false;
            }
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => state.resize(size.width, size.height),
            WindowEvent::RedrawRequested => state.render(),
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } => {
                state.dragging = !state.egui_ctx.is_pointer_over_egui();
                state.panning = false;
                state.last_cursor = None;
                state.last_cursor_at = None;
                if state.dragging {
                    state.orbit_velocity = [0.0; 2];
                    state.orbit_input_distance = 0.0;
                    state.last_orbit_input = None;
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } => {
                state.dragging = false;
                state.last_cursor = None;
                state.last_cursor_at = None;
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state: ElementState::Pressed,
                ..
            } => {
                state.panning = !state.egui_ctx.is_pointer_over_egui();
                state.dragging = false;
                state.last_cursor = None;
                state.last_cursor_at = None;
                state.orbit_velocity = [0.0; 2];
                state.zoom_velocity = 0.0;
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state: ElementState::Released,
                ..
            } => {
                state.panning = false;
                state.last_cursor = None;
                state.last_cursor_at = None;
            }
            WindowEvent::CursorMoved { position, .. } if state.dragging || state.panning => {
                if let Some((x, y)) = state.last_cursor {
                    let dx = (position.x - x) as f32;
                    let dy = (position.y - y) as f32;
                    if state.dragging {
                        let now = Instant::now();
                        let elapsed = state
                            .last_cursor_at
                            .map(|t| now.duration_since(t).as_secs_f32().max(0.001))
                            .unwrap_or(0.016);
                        state.orbit_by_pixels(dx, dy, elapsed);
                    } else {
                        state.pan_by_pixels(dx, dy);
                    }
                }
                state.last_cursor = Some((position.x, position.y));
                state.last_cursor_at = Some(Instant::now());
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (horizontal, vertical) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * 24.0, y),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32, (p.y as f32) * 0.01),
                };
                if horizontal.abs() >= 0.5 {
                    let now = Instant::now();
                    let elapsed = state
                        .last_orbit_input
                        .map(|t| now.duration_since(t).as_secs_f32().clamp(0.01, 0.1))
                        .unwrap_or(0.05);
                    state.orbit_by_pixels(horizontal, 0.0, elapsed);
                }
                if vertical.abs() >= 0.001 {
                    state.zoom_by_log(-vertical * 0.12);
                }
            }
            WindowEvent::PinchGesture { delta, .. } if delta.is_finite() && delta.abs() > 0.002 => {
                state.zoom_by_log(-(delta as f32) * 0.25);
            }
            WindowEvent::PanGesture { delta, phase, .. } => {
                if phase == TouchPhase::Started {
                    state.last_orbit_input = None;
                    state.orbit_input_distance = 0.0;
                }
                let now = Instant::now();
                let elapsed = state
                    .last_orbit_input
                    .map(|t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.1))
                    .unwrap_or(0.016);
                if delta.x.hypot(delta.y) >= 0.5 {
                    state.orbit_by_pixels(delta.x, delta.y, elapsed);
                }
                if phase == TouchPhase::Ended || phase == TouchPhase::Cancelled {
                    state.last_orbit_input = None;
                }
            }
            WindowEvent::RotationGesture { delta, phase, .. } => {
                let now = Instant::now();
                let elapsed = state
                    .last_orbit_input
                    .map(|t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.1))
                    .unwrap_or(0.016);
                if delta.abs() >= 0.01 {
                    let radians = delta.to_radians();
                    state.camera.yaw += radians;
                    state.orbit_velocity = if delta.abs() >= 0.8 {
                        [(radians / elapsed).clamp(-8.0, 8.0), 0.0]
                    } else {
                        [0.0; 2]
                    };
                    state.update_camera();
                }
                state.last_orbit_input =
                    if phase == TouchPhase::Ended || phase == TouchPhase::Cancelled {
                        None
                    } else {
                        Some(now)
                    };
                state.update_camera();
            }
            WindowEvent::DoubleTapGesture { .. } => {
                state.toggle_projection();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let step = 0.08;
                let key = event
                    .logical_key
                    .to_text()
                    .unwrap_or_default()
                    .to_lowercase();
                if key == "e" {
                    state.export_mesh();
                    state.window.request_redraw();
                    return;
                }
                if key == "o" {
                    state.toggle_projection();
                }
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::ArrowLeft) => state.camera.yaw -= step,
                    PhysicalKey::Code(KeyCode::ArrowRight) => state.camera.yaw += step,
                    PhysicalKey::Code(KeyCode::ArrowUp) => {
                        state.camera.pitch =
                            (state.camera.pitch + step).clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH)
                    }
                    PhysicalKey::Code(KeyCode::ArrowDown) => {
                        state.camera.pitch =
                            (state.camera.pitch - step).clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH)
                    }
                    _ => {}
                }
                match key.as_str() {
                    "a" => state.camera.yaw -= step,
                    "d" => state.camera.yaw += step,
                    "w" => {
                        state.camera.pitch =
                            (state.camera.pitch + step).clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH)
                    }
                    "s" => {
                        state.camera.pitch =
                            (state.camera.pitch - step).clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH)
                    }
                    "-" => {
                        if state.camera.orthographic {
                            state.camera.ortho_half_height =
                                (state.camera.ortho_half_height * 1.1).min(MAX_CAMERA_DISTANCE);
                        } else {
                            state.camera.distance =
                                (state.camera.distance * 1.1).min(MAX_CAMERA_DISTANCE);
                        }
                    }
                    "+" => {
                        if state.camera.orthographic {
                            state.camera.ortho_half_height =
                                (state.camera.ortho_half_height / 1.1).max(MIN_CAMERA_DISTANCE);
                        } else {
                            state.camera.distance =
                                (state.camera.distance / 1.1).max(MIN_CAMERA_DISTANCE);
                        }
                    }
                    "[" => {
                        state.camera.fov_degrees =
                            (state.camera.fov_degrees - 3.0).clamp(20.0, 100.0)
                    }
                    "]" => {
                        state.camera.fov_degrees =
                            (state.camera.fov_degrees + 3.0).clamp(20.0, 100.0)
                    }
                    _ => {}
                }
                if matches!(event.physical_key, PhysicalKey::Code(KeyCode::NumpadAdd)) {
                    state.camera.distance = (state.camera.distance / 1.1).max(MIN_CAMERA_DISTANCE);
                }
                state.update_camera();
            }
            _ => {}
        }
        if !is_redraw && !is_cursor_move {
            state.redraw_requested = true;
            state.fps_refresh_only = false;
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = &mut self.state else {
            return;
        };
        let now = Instant::now();
        state.reload_scene_if_changed();
        if now >= state.next_fps_update_at {
            let elapsed = now.duration_since(state.fps_updated_at).as_secs_f32();
            let measured_fps = state.wgpu_frames as f32 / elapsed.max(0.001);
            state.wgpu_frames = 0;
            state.fps_updated_at = now;
            state.next_fps_update_at = now + Duration::from_millis(250);
            if (measured_fps - state.fps).abs() >= 0.5 {
                state.fps = measured_fps;
                if !state.redraw_requested {
                    state.redraw_requested = true;
                    state.fps_refresh_only = true;
                }
            }
        }
        let camera_moving = !state.dragging
            && !state.panning
            && (state.orbit_velocity[0].abs() >= 0.005
                || state.orbit_velocity[1].abs() >= 0.005
                || state.zoom_velocity.abs() >= 0.002);
        let continuous = state.animation_active || state.camera.morph < 1.0 || camera_moving;
        if continuous {
            state.redraw_requested = true;
            state.fps_refresh_only = false;
        }

        let frame_interval =
            (state.fps_limit > 0).then(|| Duration::from_secs_f64(1.0 / state.fps_limit as f64));
        if state.redraw_requested && (frame_interval.is_none() || now >= state.next_frame_at) {
            state.window.request_redraw();
            state.redraw_requested = false;
            if let Some(interval) = frame_interval {
                state.next_frame_at = now + interval;
            }
            if frame_interval.is_none() && continuous {
                event_loop.set_control_flow(ControlFlow::Poll);
                return;
            }
        }

        let poll_at =
            (state.last_reload_check + Duration::from_millis(200)).min(state.next_fps_update_at);
        let deadline = if continuous {
            frame_interval
                .map(|_| state.next_frame_at.min(poll_at))
                .unwrap_or(poll_at)
        } else if state.redraw_requested {
            frame_interval
                .map(|_| state.next_frame_at.min(poll_at))
                .unwrap_or(poll_at)
        } else {
            poll_at
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline.max(now)));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // Release the clipboard integration while the window and Wayland display are alive.
        drop(self.state.take());
    }
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args
        .first()
        .is_some_and(|arg| arg == "--export-glyph-atlas")
    {
        let atlas = rasterize_glyph_atlas();
        if let Err(error) = export_glyph_atlas_png(&atlas) {
            eprintln!("glyph atlas export failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    if args.first().is_some_and(|arg| arg == "--validate-shader") {
        let path = active_scene_path();
        let source = fs::read_to_string(&path).expect("read scene");
        let source = compile_scene_source(&path, &source).expect("compile scene");
        let functions = sexpr::compile(&source).expect("parse scene");
        let wgsl = scene_shader_source(&functions, &functions);
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("no GPU adapter available for shader validation");
        let (device, _) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("create validation device");
        let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let _shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("validate SDF preview shader"),
            source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        match pollster::block_on(validation_scope.pop()) {
            Some(error) => {
                eprintln!("WGSL validation failed: {error}");
                std::process::exit(1);
            }
            None => println!("WGSL validation passed"),
        }
        return;
    }
    if args.first().is_some_and(|arg| arg == "--export") {
        let resolution = args
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(64);
        let path = active_scene_path();
        let input = fs::read_to_string(&path).expect("read scene");
        let source = compile_scene_source(&path, &input).expect("compile scene");
        let scene = sexpr::parse(&source).expect("parse scene.sdf");
        match mesh::export_obj_and_stl(
            &scene,
            resolution,
            std::path::Path::new("scene.obj"),
            std::path::Path::new("scene.stl"),
        ) {
            Ok((vertices, faces)) => {
                println!("scene.obj / scene.stl: {vertices} vertices, {faces} triangles")
            }
            Err(error) => {
                eprintln!("mesh export failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    let event_loop = EventLoop::new().expect("create event loop");
    let mut app = App::default();
    event_loop.run_app(&mut app).expect("run application");
}
