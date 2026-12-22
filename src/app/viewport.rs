use crate::time::{Duration, Instant};
use crate::wgpu_layer;
#[cfg(not(target_arch = "wasm32"))]
use crate::{capture, io};

use super::State;

pub(super) const QUALITY_FADE_DURATION: Duration = Duration::from_millis(500);
const FULL_RESOLUTION_IDLE_DELAY: Duration = Duration::from_millis(200);

pub(super) fn preview_dimensions(width: u32, height: u32, percent: u32) -> (u32, u32) {
    let percent = percent.clamp(20, 100);
    (
        width.saturating_mul(percent).div_ceil(100).max(1),
        height.saturating_mul(percent).div_ceil(100).max(1),
    )
}

impl State {
    pub(super) fn limited_frame_interval(&self) -> Option<Duration> {
        (self.fps_limit > 0).then(|| Duration::from_secs_f64(1.0 / self.fps_limit as f64))
    }

    pub(super) fn full_resolution_deadline(&self, interaction_active: bool) -> Option<Instant> {
        if interaction_active || self.full_resolution_valid {
            return None;
        }
        self.last_preview_at.map(|preview_at| {
            preview_at
                + self.limited_frame_interval().unwrap_or_default()
                + FULL_RESOLUTION_IDLE_DELAY
        })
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
                self.render_bounds,
                self.grid_transition.opacity(Instant::now()),
                self.show_guides,
                self.focus_blur,
                self.animation_started.elapsed().as_secs_f32(),
                self.viewport_background(),
            ),
        );
        self.redraw_requested = true;
        self.fps_refresh_only = false;
    }

    pub(super) fn update_camera(&mut self) {
        self.last_preview_at = None;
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
                self.render_bounds,
                self.grid_transition.opacity(Instant::now()),
                self.show_guides,
                self.focus_blur,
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
            #[cfg(not(target_arch = "wasm32"))]
            &self.scene_bind_group_layout,
            &self.present_bind_group_layout,
            #[cfg(not(target_arch = "wasm32"))]
            &self.resolution,
            #[cfg(not(target_arch = "wasm32"))]
            &self.glyph_view,
            #[cfg(not(target_arch = "wasm32"))]
            &self.glyph_sampler,
        );
        self.full_resolution_valid = false;
        self.last_preview_at = None;
        self.quality_fade_started = None;
    }

    fn render_dimensions(&self, width: u32, height: u32) -> (u32, u32) {
        preview_dimensions(width, height, self.render_resolution_percent)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn set_scene_view_height(&mut self, height: u32) {
        let height = height.clamp(1, self.config.height);
        if height != self.scene_view_height {
            self.scene_view_height = height;
            self.recreate_frame_targets(self.config.width, height);
            self.update_camera();
        }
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

    /// Returns whether a frame was presented.
    pub(super) fn render(&mut self) -> bool {
        self.redraw_requested = false;
        self.advance_camera();
        let grid_time = Instant::now();
        let camera_following = self.camera_following();
        if self
            .grid_transition
            .advance(self.camera, camera_following, grid_time)
            || self.animation_active
        {
            self.update_camera();
        }
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return false,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let mut ui_frame = self.prepare_viewport_ui();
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
        let callback_buffers = self.prepare_ui_buffers(&mut encoder, &ui_frame);
        let interaction_active = self.camera_interaction_active();
        let preview_valid = self.last_preview_at.is_some();
        let scene_target = if !preview_valid {
            Some(wgpu_layer::SceneTarget::Preview)
        } else if self
            .full_resolution_deadline(interaction_active)
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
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
                    self.render_bounds,
                    self.grid_transition.opacity(grid_time),
                    self.show_guides,
                    self.focus_blur,
                    self.animation_started.elapsed().as_secs_f32(),
                    self.viewport_background(),
                ),
            );
            #[cfg(target_arch = "wasm32")]
            self.scene_pipeline_context
                .draw(&self.pipeline, self.frame_targets.view(target));
            #[cfg(not(target_arch = "wasm32"))]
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
            #[cfg(not(target_arch = "wasm32"))]
            {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, self.frame_targets.bind_group(), &[]);
                pass.set_viewport(0.0, 0.0, scene_width as f32, scene_height as f32, 0.0, 1.0);
                pass.set_scissor_rect(0, 0, scene_width, scene_height);
                pass.draw(0..3, 0..1);
            }
        }
        self.fps_refresh_only = false;
        let now = Instant::now();
        let full_resolution_blend =
            if matches!(scene_target, Some(wgpu_layer::SceneTarget::FullResolution)) {
                if preview_valid { 0.0 } else { 1.0 }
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
        self.paint_ui(&mut encoder, &view, &ui_frame);
        #[cfg(not(target_arch = "wasm32"))]
        self.queue
            .submit(callback_buffers.into_iter().chain([encoder.finish()]));
        #[cfg(target_arch = "wasm32")]
        self.queue.submit([encoder.finish()]);
        match scene_target {
            Some(wgpu_layer::SceneTarget::Preview) => self.last_preview_at = Some(Instant::now()),
            Some(wgpu_layer::SceneTarget::FullResolution) => {
                self.full_resolution_valid = true;
                self.quality_fade_started =
                    (preview_valid && !interaction_active).then(Instant::now);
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
        self.release_ui_textures(&mut ui_frame);
        self.queue.present(frame);
        true
    }
}
