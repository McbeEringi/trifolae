mod camera_controls;
mod event_loop;
#[cfg(not(target_arch = "wasm32"))]
mod export;
mod grid_transition;
#[cfg(not(target_arch = "wasm32"))]
mod native_ui;
mod scene_files;
mod touch;
mod view;
mod viewport;
mod window_events;

pub(crate) use view::ViewCommand;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use view::ViewStatus;

#[cfg(not(target_arch = "wasm32"))]
use crate::egui_layer;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WelcomeAction {
    Open,
    New,
}

use crate::time::{Duration, Instant};
use grid_transition::GridTransition;
use touch::TouchGesture;

use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    sync::{Arc, atomic::AtomicU32},
};

#[cfg(target_os = "linux")]
use winit::event::TouchPhase;
use winit::{event_loop::EventLoop, keyboard::ModifiersState, window::Window};

#[cfg(target_os = "macos")]
use crate::platform;
#[cfg(target_os = "linux")]
use crate::platform::linux::desktop_theme;
#[cfg(target_os = "windows")]
use crate::platform::windows::precision_touchpad as windows_ptp;
use crate::{
    camera::{Camera, CameraView},
    io, scene, wgpu_layer, wgpu_util,
};

#[cfg(not(target_arch = "wasm32"))]
use {crate::mesh, std::path::PathBuf};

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

fn initial_background() -> [u8; 3] {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let color = egui::Visuals::light().panel_fill;
        [color.r(), color.g(), color.b()]
    }
    #[cfg(target_arch = "wasm32")]
    [45, 52, 64]
}

