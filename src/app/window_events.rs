use crate::time::Instant;

#[cfg(target_os = "macos")]
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::Fullscreen;
use winit::{
    event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{Key, NamedKey},
    window::WindowId,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::io;

#[cfg(target_os = "windows")]
use super::WindowsWindowRestore;
use super::{App, CameraKey, CameraView, ViewCommand};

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

impl App {
    pub(super) fn handle_window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
        let Some(state) = &mut self.state else {
            return;
        };
        #[cfg(target_arch = "wasm32")]
        if !self.keyboard_shortcuts && matches!(&event, WindowEvent::KeyboardInput { .. }) {
            return;
        }
        let is_redraw = matches!(&event, WindowEvent::RedrawRequested);
        let is_cursor_move = matches!(&event, WindowEvent::CursorMoved { .. });
        #[cfg(not(target_arch = "wasm32"))]
        let (ui_consumed, ui_repaint) = {
            let response = state.egui_winit.on_window_event(&state.window, &event);
            (response.consumed, response.repaint)
        };
        #[cfg(target_arch = "wasm32")]
        let (ui_consumed, ui_repaint) = (false, false);
        #[cfg(target_os = "windows")]
        self.precision_touchpad
            .set_ui_hovered(state.pointer_over_ui());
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
        #[cfg(not(target_arch = "wasm32"))]
        match &event {
            WindowEvent::HoveredFile(path) => {
                let hovered = io::is_rhai_scene_file(path);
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
                if io::is_rhai_scene_file(path) {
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
        #[cfg(not(target_arch = "wasm32"))]
        let export_dialog_open = state.export_dialog.is_some();
        #[cfg(target_arch = "wasm32")]
        let export_dialog_open = false;
        if export_dialog_open
            && matches!(
                &event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::Touch(_)
                    | WindowEvent::PinchGesture { .. }
                    | WindowEvent::PanGesture { .. }
                    | WindowEvent::RotationGesture { .. }
                    | WindowEvent::DoubleTapGesture { .. }
            )
        {
            if ui_repaint {
                state.redraw_requested = true;
                state.fps_refresh_only = false;
                state.window.request_redraw();
            }
            return;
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
                if !ui_consumed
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
                            if !event.repeat {
                                state.apply_view_command(ViewCommand::ResetCamera);
                            }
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
                            state.apply_view_command(ViewCommand::SelectCameraView(view));
                            true
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        "e" | "E" if shift => {
                            state.export_mesh_as();
                            true
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        "e" | "E" if !shift => {
                            state.export_mesh();
                            true
                        }
                        "o" | "O" if !shift => {
                            state.open_scene_dialog();
                            true
                        }
                        "n" | "N" if !shift => {
                            state.launch_scene_dialog(super::WelcomeAction::New);
                            true
                        }
                        #[cfg(not(target_arch = "wasm32"))]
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
                                state.apply_view_command(ViewCommand::ToggleProjection);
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
        ) && !state.pointer_over_ui();
        if ui_consumed
            && !continuing_camera_drag
            && !starts_camera_drag
            && !matches!(
                event,
                WindowEvent::CloseRequested
                    | WindowEvent::Resized(_)
                    | WindowEvent::RedrawRequested
            )
        {
            if ui_repaint {
                state.redraw_requested = true;
                state.fps_refresh_only = false;
            }
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => state.resize(size.width, size.height),
            WindowEvent::RedrawRequested => {
                #[cfg(not(target_arch = "wasm32"))]
                state.render();
                #[cfg(target_arch = "wasm32")]
                if state.render() {
                    crate::notify_web_camera(state.view_status().camera);
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } => {
                state.dragging = !state.pointer_over_ui();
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
                state.panning = !state.pointer_over_ui();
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
                        state.apply_view_command(ViewCommand::Zoom(-vertical * 0.12));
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
                state.apply_view_command(ViewCommand::ToggleProjection);
            }
            WindowEvent::Touch(touch) => state.handle_touch(touch),
            _ => {}
        }
        if !is_redraw && !is_cursor_move {
            state.redraw_requested = true;
            state.fps_refresh_only = false;
        }
    }
}
