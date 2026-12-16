use std::sync::atomic::Ordering;

use crate::egui_layer::{self, PanelActions};

use super::{State, ViewCommand};

pub(super) struct NativeUiFrame {
    paint_jobs: Vec<egui::ClippedPrimitive>,
    screen_descriptor: egui_wgpu::ScreenDescriptor,
    textures: egui::TexturesDelta,
}

impl State {
    pub(super) fn prepare_viewport_ui(&mut self) -> NativeUiFrame {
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
        let view = self.view_status();
        let output = self.egui_ctx.run_ui(raw_input, |ui| {
            (scene_height_points, panel_actions) =
                egui_layer::show_log_panel(ui, view, export_progress, &self.logs, export_available);
            if view.show_guides
                && let Some(camera_view) = egui_layer::show_camera_indicator(
                    &self.egui_ctx,
                    scene_height_points,
                    view.camera,
                )
            {
                panel_actions
                    .view_commands
                    .push(ViewCommand::SelectCameraView(camera_view));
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
        self.set_scene_view_height((scene_height_points * output.pixels_per_point).round() as u32);
        for command in panel_actions.view_commands {
            self.apply_view_command(command);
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
        NativeUiFrame {
            paint_jobs,
            screen_descriptor,
            textures: output.textures_delta,
        }
    }

    pub(super) fn prepare_ui_buffers(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &NativeUiFrame,
    ) -> Vec<wgpu::CommandBuffer> {
        self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            encoder,
            &frame.paint_jobs,
            &frame.screen_descriptor,
        )
    }

    pub(super) fn paint_ui(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        frame: &NativeUiFrame,
    ) {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("egui overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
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
        self.egui_renderer.render(
            &mut pass.forget_lifetime(),
            &frame.paint_jobs,
            &frame.screen_descriptor,
        );
    }

    pub(super) fn release_ui_textures(&mut self, frame: &mut NativeUiFrame) {
        for id in &frame.textures.free {
            self.egui_renderer.free_texture(id);
        }
        frame.textures.clear();
    }
}
