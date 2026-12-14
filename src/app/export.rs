use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use crate::{io, mesh};

use super::{State, UserEvent};

impl State {
    pub(super) fn export_mesh(&mut self) {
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

    pub(super) fn export_mesh_as(&mut self) {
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

    pub(super) fn complete_export_dialog(&mut self, result: Result<Option<PathBuf>, String>) {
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
                            0.0,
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
                            0.0,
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

    pub(super) fn complete_mesh_export(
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
