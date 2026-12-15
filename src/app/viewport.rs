use crate::time::{Duration, Instant};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::Ordering;

#[cfg(not(target_arch = "wasm32"))]
use crate::egui_layer;
use crate::wgpu_layer;
#[cfg(not(target_arch = "wasm32"))]
use crate::{capture, io};

use super::State;
#[cfg(not(target_arch = "wasm32"))]
use crate::egui_layer::PanelActions;

pub(super) const QUALITY_FADE_DURATION: Duration = Duration::from_millis(500);

impl State {
    pub(super) fn pointer_over_ui(&self) -> bool {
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
        super::initial_background()
    }

    pub(super) fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        #[cfg(target_arch = "wasm32")]
        {
            self.scene_view_height = height;
        }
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
                self.viewport_background(),
            ),
        );
        self.redraw_requested = true;
        self.fps_refresh_only = false;
    }

    pub(super) fn update_camera(&mut self) {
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
                self.viewport_background(),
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
            self.render_format,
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

    pub(super) fn set_render_resolution(&mut self, percent: u32) {
        let percent = (percent.clamp(20, 100) + 2) / 5 * 5;
        if percent == self.render_resolution_percent {
            return;
        }
        self.render_resolution_percent = percent;
        self.recreate_frame_targets(
            self.config.width,
            self.scene_view_height.min(self.config.height).max(1),
        );
        self.update_camera();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn capture_viewport_to_clipboard(&mut self) {
        self.capture_pending = true;
        self.redraw_requested = true;
        self.fps_refresh_only = false;
        self.window.request_redraw();
    }

    #[cfg(not(target_arch = "wasm32"))]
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
            self.render_format,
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

    pub(super) fn render(&mut self) {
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
        #[cfg(not(target_arch = "wasm32"))]
        let (paint_jobs, screen_descriptor, mut textures) = self.prepare_viewport_ui();
        let scene_output_height = self.scene_view_height.min(self.config.height).max(1);
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.render_format),
            ..Default::default()
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("SDF frame"),
            });
        #[cfg(not(target_arch = "wasm32"))]
        let callback_buffers = self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &paint_jobs,
            &screen_descriptor,
        );
        let interaction_active = self.camera_interaction_active();
        let scene_target = if !self.preview_valid {
            Some(wgpu_layer::SceneTarget::Preview)
        } else if !interaction_active && !self.full_resolution_valid {
            Some(wgpu_layer::SceneTarget::FullResolution)
        } else {
            None
        };
        #[cfg(not(target_arch = "wasm32"))]
        let scene_target = if self.capture_pending {
            Some(wgpu_layer::SceneTarget::FullResolution)
        } else {
            scene_target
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
                    self.viewport_background(),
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
        #[cfg(not(target_arch = "wasm32"))]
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
        #[cfg(not(target_arch = "wasm32"))]
        self.queue
            .submit(callback_buffers.into_iter().chain([encoder.finish()]));
        #[cfg(target_arch = "wasm32")]
        self.queue.submit([encoder.finish()]);
        match scene_target {
            Some(wgpu_layer::SceneTarget::Preview) => self.preview_valid = true,
            Some(wgpu_layer::SceneTarget::FullResolution) => {
                self.full_resolution_valid = true;
                self.quality_fade_started =
                    (self.preview_valid && !interaction_active).then(Instant::now);
            }
            None => {}
        }
        #[cfg(not(target_arch = "wasm32"))]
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
        #[cfg(not(target_arch = "wasm32"))]
        {
            for id in &textures.free {
                self.egui_renderer.free_texture(id);
            }
            textures.clear();
        }
        self.queue.present(frame);
        #[cfg(target_arch = "wasm32")]
        {
            let angles = [self.camera.yaw, self.camera.pitch];
            if self.reported_camera_angles != Some(angles) {
                self.reported_camera_angles = Some(angles);
                crate::notify_web_camera(self.camera);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn prepare_viewport_ui(
        &mut self,
    ) -> (
        Vec<egui::ClippedPrimitive>,
        egui_wgpu::ScreenDescriptor,
        egui::TexturesDelta,
    ) {
        let raw_input = self.egui_winit.take_egui_input(&self.window);
        let mut scene_height_points = 0.0;
        let mut panel_actions = PanelActions::default();
        let mut welcome_action = None;
        let mut export_action = None;
        let export_available = self.can_open_export_dialog();
        let export_progress = self
            .export_progress
            .as_ref()
            .map(|progress| progress.load(Ordering::Relaxed) as f32 / 1000.0);
        let output = self.egui_ctx.run_ui(raw_input, |ui| {
            (scene_height_points, panel_actions) = egui_layer::show_log_panel(
                ui,
                self.fps,
                self.fps_limit,
                self.render_resolution_percent,
                export_progress,
                &self.logs,
                self.camera,
                self.show_guides,
                export_available,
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
            if let Some(dialog) = &mut self.export_dialog {
                export_action = dialog.show(&self.egui_ctx, self.file_dialog_busy);
            }
            if self.file_drop_hovered && self.export_dialog.is_none() {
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
            self.set_render_resolution(percent);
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
        if panel_actions.open_export_dialog {
            self.export_mesh_as();
        }
        if let Some(action) = export_action {
            self.handle_export_dialog_action(action);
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
        (paint_jobs, screen_descriptor, output.textures_delta)
    }
}
