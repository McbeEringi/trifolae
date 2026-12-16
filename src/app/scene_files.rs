use crate::time::Instant;

use crate::{io, rhai_scene, shader, wgpu_layer};

use super::State;
#[cfg(not(target_arch = "wasm32"))]
use super::UserEvent;

impl State {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn reload_scene_if_changed(&mut self) {
        match self.scene_input.poll_update() {
            Ok(Some(_)) => {
                self.apply_current_scene(false);
            }
            Ok(None) => {}
            Err(error) => {
                eprintln!("{error}");
                self.push_log(&error);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn install_scene_input(&mut self, scene_input: io::SceneInput) {
        self.scene_input = scene_input;
        self.export_path = None;
        self.export_dialog = None;
        self.scene_input_revision = self.scene_input_revision.wrapping_add(1);
        self.welcome_open = false;
        let message = format!("{}の監視を開始しました", self.scene_input.source().name);
        eprintln!("{message}");
        self.push_log(&message);
        self.apply_current_scene(true);
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn set_web_scene(&mut self, input: io::SceneInput, fit: bool) {
        self.scene_input = input;
        self.web_fit_pending |= fit;
        if self.apply_current_scene(self.web_fit_pending) {
            self.web_fit_pending = false;
            crate::notify_web("scene", "");
        }
    }

    fn apply_current_scene(&mut self, fit: bool) -> bool {
        let (scene_result, print_output) =
            rhai_scene::compile_with_output(&self.scene_input.source().text);
        #[cfg(target_arch = "wasm32")]
        crate::notify_rhai_output(print_output);
        #[cfg(not(target_arch = "wasm32"))]
        for message in print_output {
            self.push_log(&message);
        }
        let scene = match scene_result {
            Ok(scene) => scene,
            Err(error) => {
                eprintln!("シーン記述のエラー（前回の表示を維持）: {error}");
                self.report_scene_error(&format!("シーン記述のエラー: {error}"));
                return false;
            }
        };
        let scene_function = scene.wgsl();
        let shader_source = match shader::compose(&self.current_functions, &scene_function) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("WESLシェーダーの生成に失敗: {error}");
                self.report_scene_error(&format!("WESLシェーダーの生成に失敗: {error}"));
                return false;
            }
        };
        self.pipeline = wgpu_layer::create_pipeline(
            &self.device,
            self.render_format,
            &self.pipeline_layout,
            &shader_source,
        );
        self.current_functions = scene_function;
        self.scene = scene;
        if fit {
            self.fit_camera_to_scene();
            self.camera_target = self.camera;
            self.held_camera_keys.clear();
            self.keyboard_camera_suppressed = false;
        } else {
            let message = format!("{}を再読み込みしました", self.scene_input.source().name);
            eprintln!("{message}");
            self.push_log(&message);
        }
        self.camera.morph = 0.0;
        self.morph_started = Instant::now();
        self.update_camera();
        true
    }

    fn report_scene_error(&mut self, message: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::notify_web("scene", message);
        #[cfg(not(target_arch = "wasm32"))]
        self.push_log(message);
    }

    #[cfg(not(target_arch = "wasm32"))]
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn launch_scene_dialog(&mut self, action: super::WelcomeAction) {
        if self.file_dialog_busy {
            return;
        }
        self.file_dialog_busy = true;
        let proxy = self.event_loop_proxy.clone();
        let complete = move |result| {
            let _ = proxy.send_event(UserEvent::SceneDialogFinished(result));
        };
        match action {
            super::WelcomeAction::Open => io::choose_scene_file(complete),
            super::WelcomeAction::New => io::create_scene_file(&self.scene_input, complete),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn launch_scene_dialog(&mut self, action: super::WelcomeAction) {
        let event = match action {
            super::WelcomeAction::Open => "open",
            super::WelcomeAction::New => "new",
        };
        crate::notify_web(event, "");
    }

    pub(super) fn open_scene_dialog(&mut self) {
        self.launch_scene_dialog(super::WelcomeAction::Open);
    }

    #[cfg(not(target_arch = "wasm32"))]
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
            self.render_format,
            &self.pipeline_layout,
            &shader_source,
        );
    }
}