pub(crate) struct State {
    // Drop UI/clipboard handles first, then GPU resources, and keep the window alive
    // until after the surface has been released.
    #[cfg(not(target_arch = "wasm32"))]
    egui_winit: egui_winit::State,
    #[cfg(not(target_arch = "wasm32"))]
    egui_renderer: egui_wgpu::Renderer,
    #[cfg(not(target_arch = "wasm32"))]
    egui_ctx: egui::Context,
    pipeline: wgpu_layer::ScenePipeline,
    #[cfg(target_arch = "wasm32")]
    scene_pipeline_context: wgpu_layer::ScenePipelineContext,
    #[cfg(not(target_arch = "wasm32"))]
    pipeline_layout: wgpu::PipelineLayout,
    #[cfg(not(target_arch = "wasm32"))]
    scene_bind_group_layout: wgpu::BindGroupLayout,
    present_bind_group_layout: wgpu::BindGroupLayout,
    present_pipeline: wgpu::RenderPipeline,
    frame_targets: wgpu_layer::SceneFrameTargets,
    _glyph_texture: wgpu::Texture,
    #[cfg(not(target_arch = "wasm32"))]
    glyph_view: wgpu::TextureView,
    #[cfg(not(target_arch = "wasm32"))]
    glyph_sampler: wgpu::Sampler,
    resolution: wgpu::Buffer,
    surface: wgpu::Surface<'static>,
    queue: wgpu::Queue,
    device: wgpu::Device,
    config: wgpu::SurfaceConfiguration,
    render_format: wgpu::TextureFormat,
    logs: VecDeque<String>,
    scene_view_height: u32,
    scene_input: io::SceneInput,
    #[cfg(not(target_arch = "wasm32"))]
    welcome_open: bool,
    #[cfg(not(target_arch = "wasm32"))]
    file_drop_hovered: bool,
    #[cfg(not(target_arch = "wasm32"))]
    file_dialog_busy: bool,
    #[cfg(not(target_arch = "wasm32"))]
    export_busy: bool,
    export_progress: Option<Arc<AtomicU32>>,
    export_progress_percent: u32,
    event_loop_proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    scene_load: scene_files::SceneLoadQueue,
    settled_pipeline: Option<wgpu_layer::ScenePipeline>,
    scene: scene::Scene,
    render_bounds: ([f32; 3], [f32; 3]),
    current_functions: String,
    morph_started: Instant,
    morph_duration: Duration,
    camera: Camera,
    grid_transition: GridTransition,
    show_guides: bool,
    focus_blur: f32,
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
    last_preview_at: Option<Instant>,
    full_resolution_valid: bool,
    quality_fade_started: Option<Instant>,
    #[cfg(not(target_arch = "wasm32"))]
    capture_pending: bool,
    #[cfg(not(target_arch = "wasm32"))]
    export_options: mesh::ExportOptions,
    #[cfg(not(target_arch = "wasm32"))]
    export_dialog: Option<egui_layer::ExportDialog>,
    #[cfg(not(target_arch = "wasm32"))]
    export_path: Option<PathBuf>,
    #[cfg(not(target_arch = "wasm32"))]
    scene_input_revision: u64,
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

impl State {
    async fn new(
        window: Arc<Window>,
        scene_input: io::SceneInput,
        startup_error: Option<String>,
        event_loop_proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    ) -> Result<Self, String> {
        let size = window.inner_size();
        #[cfg(not(target_arch = "wasm32"))]
        let welcome_open = !scene_input.has_document();
        #[cfg(not(target_arch = "wasm32"))]
        let initial_source = io::default_scene_source();
        #[cfg(target_arch = "wasm32")]
        let initial_source = &scene_input.source().text;
        let (prepared, print_output) = scene_files::prepare_scene(initial_source, None);
        #[cfg(target_arch = "wasm32")]
        crate::notify_rhai_output(print_output);
        let (prepared, initial_scene_error) = match prepared {
            Ok(prepared) => (prepared, None),
            Err(error) => (
                scene_files::prepare_scene(io::default_scene_source(), None)
                    .0
                    .expect("prepare built-in fallback scene"),
                Some(error),
            ),
        };
        let scene_files::PreparedScene {
            scene,
            functions: scene_function,
            shader: shader_source,
        } = prepared;
        #[cfg(not(target_arch = "wasm32"))]
        let initial_scene_view_height = size
            .height
            .saturating_sub((132.0 * window.scale_factor() as f32) as u32)
            .max(1);
        #[cfg(target_arch = "wasm32")]
        let initial_scene_view_height = size.height.max(1);
        #[cfg(target_arch = "wasm32")]
        let render_resolution_percent = 25;
        #[cfg(not(target_arch = "wasm32"))]
        let render_resolution_percent = 50;
        let render_bounds = scene.bounds();
        let initial_camera = camera_controls::scene_reset_camera(
            Camera::default(),
            render_bounds,
            size.width,
            initial_scene_view_height,
        );
        let grid_transition = GridTransition::new(initial_camera);
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|error| format!("描画先を作成できません: {error}"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|error| format!("互換性のある GPU を取得できません: {error}"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|error| format!("GPU デバイスを作成できません: {error}"))?;

        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| "GPU が描画先をサポートしていません".to_owned())?;
        config.present_mode = wgpu::PresentMode::Fifo;
        let render_format = config.format;
        #[cfg(target_arch = "wasm32")]
        let render_format = {
            // WebGPU configures a linear canvas format and uses an sRGB view for rendering.
            let srgb = render_format.add_srgb_suffix();
            config.view_formats.push(srgb);
            srgb
        };
        #[cfg(target_arch = "wasm32")]
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&device, &config);

        let (glyph_texture, glyph_view) = wgpu_util::create_glyph_atlas(&device, &queue);
        #[cfg(not(target_arch = "wasm32"))]
        let glyph_sampler = wgpu_util::create_glyph_sampler(&device);

