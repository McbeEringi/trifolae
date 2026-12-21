use crate::camera::{Camera, CameraView};
#[cfg(not(target_arch = "wasm32"))]
use crate::time::Instant;

use super::State;

/// Viewport actions shared by the desktop controls and the browser bindings.
pub(crate) enum ViewCommand {
    ResetCamera,
    SelectCameraView(CameraView),
    Zoom(f32),
    SetRenderResolution(u32),
    ToggleProjection,
    #[cfg(not(target_arch = "wasm32"))]
    SetProjection(bool),
    #[cfg(not(target_arch = "wasm32"))]
    SetFovDegrees(f32),
    #[cfg(not(target_arch = "wasm32"))]
    SetGuides(bool),
    SetFocusBlur(f32),
    #[cfg(not(target_arch = "wasm32"))]
    SetFpsLimit(u32),
}

#[derive(Clone, Copy)]
pub(crate) struct ViewStatus {
    pub camera: Camera,
    pub render_resolution_percent: u32,
    #[cfg(not(target_arch = "wasm32"))]
    pub show_guides: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub focus_blur: f32,
    #[cfg(not(target_arch = "wasm32"))]
    pub fps: f32,
    #[cfg(not(target_arch = "wasm32"))]
    pub fps_limit: u32,
}

impl State {
    pub(crate) fn view_status(&self) -> ViewStatus {
        ViewStatus {
            camera: self.camera,
            render_resolution_percent: self.render_resolution_percent,
            #[cfg(not(target_arch = "wasm32"))]
            show_guides: self.show_guides,
            #[cfg(not(target_arch = "wasm32"))]
            focus_blur: self.focus_blur,
            #[cfg(not(target_arch = "wasm32"))]
            fps: self.fps,
            #[cfg(not(target_arch = "wasm32"))]
            fps_limit: self.fps_limit,
        }
    }

    pub(crate) fn apply_view_command(&mut self, command: ViewCommand) {
        match command {
            ViewCommand::ResetCamera => self.reset_camera_view(),
            ViewCommand::SelectCameraView(view) => {
                self.interrupt_keyboard_camera_motion();
                self.set_camera_view(view);
            }
            ViewCommand::Zoom(log_delta) => self.zoom_by_log(log_delta),
            ViewCommand::SetRenderResolution(percent) => self.set_render_resolution(percent),
            ViewCommand::ToggleProjection => {
                self.interrupt_keyboard_camera_motion();
                self.toggle_projection();
                #[cfg(target_arch = "wasm32")]
                crate::notify_web_projection(self.camera.orthographic);
            }
            #[cfg(not(target_arch = "wasm32"))]
            ViewCommand::SetProjection(orthographic) => {
                if self.camera.orthographic != orthographic {
                    self.apply_view_command(ViewCommand::ToggleProjection);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            ViewCommand::SetFovDegrees(degrees) => {
                self.interrupt_keyboard_camera_motion();
                self.set_fov_degrees(degrees);
            }
            #[cfg(not(target_arch = "wasm32"))]
            ViewCommand::SetGuides(visible) => {
                self.show_guides = visible;
                self.update_camera();
            }
            ViewCommand::SetFocusBlur(amount) => {
                let amount = amount.clamp(0.0, 24.0);
                if self.focus_blur != amount {
                    self.focus_blur = amount;
                    self.update_camera();
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            ViewCommand::SetFpsLimit(limit) => {
                self.fps_limit = limit;
                self.next_frame_at = Instant::now();
                self.redraw_requested = true;
            }
        }
    }
}
