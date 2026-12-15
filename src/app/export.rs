use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use crate::{
    egui_layer::{ExportDialog, ExportDialogAction},
    io,
    mesh::{self, ExportFormat, ExportOptions},
};

use super::{State, TouchGesture, UserEvent};

impl State {
    pub(super) fn can_open_export_dialog(&self) -> bool {
        !self.welcome_open
            && !self.file_dialog_busy
            && !self.export_busy
            && self.export_dialog.is_none()
    }

    pub(super) fn export_mesh(&mut self) {
        if !self.can_open_export_dialog() {
            return;
        }
        if let Some(path) = self.export_path.clone() {
            self.start_mesh_export(path, self.export_options);
        } else {
            self.export_mesh_as();
        }
    }

    pub(super) fn export_mesh_as(&mut self) {
        if !self.can_open_export_dialog() {
            return;
        }
        let path = self.export_path.clone().unwrap_or_else(|| {
            io::default_export_path(&self.scene_input, self.export_options.format.extension())
        });
        self.export_dialog = Some(ExportDialog::new(self.export_options, path));
        self.interrupt_keyboard_camera_motion();
        self.held_camera_keys.clear();
        self.keyboard_camera_suppressed = false;
        self.dragging = false;
        self.panning = false;
        self.touch_points.clear();
        self.touch_gesture = TouchGesture::Idle;
        self.refresh_export_ui();
    }

    pub(super) fn handle_export_dialog_action(&mut self, action: ExportDialogAction) {
        if self.file_dialog_busy {
            return;
        }
        match action {
            ExportDialogAction::Browse => self.choose_export_path(),
            ExportDialogAction::Export => self.submit_export_dialog(),
            ExportDialogAction::Cancel => self.export_dialog = None,
        }
        self.refresh_export_ui();
    }

    fn choose_export_path(&mut self) {
        let Some(dialog) = &self.export_dialog else {
            return;
        };
        let extension = dialog.extension();
        let suggested = dialog
            .destination()
            .map(|path| io::resolve_export_path(&self.scene_input, &path))
            .unwrap_or_else(|| io::default_export_path(&self.scene_input, extension));
        let picker = io::choose_export_file(&suggested, extension);
        self.file_dialog_busy = true;
        let proxy = self.event_loop_proxy.clone();
        std::thread::spawn(move || {
            let path = pollster::block_on(picker);
            let _ = proxy.send_event(UserEvent::ExportPathChosen(path));
        });
    }

    pub(super) fn complete_export_path_picker(&mut self, path: Option<PathBuf>) {
        self.file_dialog_busy = false;
        if let (Some(dialog), Some(path)) = (self.export_dialog.as_mut(), path) {
            dialog.set_path(path);
        }
        self.refresh_export_ui();
    }

    fn submit_export_dialog(&mut self) {
        let Some(dialog) = &mut self.export_dialog else {
            return;
        };
        let (Some(options), Some(path)) = (dialog.options(), dialog.destination()) else {
            return;
        };
        let path = io::resolve_export_path(&self.scene_input, &path);
        match io::export_destination_exists(&path) {
            Ok(true) if dialog.overwrite_path.as_ref() != Some(&path) => {
                dialog.overwrite_path = Some(path);
            }
            Ok(_) => {
                self.export_dialog = None;
                self.start_mesh_export(path, options);
            }
            Err(error) => {
                dialog.overwrite_path = None;
                dialog.error = Some(error);
            }
        }
    }

    fn start_mesh_export(&mut self, path: PathBuf, options: ExportOptions) {
        if self.export_busy {
            return;
        }
        let scene = self.scene.clone();
        let scene_input_revision = self.scene_input_revision;
        let proxy = self.event_loop_proxy.clone();
        let progress = Arc::new(AtomicU32::new(0));
        self.export_progress = Some(progress.clone());
        self.export_progress_percent = 0;
        self.export_busy = true;
        self.push_log(&format!(
            "{}のメッシュ生成を開始しました",
            options.format.label()
        ));
        std::thread::spawn(move || {
            let mut report_progress = |value: f32| {
                let thousandths = (value.clamp(0.0, 0.99) * 1000.0).round() as u32;
                progress.store(thousandths, Ordering::Relaxed);
            };
            let result = io::create_binary_output(&path).and_then(|mut output| {
                let summary = match options.format {
                    ExportFormat::Stl => mesh::export_stl_to_writer(
                        &scene,
                        options.cell_size_mm,
                        options.simplify_mm,
                        &mut output,
                        &mut report_progress,
                    ),
                    ExportFormat::Obj => mesh::export_obj_to_writer(
                        &scene,
                        options.cell_size_mm,
                        options.simplify_mm,
                        &mut output,
                        &mut report_progress,
                    ),
                }?;
                output.finish()?;
                Ok((summary.vertices, summary.faces))
            });
            if result.is_ok() {
                progress.store(1000, Ordering::Relaxed);
            }
            let _ = proxy.send_event(UserEvent::MeshExportFinished {
                path,
                options,
                scene_input_revision,
                result,
            });
        });
    }

    pub(super) fn complete_mesh_export(
        &mut self,
        path: PathBuf,
        options: ExportOptions,
        scene_input_revision: u64,
        result: Result<(usize, usize), String>,
    ) {
        self.export_busy = false;
        self.export_progress = None;
        self.export_progress_percent = 0;
        match result {
            Ok((vertices, faces)) => {
                self.export_options = options;
                if self.scene_input_revision == scene_input_revision {
                    self.export_path = Some(path.clone());
                }
                let message = format!(
                    "{} ({}) を出力しました（頂点 {}、三角形 {}）",
                    path.display(),
                    options.format.label(),
                    vertices,
                    faces,
                );
                eprintln!("{message}");
                self.push_log(&message);
            }
            Err(error) => {
                eprintln!("メッシュ出力に失敗: {error}");
                self.push_log(&format!("メッシュ出力に失敗: {error}"));
            }
        }
        self.refresh_export_ui();
    }

    fn refresh_export_ui(&mut self) {
        self.redraw_requested = true;
        self.fps_refresh_only = false;
        self.window.request_redraw();
    }
}