        let resolution = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport and visual scales"),
            size: wgpu_layer::CAMERA_UNIFORM_SIZE as u64,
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
                render_bounds,
                grid_transition.opacity(Instant::now()),
                true,
                0.0,
                0.0,
                initial_background(),
            ),
        );

        let mut logs = VecDeque::new();
        logs.push_back("アプリケーションを起動しました".to_string());
        #[cfg(not(target_arch = "wasm32"))]
        logs.extend(print_output);
        if let Some(error) = initial_scene_error {
            #[cfg(target_arch = "wasm32")]
            crate::notify_web("scene", &error.to_string());
            eprintln!("{error}（既定のシーンを表示）");
            logs.push_back(error.to_string());
        }
        if let Some(error) = startup_error {
            eprintln!("起動時のシーンファイルを開けません: {error}");
            logs.push_back(format!("起動時のシーンファイルを開けません: {error}"));
        }
        logs.drain(..logs.len().saturating_sub(256));

        #[cfg(not(target_arch = "wasm32"))]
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
            wgpu_layer::create_present_pipeline(&device, render_format);
        let (preview_width, preview_height) = viewport::preview_dimensions(
            config.width,
            initial_scene_view_height,
            render_resolution_percent,
        );
        let frame_targets = wgpu_layer::SceneFrameTargets::new(
            &device,
            &queue,
            config.width,
            initial_scene_view_height,
            preview_width,
            preview_height,
            render_format,
            #[cfg(not(target_arch = "wasm32"))]
            &layout,
            &present_bind_group_layout,
            #[cfg(not(target_arch = "wasm32"))]
            &resolution,
            #[cfg(not(target_arch = "wasm32"))]
            &glyph_view,
            #[cfg(not(target_arch = "wasm32"))]
            &glyph_sampler,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("SDF pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        #[cfg(not(target_arch = "wasm32"))]
        let pipeline =
            wgpu_layer::create_pipeline(&device, render_format, &pipeline_layout, &shader_source);
        #[cfg(target_arch = "wasm32")]
        let scene_pipeline_context = wgpu_layer::ScenePipelineContext::new(
            &device,
            render_format,
            &resolution,
            &glyph_view,
        )?;
        #[cfg(target_arch = "wasm32")]
        let pipeline = scene_pipeline_context.create(&shader_source).await?;
        #[cfg(not(target_arch = "wasm32"))]
        let egui_ctx = egui::Context::default();
        // Wayland may not report a system theme; prefer a usable light default there.
        #[cfg(not(target_arch = "wasm32"))]
        egui_ctx.options_mut(|options| options.fallback_theme = egui::Theme::Light);
        #[cfg(not(target_arch = "wasm32"))]
        egui_layer::install_japanese_font(&egui_ctx);
        #[cfg(not(target_arch = "wasm32"))]
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let egui_renderer = egui_wgpu::Renderer::new(
            &device,
            render_format,
            egui_wgpu::RendererOptions::default(),
        );

        #[cfg(target_arch = "wasm32")]
        if let Some(error) = validation.pop().await {
            return Err(format!("WebGPU の初期化に失敗しました: {error}"));
        }

        // Keep the bind group alive by storing it with the pipeline's resources.
        Ok(Self {
            #[cfg(not(target_arch = "wasm32"))]
            egui_winit,
            #[cfg(not(target_arch = "wasm32"))]
            egui_renderer,
            #[cfg(not(target_arch = "wasm32"))]
            egui_ctx,
            pipeline,
            #[cfg(target_arch = "wasm32")]
            scene_pipeline_context,
            #[cfg(not(target_arch = "wasm32"))]
            pipeline_layout,
            #[cfg(not(target_arch = "wasm32"))]
            scene_bind_group_layout: layout,
            present_bind_group_layout,
            present_pipeline,
            frame_targets,
            _glyph_texture: glyph_texture,
            #[cfg(not(target_arch = "wasm32"))]
            glyph_view,
            #[cfg(not(target_arch = "wasm32"))]
            glyph_sampler,
            resolution,
            surface,
            queue,
            device,
            config,
            render_format,
            logs,
            scene_view_height: initial_scene_view_height,
            scene_input,
            #[cfg(not(target_arch = "wasm32"))]
            welcome_open,
            #[cfg(not(target_arch = "wasm32"))]
            file_drop_hovered: false,
            #[cfg(not(target_arch = "wasm32"))]
            file_dialog_busy: false,
            #[cfg(not(target_arch = "wasm32"))]
            export_busy: false,
            export_progress: None,
            export_progress_percent: 0,
            event_loop_proxy,
            scene_load: scene_files::SceneLoadQueue::default(),
            settled_pipeline: None,
            scene,
            render_bounds,
            current_functions: scene_function,
            morph_started: Instant::now(),
            morph_duration: Duration::from_millis(100),
            camera: initial_camera,
            grid_transition,
            show_guides: true,
            focus_blur: 0.0,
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
            render_resolution_percent,
            last_preview_at: None,
            full_resolution_valid: false,
            quality_fade_started: None,
            #[cfg(not(target_arch = "wasm32"))]
            capture_pending: false,
            #[cfg(not(target_arch = "wasm32"))]
            export_options: mesh::ExportOptions::default(),
            #[cfg(not(target_arch = "wasm32"))]
            export_dialog: None,
            #[cfg(not(target_arch = "wasm32"))]
            export_path: None,
            #[cfg(not(target_arch = "wasm32"))]
            scene_input_revision: 0,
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
        })
    }

    fn pointer_over_ui(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.egui_ctx.is_pointer_over_egui()
        }
        #[cfg(target_arch = "wasm32")]
        false
    }

    fn viewport_background(&self) -> [u8; 3] {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let color = self.egui_ctx.global_style().visuals.panel_fill;
            [color.r(), color.g(), color.b()]
        }
        #[cfg(target_arch = "wasm32")]
        initial_background()
    }

    fn push_log(&mut self, message: &str) {
        self.logs.push_back(message.to_string());
        while self.logs.len() > 256 {
            self.logs.pop_front();
        }
        self.redraw_requested = true;
        self.fps_refresh_only = false;
    }
}

