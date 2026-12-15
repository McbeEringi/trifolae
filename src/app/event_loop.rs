use crate::time::{Duration, Instant};
use std::{
    sync::{Arc, atomic::Ordering},
};

use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow},
    window::{Window, WindowId},
};
#[cfg(target_os = "linux")]
use winit::{
    event::TouchPhase,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
};

#[cfg(not(target_arch = "wasm32"))]
use {crate::io, std::path::PathBuf};
#[cfg(target_os = "linux")]
use crate::platform::linux::{desktop_theme, wayland_input};

use super::{App, State, UserEvent, viewport::QUALITY_FADE_DURATION};

#[cfg(not(target_arch = "wasm32"))]
impl App {
    fn open_received_scene(&mut self, path: PathBuf) {
        #[cfg(target_os = "macos")]
        eprintln!("[mac-open] opening scene path: {path:?}");
        if !io::is_rhai_scene_file(&path) {
            #[cfg(target_os = "macos")]
            eprintln!("[mac-open] ignored path with unsupported extension");
            return;
        }
        let Some(state) = &mut self.state else {
            self.pending_external_open_files.push(path);
            return;
        };
        match io::open_scene(path.clone()) {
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
        let Some(scene_input) = self.scene_input.take() else {
            return;
        };
        let attributes = Window::default_attributes().with_title("Trifolae");
        #[cfg(target_arch = "wasm32")]
        let attributes = {
            use winit::platform::web::WindowAttributesExtWebSys;
            attributes.with_canvas(self.canvas.take())
        };
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                let message = format!("ウィンドウを作成できません: {error}");
                #[cfg(target_arch = "wasm32")]
                crate::notify_web("error", &message);
                #[cfg(not(target_arch = "wasm32"))]
                eprintln!("{message}");
                event_loop.exit();
                return;
            }
        };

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

        let startup_error = self.startup_error.take();
        #[cfg(target_arch = "wasm32")]
        {
            let proxy = self.event_loop_proxy.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let state = State::new(window, scene_input, startup_error).await;
                let _ = proxy.send_event(UserEvent::WebReady(state.map(Box::new)));
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let state = pollster::block_on(State::new(
                window,
                scene_input,
                startup_error,
                self.event_loop_proxy.clone(),
            ));
            let mut state = match state {
                Ok(state) => state,
                Err(error) => {
                    eprintln!("{error}");
                    event_loop.exit();
                    return;
                }
            };
            if let Some(path) = self.startup_editor_path.take() {
                state.open_external_editor(&path);
            }
            self.state = Some(state);
            if let Some(path) = std::mem::take(&mut self.pending_external_open_files)
                .into_iter()
                .find(|path| io::is_rhai_scene_file(path))
            {
                self.open_received_scene(path);
            }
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

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.handle_window_event(event_loop, id, event);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            #[cfg(target_arch = "wasm32")]
            UserEvent::WebReady(Ok(mut state)) => {
                let size = state.window.inner_size();
                if size.width != state.config.width || size.height != state.config.height {
                    state.resize(size.width, size.height);
                }
                state.fit_camera_to_scene();
                state.update_camera();
                state.window.request_redraw();
                if let Some((input, fit)) = self.pending_web_scene.take() {
                    state.set_web_scene(input, fit);
                }
                let resolution = state.render_resolution_percent;
                self.state = Some(*state);
                crate::notify_web("ready", &resolution.to_string());
            }
            #[cfg(target_arch = "wasm32")]
            UserEvent::WebReady(Err(error)) => {
                crate::notify_web("error", &error);
                _event_loop.exit();
            }
            #[cfg(target_arch = "wasm32")]
            UserEvent::WebFit => {
                if let Some(state) = &mut self.state {
                    state.interrupt_keyboard_camera_motion();
                    state.fit_camera_to_scene();
                    state.update_camera();
                }
            }
            #[cfg(target_arch = "wasm32")]
            UserEvent::WebResolution(percent) => {
                if let Some(state) = &mut self.state {
                    state.set_render_resolution(percent);
                }
            }
            #[cfg(target_arch = "wasm32")]
            UserEvent::WebZoom(log_delta) => {
                if let Some(state) = &mut self.state {
                    state.zoom_by_log(log_delta);
                }
            }
            #[cfg(target_arch = "wasm32")]
            UserEvent::WebCameraView(view) => {
                if let Some(state) = &mut self.state {
                    state.interrupt_keyboard_camera_motion();
                    state.set_camera_view(view);
                }
            }
            #[cfg(target_arch = "wasm32")]
            UserEvent::WebSceneChanged { input, fit } => {
                if let Some(state) = &mut self.state {
                    state.set_web_scene(input, fit);
                } else {
                    let fit = fit || self.pending_web_scene.as_ref().is_some_and(|(_, fit)| *fit);
                    self.pending_web_scene = Some((input, fit));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::SceneDialogFinished(result) => {
                if let Some(state) = &mut self.state {
                    state.complete_scene_dialog(result);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ExportPathChosen(path) => {
                if let Some(state) = &mut self.state {
                    state.complete_export_path_picker(path);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::MeshExportFinished {
                path,
                options,
                scene_input_revision,
                result,
            } => {
                if let Some(state) = &mut self.state {
                    state.complete_mesh_export(path, options, scene_input_revision, result);
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::WaylandPinch(change, phase) => {
                if let Some(state) = &mut self.state {
                    if state.export_dialog.is_some() {
                        return;
                    }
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
                if let Some(path) = paths.into_iter().find(|path| io::is_rhai_scene_file(path)) {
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
                if let Some(path) = paths.into_iter().find(|path| io::is_rhai_scene_file(path)) {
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
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = std::mem::take(&mut self.dropped_scene_candidates)
            .into_iter()
            .find(|path| io::is_rhai_scene_file(path))
        {
            match io::open_scene(path.clone()) {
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
            if state.export_dialog.is_some() || state.egui_ctx.is_pointer_over_egui() {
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
        #[cfg(not(target_arch = "wasm32"))]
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

        let poll_at = state.next_fps_update_at;
        #[cfg(not(target_arch = "wasm32"))]
        let poll_at = state
            .scene_input
            .next_poll_at()
            .map_or(poll_at, |at| at.min(poll_at));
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
