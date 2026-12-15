use std::time::Instant;

use crate::{egui_layer, io, rhai_scene, shader, wgpu_layer};

use super::{State, UserEvent};

impl State {
    pub(super) fn reload_scene_if_changed(&mut self) {
        let source = match self.scene_input.poll_update() {
            Ok(Some(source)) => source,
            Ok(None) => return,
            Err(error) => {
                eprintln!("{error}");
                self.push_log(&error);
                return;
            }
        };
        match rhai_scene::compile(&source.text) {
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
                self.camera.morph = 0.0;
                self.morph_started = Instant::now();
                self.update_camera();
                let message = format!("{}を再読み込みしました", self.scene_input.source().name);
                eprintln!("{message}");
                self.push_log(&message);
            }
            Err(error) => {
                eprintln!("シーン記述のエラー（前回の表示を維持）: {error}");
                self.push_log(&format!("シーン記述のエラー: {error}"));
            }
        }
    }

    pub(super) fn install_scene_input(&mut self, scene_input: io::SceneInput) {
        self.scene_input = scene_input;
        self.export_path = None;
        self.export_dialog = None;
        self.scene_input_revision = self.scene_input_revision.wrapping_add(1);
        self.welcome_open = false;
        let message = format!("{}の監視を開始しました", self.scene_input.source().name);
        eprintln!("{message}");
        self.push_log(&message);

        let scene = match rhai_scene::compile(&self.scene_input.source().text) {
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

    pub(super) fn open_external_editor(&mut self, path: &std::path::Path) {
        match io::open_external_editor(path) {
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

    pub(super) fn launch_scene_dialog(&mut self, action: egui_layer::WelcomeAction) {
        if self.file_dialog_busy {
            return;
        }
        self.file_dialog_busy = true;
        let proxy = self.event_loop_proxy.clone();
        let complete = move |result| {
            let _ = proxy.send_event(UserEvent::SceneDialogFinished(result));
        };
        match action {
            egui_layer::WelcomeAction::Open => io::choose_scene_file(complete),
            egui_layer::WelcomeAction::New => io::create_scene_file(&self.scene_input, complete),
        }
    }

    pub(super) fn open_scene_dialog(&mut self) {
        self.launch_scene_dialog(egui_layer::WelcomeAction::Open);
    }

    pub(super) fn complete_scene_dialog(&mut self, result: Result<Option<io::SceneInput>, String>) {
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

    pub(super) fn compact_morph_pipeline(&mut self) {
        let shader_source = shader::compose(&self.current_functions, &self.current_functions)
            .expect("compose settled scene shader");
        self.pipeline = wgpu_layer::create_pipeline(
            &self.device,
            self.config.format,
            &self.pipeline_layout,
            &shader_source,
        );
    }
}