pub(crate) enum UserEvent {
    #[cfg(target_arch = "wasm32")]
    WebReady(Result<Box<State>, String>),
    #[cfg(target_arch = "wasm32")]
    View(ViewCommand),
    #[cfg(target_arch = "wasm32")]
    WebSceneChanged {
        input: io::SceneInput,
        fit: bool,
    },
    #[cfg(not(target_arch = "wasm32"))]
    SceneDialogFinished(Result<Option<io::SceneInput>, String>),
    ScenePipelineReady(Box<scene_files::ScenePipelineReady>),
    #[cfg(not(target_arch = "wasm32"))]
    ExportPathChosen(Option<PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    MeshExportFinished {
        path: PathBuf,
        options: mesh::ExportOptions,
        scene_input_revision: u64,
        result: Result<mesh::MeshExportSummary, String>,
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
}

struct App {
    #[cfg(target_arch = "wasm32")]
    canvas: Option<web_sys::HtmlCanvasElement>,
    #[cfg(target_arch = "wasm32")]
    keyboard_shortcuts: bool,
    #[cfg(target_arch = "wasm32")]
    pending_web_scene: Option<(io::SceneInput, bool)>,
    state: Option<State>,
    scene_input: Option<io::SceneInput>,
    startup_error: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    startup_editor_path: Option<PathBuf>,
    #[cfg(not(target_arch = "wasm32"))]
    dropped_scene_candidates: Vec<PathBuf>,
    #[cfg(not(target_arch = "wasm32"))]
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
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run(scene_arg: Option<PathBuf>) {
    let (scene_input, startup_error, startup_editor_path) = match scene_arg {
        Some(path) => match io::open_scene(path.clone()) {
            Ok(input) => {
                let editor_path = io::is_rhai_scene_file(&path).then_some(path);
                (input, None, editor_path)
            }
            Err(error) => (io::default_scene(), Some(error), None),
        },
        None => (io::default_scene(), None, None),
    };
    let mut event_loop_builder = EventLoop::<UserEvent>::with_user_event();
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
    };
    event_loop.run_app(&mut app).expect("run application");
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn run_web(
    canvas: web_sys::HtmlCanvasElement,
    scene_input: io::SceneInput,
    keyboard_shortcuts: bool,
) -> Result<winit::event_loop::EventLoopProxy<UserEvent>, String> {
    use winit::platform::web::EventLoopExtWebSys;
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|error| format!("イベントループを作成できません: {error}"))?;
    let proxy = event_loop.create_proxy();
    event_loop.spawn_app(App {
        canvas: Some(canvas),
        keyboard_shortcuts,
        pending_web_scene: None,
        state: None,
        scene_input: Some(scene_input),
        startup_error: None,
        event_loop_proxy: proxy.clone(),
    });
    Ok(proxy)
}
