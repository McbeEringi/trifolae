#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod capture;
mod editor;
mod egui_layer;
mod io;
mod mesh;
mod mesh_gpu;
mod platform;
mod rhai_scene;
mod scene;
mod shader;
mod wgpu_layer;
mod wgpu_util;

#[cfg(target_os = "linux")]
use platform::linux::{desktop_theme, wayland_input};
#[cfg(target_os = "windows")]
use platform::windows::precision_touchpad as windows_ptp;

use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use winit::keyboard::ModifiersState;
#[cfg(target_os = "macos")]
use winit::keyboard::{KeyCode, PhysicalKey};
#[cfg(target_os = "linux")]
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Fullscreen;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId},
};

const MIN_CAMERA_DISTANCE: f32 = 0.5;
const MAX_CAMERA_DISTANCE: f32 = 5000.0;
const MAX_CAMERA_PITCH: f32 = std::f32::consts::FRAC_PI_2;
const REFERENCE_CUBE_SIZE_MM: f32 = 50.0;
const QUALITY_FADE_DURATION: Duration = Duration::from_millis(500);
const CAMERA_FOLLOW_TIME_CONSTANT: f32 = 0.12;
const CAMERA_SETTLE_ANGLE: f32 = 0.005;
const CAMERA_SETTLE_POSITION_MM: f32 = 0.05;
const CAMERA_SETTLE_LOG_SCALE: f32 = 0.005;
const ORBIT_INERTIA_STOP_SPEED: f32 = 0.005;
const ZOOM_INERTIA_STOP_SPEED: f32 = 0.005;
const ORBIT_INERTIA_SAMPLE_WINDOW: Duration = Duration::from_millis(100);
const MIN_ORBIT_INERTIA_INPUT_PIXELS: f32 = 4.0;
const KEYBOARD_ORBIT_SPEED: f32 = 0.8;
const KEYBOARD_PAN_SCALE_SPEED: f32 = 0.5;
const KEYBOARD_ZOOM_LOG_SPEED: f32 = 1.2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TouchGesture {
    Idle,
    Orbit,
    Pan,
    Pinch,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum CameraKey {
    OrbitLeft,
    OrbitRight,
    OrbitUp,
    OrbitDown,
    PanLeft,
    PanRight,
    PanForward,
    PanBackward,
    Raise,
    Lower,
    ZoomIn,
    ZoomOut,
}

struct State {
    // Drop UI/clipboard handles first, then GPU resources, and keep the window alive
    // until after the surface has been released.
    egui_winit: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    egui_ctx: egui::Context,
    pipeline: wgpu::RenderPipeline,
    pipeline_layout: wgpu::PipelineLayout,
    scene_bind_group_layout: wgpu::BindGroupLayout,
    present_bind_group_layout: wgpu::BindGroupLayout,
    present_pipeline: wgpu::RenderPipeline,
    frame_targets: wgpu_layer::SceneFrameTargets,
    _glyph_texture: wgpu::Texture,
    glyph_view: wgpu::TextureView,
    glyph_sampler: wgpu::Sampler,
    resolution: wgpu::Buffer,
    surface: wgpu::Surface<'static>,
    queue: wgpu::Queue,
    device: wgpu::Device,
    config: wgpu::SurfaceConfiguration,
    logs: VecDeque<String>,
    scene_view_height: u32,
    scene_input: io::SceneInput,
    welcome_open: bool,
    file_drop_hovered: bool,
    file_dialog_busy: bool,
    export_busy: bool,
    export_progress: Option<Arc<AtomicU32>>,
    export_progress_percent: u32,
    event_loop_proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    scene: scene::Scene,
    current_functions: String,
    morph_started: Instant,
    morph_duration: Duration,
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
    orbit_samples: VecDeque<(Instant, [f32; 2], f32)>,
    orbit_input_distance: f32,
    zoom_velocity: f32,
    last_zoom_input: Option<Instant>,
    zoom_samples: VecDeque<(Instant, f32, f32)>,
    touch_points: BTreeMap<u64, [f64; 2]>,
    touch_gesture: TouchGesture,
    touch_pinch_distance: f64,
    touch_started_at: Option<Instant>,
    touch_start_position: [f64; 2],
    touch_moved: bool,
    touch_pan_armed_at: Option<Instant>,
    last_frame: Instant,
    camera_target: Camera,
    held_camera_keys: std::collections::HashSet<CameraKey>,
    keyboard_camera_suppressed: bool,
    wgpu_frames: u32,
    fps_updated_at: Instant,
    next_fps_update_at: Instant,
    fps: f32,
    fps_limit: u32,
    render_resolution_percent: u32,
    preview_valid: bool,
    full_resolution_valid: bool,
    quality_fade_started: Option<Instant>,
    capture_pending: bool,
    export_format: mesh::ExportFormat,
    export_path: Option<PathBuf>,
    scene_revision: u64,
    next_frame_at: Instant,
    fps_refresh_only: bool,
    redraw_requested: bool,
    animation_active: bool,
    animation_started: Instant,
    modifiers: ModifiersState,
    window: Arc<Window>,
    #[cfg(target_os = "windows")]
    windows_borderless_restore: Option<WindowsWindowRestore>,
    #[cfg(target_os = "windows")]
    windows_ptp_momentum_seen: bool,
    #[cfg(target_os = "macos")]
    macos_trackpad_scroll_active: bool,
    #[cfg(target_os = "macos")]
    macos_trackpad_native_momentum: bool,
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
struct WindowsWindowRestore {
    maximized: bool,
    decorated: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Camera {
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
pub(crate) enum CameraView {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}

#[derive(Default)]
pub(crate) struct PanelActions {
    pub(crate) reset_camera: bool,
    pub(crate) fps_limit: Option<u32>,
    pub(crate) render_resolution_percent: Option<u32>,
    pub(crate) fov_degrees: Option<f32>,
    pub(crate) orthographic: Option<bool>,
    pub(crate) show_guides: Option<bool>,
    pub(crate) camera_view: Option<CameraView>,
    pub(crate) export_format: Option<mesh::ExportFormat>,
}

impl Camera {
    pub(crate) fn screen_axes(self) -> ([f32; 3], [f32; 3]) {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        let right = [-sin_yaw, cos_yaw, 0.0];
        let up = [-cos_yaw * sin_pitch, -sin_yaw * sin_pitch, cos_pitch];
        (right, up)
    }
}

fn shortest_angle(from: f32, to: f32) -> f32 {
    (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn camera_key_for_event(event: &winit::event::KeyEvent, shift: bool) -> Option<CameraKey> {
    match &event.logical_key {
        Key::Named(NamedKey::ArrowLeft) => Some(CameraKey::OrbitLeft),
        Key::Named(NamedKey::ArrowRight) => Some(CameraKey::OrbitRight),
        Key::Named(NamedKey::ArrowUp) => Some(CameraKey::OrbitUp),
        Key::Named(NamedKey::ArrowDown) => Some(CameraKey::OrbitDown),
        Key::Named(NamedKey::Space) => Some(if shift {
            CameraKey::Lower
        } else {
            CameraKey::Raise
        }),
        key => match key.to_text()?.to_ascii_lowercase().as_str() {
            "a" => Some(CameraKey::PanLeft),
            "d" => Some(CameraKey::PanRight),
            "w" => Some(CameraKey::PanForward),
            "s" => Some(CameraKey::PanBackward),
            "+" | "=" => Some(CameraKey::ZoomIn),
            "-" | "_" => Some(CameraKey::ZoomOut),
            _ => None,
        },
    }
}

fn camera_keys_released_by_event(event: &winit::event::KeyEvent) -> Vec<CameraKey> {
    match &event.logical_key {
        Key::Named(NamedKey::ArrowLeft) => vec![CameraKey::OrbitLeft],
        Key::Named(NamedKey::ArrowRight) => vec![CameraKey::OrbitRight],
        Key::Named(NamedKey::ArrowUp) => vec![CameraKey::OrbitUp],
        Key::Named(NamedKey::ArrowDown) => vec![CameraKey::OrbitDown],
        Key::Named(NamedKey::Space) => vec![CameraKey::Raise, CameraKey::Lower],
        key => match key
            .to_text()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "a" => vec![CameraKey::PanLeft],
            "d" => vec![CameraKey::PanRight],
            "w" => vec![CameraKey::PanForward],
            "s" => vec![CameraKey::PanBackward],
            "+" | "=" => vec![CameraKey::ZoomIn],
            "-" | "_" => vec![CameraKey::ZoomOut],
            _ => Vec::new(),
        },
    }
}

fn is_rhai_scene_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("rhai"))
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: [0.0; 3],
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: 0.35,
            distance: 80.0,
            ortho_half_height: 40.0,
            fov_degrees: 55.0,
            orthographic: false,
            morph: 1.0,
        }
    }
}

impl State {
    async fn new(
        window: Arc<Window>,
        scene_input: io::SceneInput,
        startup_error: Option<String>,
        event_loop_proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    ) -> Self {
        let size = window.inner_size();
        let welcome_open = !scene_input.has_path();
        let source = scene_input.initial_source().to_owned();
        let (scene, initial_scene_error) = match rhai_scene::compile(&source) {
            Ok(scene) => (scene, None),
            Err(error) => (
                rhai_scene::compile(io::default_scene_source())
                    .expect("compile built-in fallback scene"),
                Some(error),
            ),
        };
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
        initial_camera.distance = wgpu_layer::fit_distance_for_cube(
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

        let (glyph_texture, glyph_view, glyph_sampler) =
            wgpu_util::create_glyph_atlas(&device, &queue);

        let resolution = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport and visual scales"),
            size: 112,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &resolution,
            0,
            &wgpu_layer::camera_bytes(
                config.width,
                initial_scene_view_height,
                config.width,
                initial_scene_view_height,
                initial_camera,
                true,
                0.0,
                egui::Visuals::light().panel_fill,
            ),
        );

        let mut logs = VecDeque::new();
        logs.push_back("アプリケーションを起動しました".to_string());
        if let Some(error) = initial_scene_error {
            eprintln!("シーン記述のエラー（監視を継続し、前回表示用のシーンを表示）: {error}");
            logs.push_back(format!("シーン記述のエラー: {error}"));
        }
        if let Some(error) = startup_error {
            eprintln!("起動時のシーンファイルを開けません: {error}");
            logs.push_back(format!("起動時のシーンファイルを開けません: {error}"));
        }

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
        let (present_bind_group_layout, present_pipeline) =
            wgpu_layer::create_present_pipeline(&device, config.format);
        let frame_targets = wgpu_layer::SceneFrameTargets::new(
            &device,
            &queue,
            config.width,
            initial_scene_view_height,
            config.width,
            initial_scene_view_height,
            config.format,
            &layout,
            &present_bind_group_layout,
            &resolution,
            &glyph_view,
            &glyph_sampler,
        );
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("SDF pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader_source =
            shader::compose(&scene_function, &scene_function).expect("compose WESL shader");
        let pipeline =
            wgpu_layer::create_pipeline(&device, config.format, &pipeline_layout, &shader_source);
        let egui_ctx = egui::Context::default();
        // Wayland may not report a system theme; prefer a usable light default there.
        egui_ctx.options_mut(|options| options.fallback_theme = egui::Theme::Light);
        egui_layer::install_japanese_font(&egui_ctx);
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
            scene_bind_group_layout: layout,
            present_bind_group_layout,
            present_pipeline,
            frame_targets,
            _glyph_texture: glyph_texture,
            glyph_view,
            glyph_sampler,
            resolution,
            surface,
            queue,
            device,
            config,
            logs,
            scene_view_height: initial_scene_view_height,
            scene_input,
            welcome_open,
            file_drop_hovered: false,
            file_dialog_busy: false,
            export_busy: false,
            export_progress: None,
            export_progress_percent: 0,
            event_loop_proxy,
            scene,
            current_functions: scene_function,
            morph_started: Instant::now(),
            morph_duration: Duration::from_millis(100),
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
            orbit_samples: VecDeque::new(),
            orbit_input_distance: 0.0,
            zoom_velocity: 0.0,
            last_zoom_input: None,
            zoom_samples: VecDeque::new(),
            touch_points: BTreeMap::new(),
            touch_gesture: TouchGesture::Idle,
            touch_pinch_distance: 0.0,
            touch_started_at: None,
            touch_start_position: [0.0; 2],
            touch_moved: false,
            touch_pan_armed_at: None,
            last_frame: Instant::now(),
            camera_target: initial_camera,
            held_camera_keys: HashSet::new(),
            keyboard_camera_suppressed: false,
            wgpu_frames: 0,
            fps_updated_at: Instant::now(),
            next_fps_update_at: Instant::now() + Duration::from_millis(250),
            fps: 0.0,
            fps_limit: 60,
            render_resolution_percent: 50,
            preview_valid: false,
            full_resolution_valid: false,
            quality_fade_started: None,
            capture_pending: false,
            export_format: mesh::ExportFormat::Stl,
            export_path: None,
            scene_revision: 0,
            next_frame_at: Instant::now(),
            fps_refresh_only: false,
            redraw_requested: true,
            animation_active: false,
            animation_started: Instant::now(),
            modifiers: ModifiersState::empty(),
            window,
            #[cfg(target_os = "windows")]
            windows_borderless_restore: None,
            #[cfg(target_os = "windows")]
            windows_ptp_momentum_seen: false,
            #[cfg(target_os = "macos")]
            macos_trackpad_scroll_active: false,
            #[cfg(target_os = "macos")]
            macos_trackpad_native_momentum: false,
        }
    }

    fn reload_scene_if_changed(&mut self) {
        if self.last_reload_check.elapsed() < Duration::from_millis(200) {
            return;
        }
        self.last_reload_check = Instant::now();
        let source = match self.scene_input.poll_update() {
            Ok(Some(source)) => source,
            Ok(None) => return,
            Err(error) => {
                eprintln!("{error}");
                self.push_log(&error);
                return;
            }
        };
        match rhai_scene::compile(&source) {
            Ok(scene) => {
                let scene_function = scene.wgsl();
                let shader_source = match shader::compose(&self.current_functions, &scene_function)
                {
                    Ok(source) => source,
                    Err(error) => {
                        eprintln!("WESLシェーダーの生成に失敗: {error}");
                        self.push_log(&format!("WESLシェーダーの生成に失敗: {error}"));
                        return;
                    }
                };
                self.pipeline = wgpu_layer::create_pipeline(
                    &self.device,
                    self.config.format,
                    &self.pipeline_layout,
                    &shader_source,
                );
                self.current_functions = scene_function;
                self.scene = scene;
                self.scene_revision = self.scene_revision.wrapping_add(1);
                self.camera.morph = 0.0;
                self.morph_started = Instant::now();
                self.update_camera();
                let message = format!("{}を再読み込みしました", self.scene_input.display_name());
                eprintln!("{message}");
                self.push_log(&message);
            }
            Err(error) => {
                eprintln!("シーン記述のエラー（前回の表示を維持）: {error}");
                self.push_log(&format!("シーン記述のエラー: {error}"));
            }
        }
    }

    fn install_scene_input(&mut self, scene_input: io::SceneInput) {
        self.scene_input = scene_input;
        self.export_path = None;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        self.welcome_open = false;
        let message = format!("{}の監視を開始しました", self.scene_input.display_name());
        eprintln!("{message}");
        self.push_log(&message);

        let source = self.scene_input.initial_source().to_owned();
        let scene = match rhai_scene::compile(&source) {
            Ok(scene) => scene,
            Err(error) => {
                eprintln!("シーン記述のエラー（前回の表示を維持）: {error}");
                self.push_log(&format!("シーン記述のエラー: {error}"));
                return;
            }
        };
        let scene_function = scene.wgsl();
        let shader_source = match shader::compose(&self.current_functions, &scene_function) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("WESLシェーダーの生成に失敗: {error}");
                self.push_log(&format!("WESLシェーダーの生成に失敗: {error}"));
                return;
            }
        };
        self.pipeline = wgpu_layer::create_pipeline(
            &self.device,
            self.config.format,
            &self.pipeline_layout,
            &shader_source,
        );
        self.current_functions = scene_function;
        self.scene = scene;
        self.fit_camera_to_scene();
        self.camera_target = self.camera;
        self.held_camera_keys.clear();
        self.keyboard_camera_suppressed = false;
        self.camera.morph = 0.0;
        self.morph_started = Instant::now();
        self.update_camera();
    }

    fn open_external_editor(&mut self, path: &std::path::Path) {
        match editor::open_scene(path) {
            Ok(Some(executable)) => {
                let message = format!("外部エディタを起動しました: {executable}");
                eprintln!("{message}");
                self.push_log(&message);
            }
            Ok(None) => {}
            Err(error) => {
                eprintln!("{error}");
                self.push_log(&error);
            }
        }
    }

    fn launch_scene_dialog(&mut self, action: egui_layer::WelcomeAction) {
        if self.file_dialog_busy {
            return;
        }
        let dialog: std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Option<io::SceneInput>, String>> + Send>,
        > = match action {
            egui_layer::WelcomeAction::Open => Box::pin(io::choose_scene_file()),
            egui_layer::WelcomeAction::New => Box::pin(io::create_scene_file(&self.scene_input)),
        };
        self.file_dialog_busy = true;
        let proxy = self.event_loop_proxy.clone();
        std::thread::spawn(move || {
            let result = pollster::block_on(dialog);
            let _ = proxy.send_event(UserEvent::SceneDialogFinished(result));
        });
    }

    fn open_scene_dialog(&mut self) {
        self.launch_scene_dialog(egui_layer::WelcomeAction::Open);
    }

    fn complete_scene_dialog(&mut self, result: Result<Option<io::SceneInput>, String>) {
        self.file_dialog_busy = false;
        match result {
            Ok(Some(scene_input)) => self.install_scene_input(scene_input),
            Ok(None) => {}
            Err(error) => {
                eprintln!("シーンファイルの操作に失敗: {error}");
                self.push_log(&format!("シーンファイルの操作に失敗: {error}"));
            }
        }
        self.redraw_requested = true;
        self.fps_refresh_only = false;
        self.window.request_redraw();
    }

    fn compact_morph_pipeline(&mut self) {
        let shader_source = shader::compose(&self.current_functions, &self.current_functions)
            .expect("compose settled scene shader");
        self.pipeline = wgpu_layer::create_pipeline(
            &self.device,
            self.config.format,
            &self.pipeline_layout,
            &shader_source,
        );
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        let scene_height = self.scene_view_height.min(height).max(1);
        self.recreate_frame_targets(width, scene_height);
        let (render_width, render_height) = self.render_dimensions(width, scene_height);
        self.queue.write_buffer(
            &self.resolution,
            0,
            &wgpu_layer::camera_bytes(
                render_width,
                render_height,
                width,
                scene_height,
                self.camera,
                self.show_guides,
                self.animation_started.elapsed().as_secs_f32(),
                self.egui_ctx.global_style().visuals.panel_fill,
            ),
        );
        self.redraw_requested = true;
        self.fps_refresh_only = false;
    }

    fn update_camera(&mut self) {
        self.preview_valid = false;
        self.full_resolution_valid = false;
        self.quality_fade_started = None;
        let (render_width, render_height) = self.render_dimensions(
            self.config.width,
            self.scene_view_height.min(self.config.height).max(1),
        );
        self.queue.write_buffer(
            &self.resolution,
            0,
            &wgpu_layer::camera_bytes(
                render_width,
                render_height,
                self.config.width,
                self.scene_view_height.min(self.config.height).max(1),
                self.camera,
                self.show_guides,
                self.animation_started.elapsed().as_secs_f32(),
                self.egui_ctx.global_style().visuals.panel_fill,
            ),
        );
        self.redraw_requested = true;
        self.fps_refresh_only = false;
    }

    fn recreate_frame_targets(&mut self, width: u32, height: u32) {
        let (preview_width, preview_height) = self.render_dimensions(width, height);
        self.frame_targets = wgpu_layer::SceneFrameTargets::new(
            &self.device,
            &self.queue,
            width,
            height,
            preview_width,
            preview_height,
            self.config.format,
            &self.scene_bind_group_layout,
            &self.present_bind_group_layout,
            &self.resolution,
            &self.glyph_view,
            &self.glyph_sampler,
        );
        self.full_resolution_valid = false;
        self.preview_valid = false;
        self.quality_fade_started = None;
    }

    fn render_dimensions(&self, width: u32, height: u32) -> (u32, u32) {
        let percent = self.render_resolution_percent.clamp(20, 100);
        (
            width.saturating_mul(percent).div_ceil(100).max(1),
            height.saturating_mul(percent).div_ceil(100).max(1),
        )
    }

    fn fit_camera_to_scene(&mut self) {
        let (minimum, maximum) = self.scene.bounds();
        self.camera.target = std::array::from_fn(|axis| (minimum[axis] + maximum[axis]) * 0.5);
        let scene_size = (0..3)
            .map(|axis| maximum[axis] - minimum[axis])
            .fold(REFERENCE_CUBE_SIZE_MM, f32::max);
        let scene_height = self.scene_view_height.min(self.config.height).max(1);
        self.camera.distance = wgpu_layer::fit_distance_for_cube(
            self.camera,
            self.config.width,
            scene_height,
            scene_size,
            0.72,
        );
        let focal_scale = 1.0 / (self.camera.fov_degrees.to_radians() * 0.5).tan();
        self.camera.ortho_half_height = self.camera.distance / focal_scale;
        self.camera.morph = 1.0;
        self.reset_camera = self.camera;
        self.camera_target = self.camera;
    }

    fn cancel_camera_inertia(&mut self) {
        self.orbit_velocity = [0.0; 2];
        self.zoom_velocity = 0.0;
        self.orbit_samples.clear();
        self.orbit_input_distance = 0.0;
        self.last_orbit_input = None;
        self.zoom_samples.clear();
        self.last_zoom_input = None;
    }

    fn sync_camera_target_to_actual(&mut self) {
        self.camera_target = self.camera;
    }

    fn interrupt_keyboard_camera_motion(&mut self) {
        self.sync_camera_target_to_actual();
        self.cancel_camera_inertia();
        if !self.held_camera_keys.is_empty() {
            self.keyboard_camera_suppressed = true;
        }
    }

    fn prepare_pointer_camera_delta(&mut self) {
        self.sync_camera_target_to_actual();
        self.orbit_velocity = [0.0; 2];
        self.zoom_velocity = 0.0;
        if !self.held_camera_keys.is_empty() {
            self.keyboard_camera_suppressed = true;
        }
    }

    fn camera_following(&self) -> bool {
        let yaw_error = shortest_angle(self.camera.yaw, self.camera_target.yaw).abs();
        let pitch_error = (self.camera.pitch - self.camera_target.pitch).abs();
        let position_error = (0..3)
            .map(|axis| (self.camera.target[axis] - self.camera_target.target[axis]).powi(2))
            .sum::<f32>()
            .sqrt();
        let current_scale = if self.camera.orthographic {
            self.camera.ortho_half_height
        } else {
            self.camera.distance
        };
        let target_scale = if self.camera_target.orthographic {
            self.camera_target.ortho_half_height
        } else {
            self.camera_target.distance
        };
        yaw_error > CAMERA_SETTLE_ANGLE
            || pitch_error > CAMERA_SETTLE_ANGLE
            || position_error > CAMERA_SETTLE_POSITION_MM
            || (current_scale.ln() - target_scale.ln()).abs() > CAMERA_SETTLE_LOG_SCALE
    }

    fn camera_interaction_active(&self) -> bool {
        self.animation_active
            || self.camera.morph < 1.0
            || self.camera_following()
            || (!self.keyboard_camera_suppressed && !self.held_camera_keys.is_empty())
            || self.orbit_velocity[0].abs() >= ORBIT_INERTIA_STOP_SPEED
            || self.orbit_velocity[1].abs() >= ORBIT_INERTIA_STOP_SPEED
            || self.zoom_velocity.abs() >= ZOOM_INERTIA_STOP_SPEED
    }

    fn record_orbit_sample(&mut self, at: Instant, delta: [f32; 2], elapsed: f32) {
        while self.orbit_samples.front().is_some_and(|(sample_at, _, _)| {
            at.duration_since(*sample_at) > ORBIT_INERTIA_SAMPLE_WINDOW
        }) {
            self.orbit_samples.pop_front();
        }
        self.orbit_samples.push_back((
            at,
            delta,
            elapsed.clamp(0.001, ORBIT_INERTIA_SAMPLE_WINDOW.as_secs_f32()),
        ));
        self.orbit_input_distance += delta[0].hypot(delta[1]) / 0.008;
        self.last_orbit_input = Some(at);
    }

    fn start_orbit_inertia(&mut self, at: Instant) {
        self.orbit_velocity = [0.0; 2];
        if self.orbit_input_distance < MIN_ORBIT_INERTIA_INPUT_PIXELS
            || self.orbit_samples.is_empty()
        {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
            self.last_orbit_input = None;
            return;
        }
        while self.orbit_samples.front().is_some_and(|(sample_at, _, _)| {
            at.duration_since(*sample_at) > ORBIT_INERTIA_SAMPLE_WINDOW
        }) {
            self.orbit_samples.pop_front();
        }
        let Some((first_at, _, first_elapsed)) = self.orbit_samples.front().copied() else {
            self.orbit_input_distance = 0.0;
            self.last_orbit_input = None;
            return;
        };
        let total = self
            .orbit_samples
            .iter()
            .fold([0.0_f32; 2], |mut total, (_, delta, _)| {
                total[0] += delta[0];
                total[1] += delta[1];
                total
            });
        let duration = (at.duration_since(first_at).as_secs_f32() + first_elapsed)
            .clamp(0.016, ORBIT_INERTIA_SAMPLE_WINDOW.as_secs_f32());
        self.orbit_velocity = [
            (total[0] / duration).clamp(-8.0, 8.0),
            (total[1] / duration).clamp(-8.0, 8.0),
        ];
        self.orbit_samples.clear();
        self.orbit_input_distance = 0.0;
        self.last_orbit_input = None;
    }

    fn record_zoom_sample(&mut self, at: Instant, log_delta: f32, elapsed: f32) {
        while self.zoom_samples.front().is_some_and(|(sample_at, _, _)| {
            at.duration_since(*sample_at) > ORBIT_INERTIA_SAMPLE_WINDOW
        }) {
            self.zoom_samples.pop_front();
        }
        self.zoom_samples.push_back((
            at,
            log_delta,
            elapsed.clamp(0.001, ORBIT_INERTIA_SAMPLE_WINDOW.as_secs_f32()),
        ));
        self.last_zoom_input = Some(at);
    }

    fn start_zoom_inertia(&mut self, at: Instant) {
        self.zoom_velocity = 0.0;
        while self.zoom_samples.front().is_some_and(|(sample_at, _, _)| {
            at.duration_since(*sample_at) > ORBIT_INERTIA_SAMPLE_WINDOW
        }) {
            self.zoom_samples.pop_front();
        }
        let Some((first_at, _, first_elapsed)) = self.zoom_samples.front().copied() else {
            self.last_zoom_input = None;
            return;
        };
        let total = self
            .zoom_samples
            .iter()
            .map(|(_, delta, _)| delta)
            .sum::<f32>();
        let duration = (at.duration_since(first_at).as_secs_f32() + first_elapsed)
            .clamp(0.016, ORBIT_INERTIA_SAMPLE_WINDOW.as_secs_f32());
        let velocity = (total / duration).clamp(-4.0, 4.0);
        if velocity.abs() >= ZOOM_INERTIA_STOP_SPEED {
            self.zoom_velocity = velocity;
        }
        self.zoom_samples.clear();
        self.last_zoom_input = None;
    }

    fn apply_held_camera_keys(&mut self, dt: f32) {
        if self.keyboard_camera_suppressed || self.held_camera_keys.is_empty() || dt <= 0.0 {
            return;
        }
        let key_down = |key| self.held_camera_keys.contains(&key);
        let orbit_yaw =
            key_down(CameraKey::OrbitRight) as i32 - key_down(CameraKey::OrbitLeft) as i32;
        let orbit_pitch =
            key_down(CameraKey::OrbitDown) as i32 - key_down(CameraKey::OrbitUp) as i32;
        self.camera_target.yaw += orbit_yaw as f32 * KEYBOARD_ORBIT_SPEED * dt;
        self.camera_target.pitch = (self.camera_target.pitch
            + orbit_pitch as f32 * KEYBOARD_ORBIT_SPEED * dt)
            .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);

        let horizontal = key_down(CameraKey::PanRight) as i32 - key_down(CameraKey::PanLeft) as i32;
        let forward =
            key_down(CameraKey::PanForward) as i32 - key_down(CameraKey::PanBackward) as i32;
        let vertical = key_down(CameraKey::Raise) as i32 - key_down(CameraKey::Lower) as i32;
        let pan_length = ((horizontal * horizontal + forward * forward) as f32).sqrt();
        if pan_length > 0.0 || vertical != 0 {
            let scale = if self.camera_target.orthographic {
                self.camera_target.ortho_half_height
            } else {
                self.camera_target.distance
            };
            let step = scale * KEYBOARD_PAN_SCALE_SPEED * dt / pan_length.max(1.0);
            let (right, _) = self.camera_target.screen_axes();
            let (sin_yaw, cos_yaw) = self.camera_target.yaw.sin_cos();
            let forward_axis = [-cos_yaw, -sin_yaw, 0.0];
            for axis in 0..2 {
                self.camera_target.target[axis] +=
                    (right[axis] * horizontal as f32 + forward_axis[axis] * forward as f32) * step;
            }
            self.camera_target.target[2] += vertical as f32 * scale * KEYBOARD_PAN_SCALE_SPEED * dt;
        }

        let zoom = key_down(CameraKey::ZoomOut) as i32 - key_down(CameraKey::ZoomIn) as i32;
        if zoom != 0 {
            let factor = (zoom as f32 * KEYBOARD_ZOOM_LOG_SPEED * dt).exp();
            if self.camera_target.orthographic {
                self.camera_target.ortho_half_height = (self.camera_target.ortho_half_height
                    * factor)
                    .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            } else {
                self.camera_target.distance = (self.camera_target.distance * factor)
                    .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            }
        }
    }

    fn capture_viewport_to_clipboard(&mut self) {
        self.capture_pending = true;
        self.redraw_requested = true;
        self.fps_refresh_only = false;
        self.window.request_redraw();
    }

    fn copy_full_resolution_to_clipboard(&mut self) {
        let width = self.config.width;
        let height = self.scene_view_height.min(self.config.height).max(1);
        match capture::read_texture_rgba(
            &self.device,
            &self.queue,
            self.frame_targets
                .texture(wgpu_layer::SceneTarget::FullResolution),
            width,
            height,
            self.config.format,
        )
        .and_then(|rgba| io::copy_image_to_clipboard(&rgba, width, height))
        {
            Ok(()) => self.push_log("3Dビューをクリップボードへコピーしました"),
            Err(error) => {
                eprintln!("キャプチャに失敗: {error}");
                self.push_log(&format!("キャプチャに失敗: {error}"));
            }
        }
    }

    fn pan_by_pixels(&mut self, dx: f32, dy: f32) {
        self.prepare_pointer_camera_delta();
        let (right, up) = self.camera.screen_axes();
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

    fn handle_touch(&mut self, touch: Touch) {
        let position = [touch.location.x, touch.location.y];
        let now = Instant::now();

        match touch.phase {
            TouchPhase::Started => {
                if self.touch_points.is_empty() {
                    if self.egui_ctx.is_pointer_over_egui() {
                        return;
                    }
                    self.interrupt_keyboard_camera_motion();
                    let pan_armed = self
                        .touch_pan_armed_at
                        .is_some_and(|time| now.duration_since(time) <= Duration::from_millis(800));
                    self.touch_pan_armed_at = None;
                    self.touch_gesture = if pan_armed {
                        TouchGesture::Pan
                    } else {
                        TouchGesture::Orbit
                    };
                    self.touch_started_at = Some(now);
                    self.touch_start_position = position;
                    self.touch_moved = false;
                    self.dragging = self.touch_gesture == TouchGesture::Orbit;
                    self.panning = self.touch_gesture == TouchGesture::Pan;
                    self.last_cursor = Some((position[0], position[1]));
                    self.last_cursor_at = Some(now);
                    self.cancel_camera_inertia();
                } else if self.touch_points.len() == 1 {
                    self.interrupt_keyboard_camera_motion();
                    self.dragging = false;
                    self.panning = false;
                    self.touch_gesture = TouchGesture::Pinch;
                    self.touch_moved = true;
                    self.touch_pinch_distance = 0.0;
                }
                self.touch_points.insert(touch.id, position);
                if self.touch_gesture == TouchGesture::Pinch && self.touch_points.len() == 2 {
                    let mut points = self.touch_points.values();
                    if let (Some(a), Some(b)) = (points.next(), points.next()) {
                        self.touch_pinch_distance = (a[0] - b[0]).hypot(a[1] - b[1]);
                    }
                }
            }
            TouchPhase::Moved => {
                let Some(previous) = self.touch_points.insert(touch.id, position) else {
                    return;
                };
                match self.touch_gesture {
                    TouchGesture::Orbit | TouchGesture::Pan if self.touch_points.len() == 1 => {
                        let dx = (position[0] - previous[0]) as f32;
                        let dy = (position[1] - previous[1]) as f32;
                        let from_start = (position[0] - self.touch_start_position[0])
                            .hypot(position[1] - self.touch_start_position[1]);
                        self.touch_moved |= from_start >= 3.0;
                        if self.touch_moved && dx.hypot(dy) >= 0.5 {
                            if self.touch_gesture == TouchGesture::Orbit {
                                let elapsed = self
                                    .last_cursor_at
                                    .map(|last| now.duration_since(last).as_secs_f32().max(0.001))
                                    .unwrap_or(0.016);
                                self.orbit_by_pixels(dx, dy, elapsed);
                            } else {
                                self.pan_by_pixels(dx, dy);
                            }
                        }
                        self.last_cursor_at = Some(now);
                    }
                    TouchGesture::Pinch if self.touch_points.len() == 2 => {
                        let mut points = self.touch_points.values();
                        if let (Some(a), Some(b)) = (points.next(), points.next()) {
                            let distance = (a[0] - b[0]).hypot(a[1] - b[1]);
                            if self.touch_pinch_distance > 0.0 && distance > 0.0 {
                                let log_delta = -(distance / self.touch_pinch_distance).ln() as f32;
                                if log_delta.is_finite() && log_delta.abs() >= 0.002 {
                                    let elapsed = self
                                        .last_zoom_input
                                        .map(|last| now.duration_since(last).as_secs_f32())
                                        .unwrap_or(0.016);
                                    self.zoom_by_log_gesture(
                                        (log_delta * 0.25).clamp(-0.25, 0.25),
                                        now,
                                        elapsed,
                                    );
                                }
                            }
                            self.touch_pinch_distance = distance;
                        }
                    }
                    _ => {}
                }
            }
            TouchPhase::Ended => {
                self.touch_points.remove(&touch.id);
                if self.touch_gesture == TouchGesture::Pinch {
                    self.start_zoom_inertia(now);
                }
                if self.touch_points.is_empty() {
                    if self.touch_gesture == TouchGesture::Orbit {
                        self.start_orbit_inertia(now);
                    }
                    let was_tap = self.touch_gesture == TouchGesture::Orbit
                        && !self.touch_moved
                        && self.touch_started_at.is_some_and(|start| {
                            now.duration_since(start) < Duration::from_millis(500)
                        });
                    self.touch_pan_armed_at = was_tap.then_some(now);
                    self.touch_gesture = TouchGesture::Idle;
                    self.touch_started_at = None;
                    self.dragging = false;
                    self.panning = false;
                    self.last_cursor = None;
                    self.last_cursor_at = None;
                } else {
                    self.touch_gesture = TouchGesture::Idle;
                    self.dragging = false;
                    self.panning = false;
                    self.touch_pan_armed_at = None;
                }
            }
            TouchPhase::Cancelled => {
                self.touch_points.remove(&touch.id);
                self.touch_gesture = TouchGesture::Idle;
                self.touch_started_at = None;
                self.touch_pan_armed_at = None;
                self.dragging = false;
                self.panning = false;
                self.last_cursor = None;
                self.last_cursor_at = None;
                self.cancel_camera_inertia();
            }
        }
    }

    fn set_fov_degrees(&mut self, requested: f32) {
        self.camera.fov_degrees = requested.clamp(1.0, 120.0);
        self.camera_target.fov_degrees = self.camera.fov_degrees;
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
        self.camera_target.orthographic = self.camera.orthographic;
        self.camera_target.distance = self.camera.distance;
        self.camera_target.ortho_half_height = self.camera.ortho_half_height;
        self.update_camera();
    }

    fn set_camera_view(&mut self, view: CameraView) {
        self.camera_target = self.camera;
        let (yaw, pitch) = match view {
            CameraView::PositiveX => (0.0, 0.0),
            CameraView::NegativeX => (std::f32::consts::PI, 0.0),
            CameraView::PositiveY => (std::f32::consts::FRAC_PI_2, 0.0),
            CameraView::NegativeY => (-std::f32::consts::FRAC_PI_2, 0.0),
            CameraView::PositiveZ => (self.camera.yaw, MAX_CAMERA_PITCH),
            CameraView::NegativeZ => (self.camera.yaw, -MAX_CAMERA_PITCH),
        };
        self.camera_target.yaw = self.camera.yaw + shortest_angle(self.camera.yaw, yaw);
        self.camera_target.pitch = pitch;
        self.cancel_camera_inertia();
        self.update_camera();
    }

    fn animate_camera_to(&mut self, target: Camera) {
        self.cancel_camera_inertia();
        self.camera_target = target;
        self.camera.orthographic = target.orthographic;
        self.camera.fov_degrees = target.fov_degrees;
        self.update_camera();
    }

    fn zoom_by_log(&mut self, log_delta: f32) {
        self.interrupt_keyboard_camera_motion();
        self.apply_zoom_delta(log_delta, None);
    }

    fn zoom_by_log_gesture(&mut self, log_delta: f32, at: Instant, elapsed: f32) {
        self.prepare_pointer_camera_delta();
        self.apply_zoom_delta(log_delta, Some((at, elapsed)));
    }

    fn apply_zoom_delta(&mut self, log_delta: f32, sample: Option<(Instant, f32)>) {
        if self.camera.orthographic {
            self.camera.ortho_half_height = (self.camera.ortho_half_height * log_delta.exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
        } else {
            self.camera.distance = (self.camera.distance * log_delta.exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
        }
        if let Some((at, elapsed)) = sample {
            self.record_zoom_sample(at, log_delta, elapsed);
        } else {
            self.zoom_samples.clear();
            self.last_zoom_input = None;
        }
        self.sync_camera_target_to_actual();
        self.update_camera();
    }

    fn orbit_by_pixels(&mut self, dx: f32, dy: f32, elapsed: f32) {
        let now = Instant::now();
        if self
            .last_orbit_input
            .is_none_or(|last| now.duration_since(last) > Duration::from_millis(250))
        {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
        }
        self.prepare_pointer_camera_delta();
        self.camera.yaw -= dx * 0.008;
        self.camera.pitch =
            (self.camera.pitch + dy * 0.008).clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        self.record_orbit_sample(now, [-dx * 0.008, dy * 0.008], elapsed);
        self.update_camera();
    }

    #[cfg(target_os = "macos")]
    fn orbit_by_trackpad_points(&mut self, dx: f32, dy: f32) {
        const TRACKPAD_RADIANS_PER_POINT: f32 = 0.002;
        let now = Instant::now();
        let elapsed = self
            .last_orbit_input
            .map(|last| now.duration_since(last).as_secs_f32().clamp(0.001, 0.1))
            .unwrap_or(0.016);
        if self
            .last_orbit_input
            .is_none_or(|last| now.duration_since(last) > Duration::from_millis(250))
        {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
        }
        self.prepare_pointer_camera_delta();
        self.camera.yaw -= dx * TRACKPAD_RADIANS_PER_POINT;
        self.camera.pitch = (self.camera.pitch + dy * TRACKPAD_RADIANS_PER_POINT)
            .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        self.record_orbit_sample(
            now,
            [
                -dx * TRACKPAD_RADIANS_PER_POINT,
                dy * TRACKPAD_RADIANS_PER_POINT,
            ],
            elapsed,
        );
        self.update_camera();
    }

    #[cfg(target_os = "windows")]
    fn orbit_by_windows_trackpad_points(
        &mut self,
        dx: f32,
        dy: f32,
        at: Instant,
        sample_inertia: bool,
    ) {
        const TRACKPAD_RADIANS_PER_POINT: f32 = 0.002;
        if self
            .last_orbit_input
            .is_none_or(|last| at.duration_since(last) > Duration::from_millis(250))
        {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
        }
        let elapsed = self
            .last_orbit_input
            .map(|last| at.duration_since(last).as_secs_f32().clamp(0.01, 0.1))
            .unwrap_or(0.05);
        self.prepare_pointer_camera_delta();
        self.camera.yaw -= dx * TRACKPAD_RADIANS_PER_POINT;
        self.camera.pitch = (self.camera.pitch + dy * TRACKPAD_RADIANS_PER_POINT)
            .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        if sample_inertia {
            self.record_orbit_sample(
                at,
                [
                    -dx * TRACKPAD_RADIANS_PER_POINT,
                    dy * TRACKPAD_RADIANS_PER_POINT,
                ],
                elapsed,
            );
        } else {
            self.orbit_samples.clear();
            self.orbit_input_distance = 0.0;
            self.last_orbit_input = None;
        }
        self.update_camera();
    }

    fn render(&mut self) {
        self.redraw_requested = false;
        self.advance_camera();
        if self.animation_active {
            self.update_camera();
        }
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
        let mut welcome_action = None;
        let export_progress = self
            .export_progress
            .as_ref()
            .map(|progress| progress.load(Ordering::Relaxed) as f32 / 1000.0);
        let mut output = self.egui_ctx.run_ui(raw_input, |ui| {
            (scene_height_points, panel_actions) = egui_layer::show_log_panel(
                ui,
                self.fps,
                self.fps_limit,
                self.render_resolution_percent,
                export_progress,
                &self.logs,
                self.camera,
                self.show_guides,
                self.export_format,
            );
            if self.show_guides {
                panel_actions.camera_view = egui_layer::show_camera_indicator(
                    &self.egui_ctx,
                    scene_height_points,
                    self.camera,
                );
            }
            welcome_action = egui_layer::show_welcome_dialog(
                &self.egui_ctx,
                &mut self.welcome_open,
                self.file_dialog_busy,
            );
            if self.file_drop_hovered {
                egui_layer::show_file_drop_overlay(&self.egui_ctx);
            }
        });
        if let Some(action) = welcome_action {
            self.launch_scene_dialog(action);
        }
        let scene_view_height = (scene_height_points * output.pixels_per_point)
            .round()
            .clamp(1.0, self.config.height as f32) as u32;
        if scene_view_height != self.scene_view_height {
            self.scene_view_height = scene_view_height;
            self.recreate_frame_targets(self.config.width, scene_view_height);
            self.update_camera();
        }
        if panel_actions.reset_camera {
            self.interrupt_keyboard_camera_motion();
            self.animate_camera_to(self.reset_camera);
        }
        if let Some(fps_limit) = panel_actions.fps_limit {
            self.fps_limit = fps_limit;
            self.next_frame_at = Instant::now();
            self.redraw_requested = true;
        }
        if let Some(percent) = panel_actions.render_resolution_percent {
            if self.render_resolution_percent != percent {
                self.render_resolution_percent = percent;
                self.recreate_frame_targets(
                    self.config.width,
                    self.scene_view_height.min(self.config.height).max(1),
                );
                self.update_camera();
            }
        }
        if let Some(fov_degrees) = panel_actions.fov_degrees {
            self.interrupt_keyboard_camera_motion();
            self.set_fov_degrees(fov_degrees);
        }
        if let Some(orthographic) = panel_actions.orthographic {
            if self.camera.orthographic != orthographic {
                self.interrupt_keyboard_camera_motion();
                self.toggle_projection();
            }
        }
        if let Some(show_guides) = panel_actions.show_guides {
            self.show_guides = show_guides;
            self.update_camera();
        }
        if let Some(view) = panel_actions.camera_view {
            self.interrupt_keyboard_camera_motion();
            self.set_camera_view(view);
        }
        if let Some(format) = panel_actions.export_format {
            self.export_format = format;
        }
        let scene_output_height = self.scene_view_height.min(self.config.height).max(1);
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
        let interaction_active = self.camera_interaction_active();
        let scene_target = if self.capture_pending {
            Some(wgpu_layer::SceneTarget::FullResolution)
        } else if !self.preview_valid {
            Some(wgpu_layer::SceneTarget::Preview)
        } else if !interaction_active && !self.full_resolution_valid {
            Some(wgpu_layer::SceneTarget::FullResolution)
        } else {
            None
        };
        let count_frame = !self.fps_refresh_only;
        let (scene_width, scene_height) = match scene_target {
            Some(wgpu_layer::SceneTarget::FullResolution) => {
                (self.config.width, scene_output_height)
            }
            Some(wgpu_layer::SceneTarget::Preview) => {
                self.render_dimensions(self.config.width, scene_output_height)
            }
            None => (1, 1),
        };
        if let Some(target) = scene_target {
            self.queue.write_buffer(
                &self.resolution,
                0,
                &wgpu_layer::camera_bytes(
                    scene_width,
                    scene_height,
                    self.config.width,
                    scene_output_height,
                    self.camera,
                    self.show_guides,
                    self.animation_started.elapsed().as_secs_f32(),
                    self.egui_ctx.global_style().visuals.panel_fill,
                ),
            );
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ray-marched SDF"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.frame_targets.view(target),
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
            pass.set_bind_group(0, self.frame_targets.bind_group(), &[]);
            pass.set_viewport(0.0, 0.0, scene_width as f32, scene_height as f32, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, scene_width, scene_height);
            pass.draw(0..3, 0..1);
        }
        self.fps_refresh_only = false;
        let now = Instant::now();
        let full_resolution_blend =
            if matches!(scene_target, Some(wgpu_layer::SceneTarget::FullResolution)) {
                if self.preview_valid { 0.0 } else { 1.0 }
            } else if self.full_resolution_valid {
                self.quality_fade_started
                    .map(|started| {
                        let t = (now.duration_since(started).as_secs_f32()
                            / QUALITY_FADE_DURATION.as_secs_f32())
                        .clamp(0.0, 1.0);
                        t * t * (3.0 - 2.0 * t)
                    })
                    .unwrap_or(1.0)
            } else {
                0.0
            };
        self.frame_targets
            .set_full_resolution_blend(&self.queue, full_resolution_blend);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present SDF scene frame"),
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
            pass.set_pipeline(&self.present_pipeline);
            pass.set_bind_group(0, self.frame_targets.present_bind_group(), &[]);
            pass.set_viewport(
                0.0,
                0.0,
                self.config.width as f32,
                scene_output_height as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(0, 0, self.config.width, scene_output_height);
            pass.draw(0..3, 0..1);
        }
        if count_frame {
            self.wgpu_frames += 1;
        }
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
        match scene_target {
            Some(wgpu_layer::SceneTarget::Preview) => self.preview_valid = true,
            Some(wgpu_layer::SceneTarget::FullResolution) => {
                self.full_resolution_valid = true;
                self.quality_fade_started =
                    (self.preview_valid && !interaction_active).then(Instant::now);
            }
            None => {}
        }
        if self.capture_pending
            && matches!(scene_target, Some(wgpu_layer::SceneTarget::FullResolution))
        {
            self.capture_pending = false;
            self.copy_full_resolution_to_clipboard();
        }
        if self
            .quality_fade_started
            .is_some_and(|started| started.elapsed() >= QUALITY_FADE_DURATION)
        {
            self.quality_fade_started = None;
        }
        for id in &output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }
        output.textures_delta.clear();
        self.queue.present(frame);
    }

    fn advance_camera(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        self.apply_held_camera_keys(dt);
        let morphing = self.camera.morph < 1.0;
        if morphing {
            self.camera.morph = (now.duration_since(self.morph_started).as_secs_f32()
                / self.morph_duration.as_secs_f32())
            .clamp(0.0, 1.0);
        }
        if morphing && self.camera.morph >= 1.0 {
            self.compact_morph_pipeline();
        }
        if dt <= 0.0 {
            return;
        }
        let rotating = self.orbit_velocity[0].abs() >= ORBIT_INERTIA_STOP_SPEED
            || self.orbit_velocity[1].abs() >= ORBIT_INERTIA_STOP_SPEED;
        let zooming = self.zoom_velocity.abs() >= ZOOM_INERTIA_STOP_SPEED;
        let following = self.camera_following();
        if !rotating && !zooming && !following && !morphing {
            self.orbit_velocity = [0.0; 2];
            self.zoom_velocity = 0.0;
            return;
        }
        if rotating {
            self.camera.yaw += self.orbit_velocity[0] * dt;
            self.camera.pitch = (self.camera.pitch + self.orbit_velocity[1] * dt)
                .clamp(-MAX_CAMERA_PITCH, MAX_CAMERA_PITCH);
        }
        if zooming {
            let current_scale = if self.camera.orthographic {
                self.camera.ortho_half_height
            } else {
                self.camera.distance
            };
            let next_scale = (current_scale * (self.zoom_velocity * dt).exp())
                .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
            if (next_scale - current_scale).abs() <= f32::EPSILON {
                self.zoom_velocity = 0.0;
            } else if self.camera.orthographic {
                self.camera.ortho_half_height = next_scale;
            } else {
                self.camera.distance = next_scale;
            }
        }
        if rotating || zooming {
            // Inertia moves the actual camera; keep the follow target in lockstep
            // so it cannot pull the camera back on the next frame.
            self.sync_camera_target_to_actual();
        } else if following {
            let alpha = 1.0 - (-dt / CAMERA_FOLLOW_TIME_CONSTANT).exp();
            self.camera.yaw += shortest_angle(self.camera.yaw, self.camera_target.yaw) * alpha;
            self.camera.pitch += (self.camera_target.pitch - self.camera.pitch) * alpha;
            for axis in 0..3 {
                self.camera.target[axis] +=
                    (self.camera_target.target[axis] - self.camera.target[axis]) * alpha;
            }
            let current_scale = if self.camera.orthographic {
                self.camera.ortho_half_height
            } else {
                self.camera.distance
            };
            let target_scale = if self.camera_target.orthographic {
                self.camera_target.ortho_half_height
            } else {
                self.camera_target.distance
            };
            let next_scale =
                (current_scale.ln() + (target_scale.ln() - current_scale.ln()) * alpha).exp();
            if self.camera.orthographic {
                self.camera.ortho_half_height = next_scale;
            } else {
                self.camera.distance = next_scale;
            }
            if !self.camera_following() {
                self.camera.yaw = self.camera_target.yaw;
                self.camera.pitch = self.camera_target.pitch;
                self.camera.target = self.camera_target.target;
                self.camera.distance = self.camera_target.distance;
                self.camera.ortho_half_height = self.camera_target.ortho_half_height;
            }
        }
        let damping = (-5.0 * dt).exp();
        self.orbit_velocity[0] *= damping;
        self.orbit_velocity[1] *= damping;
        self.zoom_velocity *= damping;
        if self.orbit_velocity[0].abs() < ORBIT_INERTIA_STOP_SPEED {
            self.orbit_velocity[0] = 0.0;
        }
        if self.orbit_velocity[1].abs() < ORBIT_INERTIA_STOP_SPEED {
            self.orbit_velocity[1] = 0.0;
        }
        if self.zoom_velocity.abs() < ZOOM_INERTIA_STOP_SPEED {
            self.zoom_velocity = 0.0;
        }
        if rotating || zooming || following || morphing {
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
        if self.file_dialog_busy || self.export_busy {
            return;
        }
        let extension = match self.export_format {
            mesh::ExportFormat::Obj => "obj",
            mesh::ExportFormat::Stl => "stl",
        };
        if let Some(path) = self.export_path.clone() {
            let path = path.with_extension(extension);
            self.start_mesh_export(path);
        } else {
            self.export_mesh_as();
        }
    }

    fn export_mesh_as(&mut self) {
        if self.file_dialog_busy || self.export_busy {
            return;
        }
        let extension = match self.export_format {
            mesh::ExportFormat::Obj => "obj",
            mesh::ExportFormat::Stl => "stl",
        };
        let dialog: std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Option<PathBuf>, String>> + Send>,
        > = Box::pin(io::choose_export_file(&self.scene_input, extension));
        self.file_dialog_busy = true;
        let proxy = self.event_loop_proxy.clone();
        std::thread::spawn(move || {
            let result = pollster::block_on(dialog);
            let _ = proxy.send_event(UserEvent::ExportDialogFinished(result));
        });
    }

    fn complete_export_dialog(&mut self, result: Result<Option<PathBuf>, String>) {
        self.file_dialog_busy = false;
        match result {
            Ok(Some(path)) => self.start_mesh_export(path),
            Ok(None) => {}
            Err(error) => {
                eprintln!("エクスポート先を選択できません: {error}");
                self.push_log(&format!("エクスポート先を選択できません: {error}"));
            }
        }
        self.redraw_requested = true;
        self.fps_refresh_only = false;
        self.window.request_redraw();
    }

    fn start_mesh_export(&mut self, path: PathBuf) {
        if self.export_busy {
            return;
        }
        let format = self.export_format;
        let label = match format {
            mesh::ExportFormat::Obj => "OBJ",
            mesh::ExportFormat::Stl => "STL (binary)",
        };
        let scene = self.scene.clone();
        let scene_revision = self.scene_revision;
        let proxy = self.event_loop_proxy.clone();
        let progress = Arc::new(AtomicU32::new(0));
        self.export_progress = Some(progress.clone());
        self.export_progress_percent = 0;
        self.export_busy = true;
        self.push_log(&format!("{label}のメッシュ生成を開始しました"));
        std::thread::spawn(move || {
            let worker_progress = progress.clone();
            let mut report_progress = |value: f32| {
                let thousandths = (value.clamp(0.0, 0.99) * 1000.0).round() as u32;
                worker_progress.store(thousandths, Ordering::Relaxed);
            };
            let result = match format {
                mesh::ExportFormat::Stl => {
                    io::create_binary_output(&path).and_then(|mut output| {
                        let summary = mesh::export_stl_to_writer(
                            &scene,
                            mesh::DEFAULT_CELL_SIZE_MM,
                            &mut output,
                            &mut report_progress,
                        )?;
                        output.finish()?;
                        Ok((summary.vertices, summary.faces))
                    })
                }
                mesh::ExportFormat::Obj => {
                    io::create_binary_output(&path).and_then(|mut output| {
                        let summary = mesh::export_obj_to_writer(
                            &scene,
                            mesh::DEFAULT_CELL_SIZE_MM,
                            &mut output,
                            &mut report_progress,
                        )?;
                        output.finish()?;
                        Ok((summary.vertices, summary.faces))
                    })
                }
            };
            if result.is_ok() {
                progress.store(1000, Ordering::Relaxed);
            }
            let _ = proxy.send_event(UserEvent::MeshExportFinished {
                path,
                format,
                scene_revision,
                result,
            });
        });
    }

    fn complete_mesh_export(
        &mut self,
        path: PathBuf,
        format: mesh::ExportFormat,
        scene_revision: u64,
        result: Result<(usize, usize), String>,
    ) {
        self.export_busy = false;
        self.export_progress = None;
        self.export_progress_percent = 0;
        match result {
            Ok((vertices, faces)) => {
                if self.scene_revision == scene_revision {
                    self.export_path = Some(path.clone());
                }
                let label = match format {
                    mesh::ExportFormat::Obj => "OBJ",
                    mesh::ExportFormat::Stl => "STL (binary)",
                };
                let message = format!(
                    "{} ({label}) を出力しました（頂点 {}、三角形 {}）",
                    path.display(),
                    vertices,
                    faces
                );
                eprintln!("{message}");
                self.push_log(&message);
            }
            Err(error) => {
                eprintln!("メッシュ出力に失敗: {error}");
                self.push_log(&format!("メッシュ出力に失敗: {error}"));
            }
        }
        self.redraw_requested = true;
        self.fps_refresh_only = false;
        self.window.request_redraw();
    }
}

fn load_scene(path: &std::path::Path) -> scene::Scene {
    let source = io::read_text(path).expect("read scene");
    rhai_scene::compile(&source).expect("compile scene")
}

enum UserEvent {
    SceneDialogFinished(Result<Option<io::SceneInput>, String>),
    ExportDialogFinished(Result<Option<PathBuf>, String>),
    MeshExportFinished {
        path: PathBuf,
        format: mesh::ExportFormat,
        scene_revision: u64,
        result: Result<(usize, usize), String>,
    },
    #[cfg(target_os = "linux")]
    WaylandPinch(f32, TouchPhase),
    #[cfg(target_os = "linux")]
    ThemeChanged(desktop_theme::Scheme),
    #[cfg(target_os = "linux")]
    WaylandDndHover(bool),
    #[cfg(target_os = "linux")]
    WaylandDndDrop(Vec<PathBuf>),
    #[cfg(target_os = "macos")]
    MacOpenFiles(Vec<PathBuf>),
    #[cfg(target_os = "macos")]
    MacExport,
    #[cfg(target_os = "macos")]
    MacExportAs,
}

struct App {
    state: Option<State>,
    scene_input: Option<io::SceneInput>,
    startup_error: Option<String>,
    startup_editor_path: Option<PathBuf>,
    dropped_scene_candidates: Vec<PathBuf>,
    pending_external_open_files: Vec<PathBuf>,
    event_loop_proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    #[cfg(target_os = "linux")]
    theme_listener_started: bool,
    #[cfg(target_os = "linux")]
    wayland_input_listener_started: bool,
    #[cfg(target_os = "windows")]
    precision_touchpad: windows_ptp::PrecisionTouchpad,
    #[cfg(target_os = "macos")]
    _open_files_handler: platform::macos::open_files::OpenFilesHandler,
    #[cfg(target_os = "macos")]
    _mac_menu: Option<platform::macos::menu::MacMenu>,
}

impl App {
    fn open_received_scene(&mut self, path: PathBuf) {
        #[cfg(target_os = "macos")]
        eprintln!("[mac-open] opening scene path: {path:?}");
        if !is_rhai_scene_file(&path) {
            #[cfg(target_os = "macos")]
            eprintln!("[mac-open] ignored path with unsupported extension");
            return;
        }
        let Some(state) = &mut self.state else {
            self.pending_external_open_files.push(path);
            return;
        };
        match io::open_scene(Some(path.clone())) {
            Ok(scene_input) => {
                state.install_scene_input(scene_input);
                state.open_external_editor(&path);
                #[cfg(target_os = "macos")]
                eprintln!("[mac-open] scene opened successfully");
            }
            Err(error) => {
                eprintln!("シーンを開けません: {error}");
                state.push_log(&format!("シーンを開けません: {error}"));
                state.redraw_requested = true;
                state.fps_refresh_only = false;
                state.window.request_redraw();
            }
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_title("Trifolae"))
                .expect("create window"),
        );

        #[cfg(target_os = "windows")]
        if !self.precision_touchpad.register_window(&window) {
            eprintln!(
                "Windows Precision Touchpad APIを利用できません。通常の入力にフォールバックします"
            );
        }

        #[cfg(target_os = "linux")]
        if !self.wayland_input_listener_started
            && let (Ok(display_handle), Ok(window_handle)) =
                (window.display_handle(), window.window_handle())
            && let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(surface)) =
                (display_handle.as_raw(), window_handle.as_raw())
        {
            let proxy = self.event_loop_proxy.clone();
            match wayland_input::listen(display.display, surface.surface, move |event| {
                let user_event = match event {
                    wayland_input::Event::Capabilities { dnd, gestures } => {
                        eprintln!(
                            "Wayland入力を有効にしました (DnD: {}, ジェスチャ: {})",
                            if dnd { "有効" } else { "無効" },
                            if gestures { "有効" } else { "無効" }
                        );
                        return;
                    }
                    wayland_input::Event::Hovered(hovered) => UserEvent::WaylandDndHover(hovered),
                    wayland_input::Event::Dropped(paths) => UserEvent::WaylandDndDrop(paths),
                    wayland_input::Event::Pinch(change, phase) => {
                        UserEvent::WaylandPinch(change, phase)
                    }
                };
                let _ = proxy.send_event(user_event);
            }) {
                Ok(()) => {
                    self.wayland_input_listener_started = true;
                }
                Err(error) => eprintln!("Wayland入力を初期化できません: {error}"),
            }
        }

        let Some(scene_input) = self.scene_input.take() else {
            event_loop.exit();
            return;
        };
        self.state = Some(pollster::block_on(State::new(
            window,
            scene_input,
            self.startup_error.take(),
            self.event_loop_proxy.clone(),
        )));
        #[cfg(target_os = "macos")]
        match platform::macos::menu::MacMenu::install(self.event_loop_proxy.clone()) {
            Ok(menu) => self._mac_menu = Some(menu),
            Err(error) => eprintln!("macOSメニューを初期化できません: {error}"),
        }
        if let (Some(state), Some(path)) = (&mut self.state, self.startup_editor_path.take()) {
            state.open_external_editor(&path);
        }
        if let Some(path) = std::mem::take(&mut self.pending_external_open_files)
            .into_iter()
            .find(|path| is_rhai_scene_file(path))
        {
            self.open_received_scene(path);
        }
        #[cfg(target_os = "linux")]
        if !self.theme_listener_started {
            let proxy = self.event_loop_proxy.clone();
            desktop_theme::watch(move |scheme| {
                let _ = proxy.send_event(UserEvent::ThemeChanged(scheme));
            });
            self.theme_listener_started = true;
        }
        event_loop.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else {
            return;
        };
        let is_redraw = matches!(&event, WindowEvent::RedrawRequested);
        let is_cursor_move = matches!(&event, WindowEvent::CursorMoved { .. });
        let egui_response = state.egui_winit.on_window_event(&state.window, &event);
        #[cfg(target_os = "windows")]
        self.precision_touchpad
            .set_ui_hovered(state.egui_ctx.is_pointer_over_egui());
        if let WindowEvent::ModifiersChanged(modifiers) = &event {
            state.modifiers = modifiers.state();
            return;
        }
        if matches!(&event, WindowEvent::Focused(false)) {
            state.held_camera_keys.clear();
            state.keyboard_camera_suppressed = false;
            state.cancel_camera_inertia();
            #[cfg(target_os = "macos")]
            {
                state.macos_trackpad_scroll_active = false;
                state.macos_trackpad_native_momentum = false;
            }
            #[cfg(target_os = "windows")]
            {
                state.windows_ptp_momentum_seen = false;
            }
            state.redraw_requested = true;
            state.fps_refresh_only = false;
        }
        match &event {
            WindowEvent::HoveredFile(path) => {
                let hovered = is_rhai_scene_file(path);
                if state.file_drop_hovered != hovered {
                    state.file_drop_hovered = hovered;
                    state.redraw_requested = true;
                    state.fps_refresh_only = false;
                    state.window.request_redraw();
                }
                return;
            }
            WindowEvent::HoveredFileCancelled => {
                if state.file_drop_hovered {
                    state.file_drop_hovered = false;
                    state.redraw_requested = true;
                    state.fps_refresh_only = false;
                    state.window.request_redraw();
                }
                return;
            }
            WindowEvent::DroppedFile(path) => {
                if is_rhai_scene_file(path) {
                    self.dropped_scene_candidates.push(path.clone());
                }
                state.file_drop_hovered = false;
                state.redraw_requested = true;
                state.fps_refresh_only = false;
                state.window.request_redraw();
                return;
            }
            _ => {}
        }
        #[cfg(target_os = "linux")]
        let linux_quit_shortcut = state.modifiers.control_key()
            && matches!(
                &event,
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed
                        && event.logical_key.to_text().is_some_and(|text| {
                            text.eq_ignore_ascii_case("q") || text.eq_ignore_ascii_case("w")
                        })
            );
        #[cfg(not(target_os = "linux"))]
        let linux_quit_shortcut = false;
        if linux_quit_shortcut {
            event_loop.exit();
            return;
        }
        #[cfg(target_os = "macos")]
        let mac_fullscreen_shortcut = state.modifiers.control_key()
            && state.modifiers.super_key()
            && !state.modifiers.shift_key()
            && !state.modifiers.alt_key()
            && matches!(
                &event,
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed
                        && (event.logical_key.to_text()
                            .is_some_and(|text| text.eq_ignore_ascii_case("f"))
                            || matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyF)))
            );
        #[cfg(not(target_os = "macos"))]
        let mac_fullscreen_shortcut = false;
        #[cfg(target_os = "windows")]
        let windows_fullscreen_shortcut = !state.modifiers.control_key()
            && !state.modifiers.super_key()
            && !state.modifiers.shift_key()
            && !state.modifiers.alt_key()
            && matches!(
                &event,
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed
                        && event.logical_key == Key::Named(NamedKey::F11)
            );
        if mac_fullscreen_shortcut {
            let fullscreen = if state.window.fullscreen().is_some() {
                None
            } else {
                Some(Fullscreen::Borderless(state.window.current_monitor()))
            };
            state.window.set_fullscreen(fullscreen);
            state.redraw_requested = true;
            state.fps_refresh_only = false;
            state.window.request_redraw();
            return;
        }
        #[cfg(target_os = "windows")]
        if windows_fullscreen_shortcut {
            if let Some(restore) = state.windows_borderless_restore.take() {
                state.window.set_maximized(restore.maximized);
                state.window.set_decorations(restore.decorated);
            } else {
                state.windows_borderless_restore = Some(WindowsWindowRestore {
                    maximized: state.window.is_maximized(),
                    decorated: state.window.is_decorated(),
                });
                state.window.set_decorations(false);
                state.window.set_maximized(true);
            }
            state.redraw_requested = true;
            state.fps_refresh_only = false;
            state.window.request_redraw();
            return;
        }
        #[cfg(target_os = "macos")]
        let mac_window_shortcut = if state.modifiers.super_key()
            && !state.modifiers.control_key()
            && !state.modifiers.shift_key()
            && !state.modifiers.alt_key()
        {
            match &event {
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed =>
                {
                    event.logical_key.to_text().map(str::to_ascii_lowercase)
                }
                _ => None,
            }
        } else {
            None
        };
        #[cfg(not(target_os = "macos"))]
        let mac_window_shortcut: Option<String> = None;
        match mac_window_shortcut.as_deref() {
            Some("w") => {
                event_loop.exit();
                return;
            }
            Some("m") => {
                state.window.set_minimized(true);
                return;
            }
            _ => {}
        }
        if let WindowEvent::KeyboardInput { event, .. } = &event {
            if event.state == ElementState::Released {
                let mut changed = false;
                for key in camera_keys_released_by_event(event) {
                    changed |= state.held_camera_keys.remove(&key);
                }
                if changed {
                    if state.held_camera_keys.is_empty() {
                        state.keyboard_camera_suppressed = false;
                    }
                    state.redraw_requested = true;
                    state.fps_refresh_only = false;
                    state.window.request_redraw();
                    return;
                }
            }
            if event.state == ElementState::Pressed {
                let primary = if cfg!(target_os = "macos") {
                    state.modifiers.super_key()
                } else {
                    state.modifiers.control_key()
                };
                let shift = state.modifiers.shift_key();
                let key = event.logical_key.to_text().unwrap_or_default();
                if !egui_response.consumed
                    && !primary
                    && !state.modifiers.alt_key()
                    && !state.modifiers.super_key()
                    && let Some(camera_key) = camera_key_for_event(event, shift)
                {
                    if state.held_camera_keys.insert(camera_key) {
                        if state.held_camera_keys.len() == 1 {
                            state.sync_camera_target_to_actual();
                        }
                        state.cancel_camera_inertia();
                    }
                    state.redraw_requested = true;
                    state.fps_refresh_only = false;
                    state.window.request_redraw();
                    return;
                }
                let handled = if primary {
                    match key {
                        "0" => {
                            state.animate_camera_to(state.reset_camera);
                            true
                        }
                        "1" | "2" | "3" | "4" | "5" | "6" => {
                            let view = match key {
                                "1" => CameraView::PositiveX,
                                "2" => CameraView::PositiveY,
                                "3" => CameraView::PositiveZ,
                                "4" => CameraView::NegativeX,
                                "5" => CameraView::NegativeY,
                                _ => CameraView::NegativeZ,
                            };
                            state.set_camera_view(view);
                            true
                        }
                        "e" | "E" if shift => {
                            state.export_mesh_as();
                            true
                        }
                        "e" | "E" if !shift => {
                            state.export_mesh();
                            true
                        }
                        "o" | "O" if !shift => {
                            state.open_scene_dialog();
                            true
                        }
                        "n" | "N" if !shift => {
                            state.launch_scene_dialog(egui_layer::WelcomeAction::New);
                            true
                        }
                        "p" | "P" if !shift => {
                            state.capture_viewport_to_clipboard();
                            true
                        }
                        _ => false,
                    }
                } else if !state.modifiers.alt_key() && !state.modifiers.super_key() {
                    match &event.logical_key {
                        _ => match key.to_ascii_lowercase().as_str() {
                            "o" if !shift => {
                                state.interrupt_keyboard_camera_motion();
                                state.toggle_projection();
                                true
                            }
                            _ => false,
                        },
                    }
                } else {
                    false
                };
                if handled {
                    state.window.request_redraw();
                    return;
                }
            }
        }
        let continuing_camera_drag =
            (state.dragging || state.panning || !state.touch_points.is_empty())
                && matches!(
                    event,
                    WindowEvent::CursorMoved { .. }
                        | WindowEvent::Touch(_)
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
                    state.interrupt_keyboard_camera_motion();
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } => {
                if state.dragging {
                    state.start_orbit_inertia(Instant::now());
                }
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
                if state.panning {
                    state.interrupt_keyboard_camera_motion();
                }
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
            WindowEvent::MouseWheel { delta, phase, .. } => {
                match delta {
                    // Pixel deltas are emitted for touchpad pan on Wayland and macOS.
                    MouseScrollDelta::PixelDelta(position) => {
                        if phase == TouchPhase::Started {
                            #[cfg(target_os = "macos")]
                            {
                                if state.macos_trackpad_scroll_active {
                                    state.macos_trackpad_native_momentum = true;
                                } else {
                                    state.macos_trackpad_native_momentum = false;
                                }
                                state.macos_trackpad_scroll_active = true;
                            }
                            state.interrupt_keyboard_camera_motion();
                        }
                        (|| {
                            #[cfg(target_os = "macos")]
                            {
                                // winit converts NSEvent's logical deltas to physical pixels.
                                let scale = state.window.scale_factor() as f32;
                                let (dx, dy) =
                                    (position.x as f32 / scale, position.y as f32 / scale);
                                if dx.hypot(dy) >= 0.5 {
                                    state.orbit_by_trackpad_points(dx, dy);
                                }
                            }
                            #[cfg(not(target_os = "macos"))]
                            {
                                let (dx, dy) = (position.x as f32, position.y as f32);
                                if dx.hypot(dy) >= 0.5 {
                                    let now = Instant::now();
                                    let elapsed = state
                                        .last_orbit_input
                                        .map(|last| {
                                            now.duration_since(last).as_secs_f32().clamp(0.001, 0.1)
                                        })
                                        .unwrap_or(0.016);
                                    state.orbit_by_pixels(dx, dy, elapsed);
                                }
                            }
                        })();
                        if phase == TouchPhase::Ended {
                            #[cfg(not(target_os = "macos"))]
                            state.start_orbit_inertia(Instant::now());
                            #[cfg(target_os = "macos")]
                            {
                                if state.macos_trackpad_native_momentum {
                                    state.cancel_camera_inertia();
                                } else {
                                    state.start_orbit_inertia(Instant::now());
                                }
                                state.macos_trackpad_scroll_active = false;
                                state.macos_trackpad_native_momentum = false;
                            }
                        } else if phase == TouchPhase::Cancelled {
                            state.cancel_camera_inertia();
                            #[cfg(target_os = "macos")]
                            {
                                state.macos_trackpad_scroll_active = false;
                                state.macos_trackpad_native_momentum = false;
                            }
                        }
                    }
                    MouseScrollDelta::LineDelta(_, vertical) if vertical.abs() >= 0.001 => {
                        state.zoom_by_log(-vertical * 0.12);
                    }
                    MouseScrollDelta::LineDelta(_, _) => {}
                }
            }
            WindowEvent::PinchGesture { delta, phase, .. } if delta.is_finite() => {
                let now = Instant::now();
                match phase {
                    TouchPhase::Started => state.interrupt_keyboard_camera_motion(),
                    TouchPhase::Moved if delta.abs() > 0.002 => {
                        let elapsed = state
                            .last_zoom_input
                            .map(|last| now.duration_since(last).as_secs_f32())
                            .unwrap_or(0.016);
                        state.zoom_by_log_gesture(-(delta as f32) * 0.25, now, elapsed);
                    }
                    TouchPhase::Ended => state.start_zoom_inertia(now),
                    TouchPhase::Cancelled => state.cancel_camera_inertia(),
                    _ => {}
                }
            }
            WindowEvent::PanGesture { delta, phase, .. } => {
                if phase == TouchPhase::Started {
                    state.interrupt_keyboard_camera_motion();
                }
                if delta.x.hypot(delta.y) >= 0.5 {
                    let now = Instant::now();
                    let elapsed = state
                        .last_orbit_input
                        .map(|t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.1))
                        .unwrap_or(0.016);
                    state.orbit_by_pixels(delta.x, delta.y, elapsed);
                }
                if phase == TouchPhase::Ended {
                    state.start_orbit_inertia(Instant::now());
                } else if phase == TouchPhase::Cancelled {
                    state.cancel_camera_inertia();
                }
            }
            WindowEvent::RotationGesture { delta, phase, .. } => {
                let now = Instant::now();
                if phase == TouchPhase::Started {
                    state.interrupt_keyboard_camera_motion();
                }
                let elapsed = state
                    .last_orbit_input
                    .map(|t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.1))
                    .unwrap_or(0.016);
                if delta.abs() >= 0.01 {
                    let radians = delta.to_radians();
                    state.prepare_pointer_camera_delta();
                    state.camera.yaw += radians;
                    state.record_orbit_sample(now, [radians, 0.0], elapsed);
                    state.update_camera();
                }
                if phase == TouchPhase::Ended {
                    state.start_orbit_inertia(now);
                } else if phase == TouchPhase::Cancelled {
                    state.cancel_camera_inertia();
                }
            }
            WindowEvent::DoubleTapGesture { .. } => {
                state.interrupt_keyboard_camera_motion();
                state.toggle_projection();
            }
            WindowEvent::Touch(touch) => state.handle_touch(touch),
            _ => {}
        }
        if !is_redraw && !is_cursor_move {
            state.redraw_requested = true;
            state.fps_refresh_only = false;
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            #[cfg(target_os = "macos")]
            UserEvent::MacExport => {
                if let Some(state) = &mut self.state {
                    state.export_mesh();
                    state.redraw_requested = true;
                    state.fps_refresh_only = false;
                    state.window.request_redraw();
                }
            }
            #[cfg(target_os = "macos")]
            UserEvent::MacExportAs => {
                if let Some(state) = &mut self.state {
                    state.export_mesh_as();
                    state.redraw_requested = true;
                    state.fps_refresh_only = false;
                    state.window.request_redraw();
                }
            }
            UserEvent::SceneDialogFinished(result) => {
                if let Some(state) = &mut self.state {
                    state.complete_scene_dialog(result);
                }
            }
            UserEvent::ExportDialogFinished(result) => {
                if let Some(state) = &mut self.state {
                    state.complete_export_dialog(result);
                }
            }
            UserEvent::MeshExportFinished {
                path,
                format,
                scene_revision,
                result,
            } => {
                if let Some(state) = &mut self.state {
                    state.complete_mesh_export(path, format, scene_revision, result);
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::WaylandPinch(change, phase) => {
                if let Some(state) = &mut self.state {
                    let now = Instant::now();
                    match phase {
                        TouchPhase::Started => state.interrupt_keyboard_camera_motion(),
                        TouchPhase::Moved if change.is_finite() && change.abs() >= 0.002 => {
                            let elapsed = state
                                .last_zoom_input
                                .map(|last| now.duration_since(last).as_secs_f32())
                                .unwrap_or(0.016);
                            let log_delta = -((1.0 + change).ln() * 0.25).clamp(-0.25, 0.25);
                            state.zoom_by_log_gesture(log_delta, now, elapsed);
                        }
                        TouchPhase::Ended => state.start_zoom_inertia(now),
                        TouchPhase::Cancelled => state.cancel_camera_inertia(),
                        _ => {}
                    }
                    state.redraw_requested = true;
                    state.fps_refresh_only = false;
                    state.window.request_redraw();
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::ThemeChanged(scheme) => {
                if let Some(state) = &mut self.state {
                    let theme = match scheme {
                        desktop_theme::Scheme::Light => egui::Theme::Light,
                        desktop_theme::Scheme::Dark => egui::Theme::Dark,
                    };
                    state
                        .egui_ctx
                        .options_mut(|options| options.fallback_theme = theme);
                    state.redraw_requested = true;
                    state.fps_refresh_only = false;
                    state.window.request_redraw();
                }
            }
            #[cfg(target_os = "macos")]
            UserEvent::MacOpenFiles(paths) => {
                eprintln!(
                    "[mac-open] event loop received {} path(s): {paths:?}",
                    paths.len()
                );
                if let Some(path) = paths.into_iter().find(|path| is_rhai_scene_file(path)) {
                    self.open_received_scene(path);
                } else {
                    eprintln!("[mac-open] no .rhai path in the received list");
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::WaylandDndHover(hovered) => {
                if let Some(state) = &mut self.state {
                    if state.file_drop_hovered != hovered {
                        state.file_drop_hovered = hovered;
                        state.redraw_requested = true;
                        state.fps_refresh_only = false;
                        state.window.request_redraw();
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::WaylandDndDrop(paths) => {
                let received_paths = !paths.is_empty();
                if let Some(path) = paths.into_iter().find(|path| is_rhai_scene_file(path)) {
                    self.open_received_scene(path);
                } else {
                    let message = if received_paths {
                        "ドロップされた項目にRhaiシーン(.rhai)がありません"
                    } else {
                        "ドロップされたファイルのURIを受信できませんでした"
                    };
                    eprintln!("{message}");
                    if let Some(state) = &mut self.state {
                        state.push_log(message);
                        state.redraw_requested = true;
                        state.fps_refresh_only = false;
                        state.window.request_redraw();
                    }
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let dropped_candidates = std::mem::take(&mut self.dropped_scene_candidates);
        if let Some(path) = dropped_candidates
            .into_iter()
            .find(|path| is_rhai_scene_file(path))
        {
            match io::open_scene(Some(path.clone())) {
                Ok(scene_input) => {
                    if let Some(state) = &mut self.state {
                        state.install_scene_input(scene_input);
                        state.open_external_editor(&path);
                        state.file_drop_hovered = false;
                    }
                }
                Err(error) => {
                    eprintln!("ドロップしたシーンを開けません: {error}");
                    if let Some(state) = &mut self.state {
                        state.push_log(&format!("ドロップしたシーンを開けません: {error}"));
                        state.file_drop_hovered = false;
                        state.redraw_requested = true;
                        state.fps_refresh_only = false;
                        state.window.request_redraw();
                    }
                }
            }
        }
        let Some(state) = &mut self.state else {
            return;
        };
        #[cfg(target_os = "windows")]
        for gesture in self.precision_touchpad.take_gestures() {
            if state.egui_ctx.is_pointer_over_egui() {
                continue;
            }
            if gesture.began {
                state.windows_ptp_momentum_seen = false;
                state.interrupt_keyboard_camera_motion();
            }
            if gesture.native_inertia {
                state.windows_ptp_momentum_seen = true;
            }
            if gesture.pan_points[0].abs() + gesture.pan_points[1].abs() > 0.0 {
                state.orbit_by_windows_trackpad_points(
                    gesture.pan_points[0],
                    gesture.pan_points[1],
                    gesture.received_at,
                    !gesture.native_inertia,
                );
            }
            if gesture.pinch_log != 0.0 {
                if gesture.native_inertia {
                    state.zoom_by_log(gesture.pinch_log);
                } else {
                    let elapsed = state
                        .last_zoom_input
                        .map(|last| gesture.received_at.duration_since(last).as_secs_f32())
                        .unwrap_or(0.016);
                    state.zoom_by_log_gesture(gesture.pinch_log, gesture.received_at, elapsed);
                }
            }
            if gesture.ended {
                if !state.windows_ptp_momentum_seen {
                    state.start_orbit_inertia(gesture.received_at);
                    state.start_zoom_inertia(gesture.received_at);
                }
                state.windows_ptp_momentum_seen = false;
            }
        }
        let now = Instant::now();
        state.reload_scene_if_changed();
        if let Some(progress) = &state.export_progress {
            let percent = progress.load(Ordering::Relaxed) / 10;
            if percent != state.export_progress_percent {
                state.export_progress_percent = percent;
                if !state.redraw_requested {
                    state.redraw_requested = true;
                    state.fps_refresh_only = true;
                }
            }
        }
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
        let interaction_active = state.camera_interaction_active();
        let fading_to_full_resolution = state
            .quality_fade_started
            .is_some_and(|started| started.elapsed() < QUALITY_FADE_DURATION);
        let full_resolution_pending =
            !interaction_active && state.preview_valid && !state.full_resolution_valid;
        let continuous = interaction_active || fading_to_full_resolution;
        if full_resolution_pending {
            state.redraw_requested = true;
            state.fps_refresh_only = false;
        }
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
        #[cfg(target_os = "windows")]
        if let Some(state) = &self.state {
            self.precision_touchpad.shutdown(&state.window);
        }
        drop(self.state.take());
    }
}

fn main() {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    #[cfg(target_os = "windows")]
    if args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--export" | "--capture" | "--validate-shader" | "--export-glyph-atlas"
        )
    }) {
        platform::windows::console::attach_parent();
    }
    let scene_arg = if let Some(index) = args.iter().position(|arg| arg == "--scene") {
        if index + 1 >= args.len() {
            eprintln!("--sceneにはシーンファイルのパスが必要です");
            std::process::exit(2);
        }
        let path = PathBuf::from(args.remove(index + 1));
        args.remove(index);
        Some(path)
    } else if args.first().is_some_and(|arg| !arg.starts_with('-')) {
        Some(PathBuf::from(args.remove(0)))
    } else {
        None
    };
    let cli_scene_path = scene_arg
        .clone()
        .unwrap_or_else(|| PathBuf::from("scene.rhai"));
    if args
        .first()
        .is_some_and(|arg| arg == "--export-glyph-atlas")
    {
        let atlas = wgpu_util::rasterize_glyph_atlas();
        match wgpu_util::export_glyph_atlas_png(&atlas) {
            Ok(bytes) => {
                if let Err(error) = io::save_binary(std::path::Path::new("glyph_atlas.png"), &bytes)
                {
                    eprintln!("glyph atlas export failed: {error}");
                    std::process::exit(1);
                }
                eprintln!("グリフテクスチャをglyph_atlas.pngへ出力しました");
            }
            Err(error) => {
                eprintln!("glyph atlas export failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.first().is_some_and(|arg| arg == "--validate-shader") {
        let functions = load_scene(&cli_scene_path).wgsl();
        let wgsl = shader::compose(&functions, &functions).expect("compose WESL shader");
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
    if args.first().is_some_and(|arg| arg == "--capture") {
        let path = args
            .get(1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("capture.png"));
        let (width, height) = match capture::parse_dimensions(&args[1..]) {
            Ok(dimensions) => dimensions,
            Err(error) => {
                eprintln!("invalid capture dimensions: {error}");
                std::process::exit(1);
            }
        };
        let scene = load_scene(&cli_scene_path);
        match pollster::block_on(capture::capture_scene(&scene, width, height)) {
            Ok(bytes) => match io::save_binary(&path, &bytes) {
                Ok(()) => println!("{} ({width}x{height})", path.display()),
                Err(error) => {
                    eprintln!("capture failed: {error}");
                    std::process::exit(1);
                }
            },
            Err(error) => {
                eprintln!("capture failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.first().is_some_and(|arg| arg == "--export") {
        let format_arg = args.get(1).map(String::as_str);
        if format_arg == Some("wgsl") {
            let scene = load_scene(&cli_scene_path);
            let functions = scene.wgsl();
            let wgsl = match shader::compose(&functions, &functions) {
                Ok(wgsl) => wgsl,
                Err(error) => {
                    eprintln!("WGSL generation failed: {error}");
                    std::process::exit(1);
                }
            };
            let path = PathBuf::from("scene.wgsl");
            match io::save_binary(&path, wgsl.as_bytes()) {
                Ok(()) => println!("{} (WGSL, {} bytes)", path.display(), wgsl.len()),
                Err(error) => {
                    eprintln!("WGSL export failed: {error}");
                    std::process::exit(1);
                }
            }
            return;
        }
        let (format, cell_arg) = match format_arg {
            Some("obj") => (mesh::ExportFormat::Obj, args.get(2).map(String::as_str)),
            Some("stl") => (mesh::ExportFormat::Stl, args.get(2).map(String::as_str)),
            Some(value) if value.parse::<f32>().is_ok() => (mesh::ExportFormat::Stl, Some(value)),
            Some(value) => {
                eprintln!("unknown export format or cell size: {value} (choose stl, obj, or wgsl)");
                std::process::exit(1);
            }
            None => (mesh::ExportFormat::Stl, None),
        };
        let cell_size_mm = match cell_arg {
            Some(value) => match value.parse::<f32>() {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("invalid cell size: {error}");
                    std::process::exit(1);
                }
            },
            None => mesh::DEFAULT_CELL_SIZE_MM,
        };
        let (extension, label) = match format {
            mesh::ExportFormat::Obj => ("obj", "OBJ"),
            mesh::ExportFormat::Stl => ("stl", "binary STL"),
        };
        let scene = load_scene(&cli_scene_path);
        let path = PathBuf::from(format!("scene.{extension}"));
        let result = match format {
            mesh::ExportFormat::Stl => io::create_binary_output(&path).and_then(|mut output| {
                let summary =
                    mesh::export_stl_to_writer(&scene, cell_size_mm, &mut output, &mut |_| {})?;
                output.finish()?;
                Ok((summary.vertices, summary.faces))
            }),
            mesh::ExportFormat::Obj => io::create_binary_output(&path).and_then(|mut output| {
                let summary =
                    mesh::export_obj_to_writer(&scene, cell_size_mm, &mut output, &mut |_| {})?;
                output.finish()?;
                Ok((summary.vertices, summary.faces))
            }),
        };
        match result {
            Ok((vertices, faces)) => {
                println!("scene.{extension} ({label}): {vertices} vertices, {faces} triangles")
            }
            Err(error) => {
                eprintln!("mesh export failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    let (scene_input, startup_error, startup_editor_path) = match scene_arg {
        Some(path) => match io::open_scene(Some(path.clone())) {
            Ok(input) => {
                let editor_path = is_rhai_scene_file(&path).then_some(path);
                (input, None, editor_path)
            }
            Err(error) => (
                io::open_scene(None).expect("create default scene"),
                Some(error),
                None,
            ),
        },
        None => (
            io::open_scene(None).expect("create default scene"),
            None,
            None,
        ),
    };
    let mut event_loop_builder = EventLoop::<UserEvent>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        event_loop_builder.with_default_menu(false);
    }
    #[cfg(target_os = "windows")]
    let precision_touchpad = windows_ptp::PrecisionTouchpad::new();
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        event_loop_builder.with_msg_hook(precision_touchpad.message_hook());
    }
    let event_loop = event_loop_builder.build().expect("create event loop");
    #[cfg(target_os = "macos")]
    let open_files_handler =
        platform::macos::open_files::OpenFilesHandler::install(event_loop.create_proxy());
    let mut app = App {
        state: None,
        scene_input: Some(scene_input),
        startup_error,
        startup_editor_path,
        dropped_scene_candidates: Vec::new(),
        pending_external_open_files: Vec::new(),
        event_loop_proxy: event_loop.create_proxy(),
        #[cfg(target_os = "linux")]
        #[cfg(target_os = "linux")]
        theme_listener_started: false,
        #[cfg(target_os = "linux")]
        wayland_input_listener_started: false,
        #[cfg(target_os = "windows")]
        precision_touchpad,
        #[cfg(target_os = "macos")]
        _open_files_handler: open_files_handler,
        #[cfg(target_os = "macos")]
        _mac_menu: None,
    };
    event_loop.run_app(&mut app).expect("run application");
}
