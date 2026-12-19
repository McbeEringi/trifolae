use std::collections::VecDeque;

use crate::time::Instant;

use crate::{io, rhai_scene, scene::Scene, shader, wgpu_layer};

#[cfg(not(target_arch = "wasm32"))]
use super::UserEvent;
use super::{State, ViewCommand};

pub(super) struct PreparedScene {
    pub scene: Scene,
    pub functions: String,
    pub shader: String,
}

#[derive(Debug)]
pub(super) enum SceneLoadError {
    Script(String),
    Shader(String),
}

impl std::fmt::Display for SceneLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Script(error) => write!(f, "シーン記述のエラー: {error}"),
            Self::Shader(error) => write!(f, "WESLシェーダーの生成に失敗: {error}"),
        }
    }
}

pub(super) fn prepare_scene(
    source: &str,
    previous_functions: Option<&str>,
) -> (Result<PreparedScene, SceneLoadError>, VecDeque<String>) {
    let (result, output) = rhai_scene::compile_with_output(source);
    let prepared = result.map_err(SceneLoadError::Script).and_then(|scene| {
        let functions = scene.wgsl();
        let shader = shader::compose(previous_functions.unwrap_or(&functions), &functions)
            .map_err(SceneLoadError::Shader)?;
        Ok(PreparedScene {
            scene,
            functions,
            shader,
        })
    });
    (prepared, output)
}

struct SceneUpdate {
    result: Result<(), SceneLoadError>,
    output: VecDeque<String>,
}

impl State {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn reload_scene_if_changed(&mut self) {
        match self.scene_input.poll_update() {
            Ok(Some(_)) => {
                let update = self.apply_current_scene(false);
                self.report_scene_update(update, true);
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
        let update = self.apply_current_scene(true);
        self.report_scene_update(update, false);
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn set_web_scene(&mut self, input: io::SceneInput, fit: bool) {
        crate::notify_web("scene_reload", "");
        self.scene_input = input;
        self.web_fit_pending |= fit;
        let fit = self.web_fit_pending;
        let update = self.apply_current_scene(fit);
        if update.result.is_ok() {
            self.web_fit_pending = false;
        }
        self.report_scene_update(update, !fit);
    }

    fn apply_current_scene(&mut self, fit: bool) -> SceneUpdate {
        let (prepared, output) = prepare_scene(
            &self.scene_input.source().text,
            Some(&self.current_functions),
        );
        let result = prepared.map(|prepared| {
            self.pipeline = wgpu_layer::create_pipeline(
                &self.device,
                self.render_format,
                &self.pipeline_layout,
                &prepared.shader,
            );
            self.current_functions = prepared.functions;
            let (old_min, old_max) = self.scene.bounds();
            let (new_min, new_max) = prepared.scene.bounds();
            self.render_bounds = (
                std::array::from_fn(|axis| old_min[axis].min(new_min[axis])),
                std::array::from_fn(|axis| old_max[axis].max(new_max[axis])),
            );
            self.scene = prepared.scene;
            self.camera.morph = 0.0;
            self.morph_started = Instant::now();
            if fit {
                self.held_camera_keys.clear();
                self.keyboard_camera_suppressed = false;
                self.apply_view_command(ViewCommand::ResetCamera);
            } else {
                self.update_camera();
            }
        });
        SceneUpdate { result, output }
    }

    fn report_scene_update(&mut self, update: SceneUpdate, reloaded: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::notify_rhai_output(update.output);
        #[cfg(not(target_arch = "wasm32"))]
        for message in update.output {
            self.push_log(&message);
        }
        match update.result {
            Ok(()) => {
                if reloaded {
                    let message = format!("{}を再読み込みしました", self.scene_input.source().name);
                    eprintln!("{message}");
                    self.push_log(&message);
                }
                #[cfg(target_arch = "wasm32")]
                crate::notify_web("scene", "");
            }
            Err(error) => {
                eprintln!("{error}（前回の表示を維持）");
                #[cfg(target_arch = "wasm32")]
                crate::notify_web("scene", &error.to_string());
                #[cfg(not(target_arch = "wasm32"))]
                self.push_log(&error.to_string());
            }
        }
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
        self.render_bounds = self.scene.bounds();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepares_initial_and_reloaded_scenes_with_script_output() {
        let (initial, _) = prepare_scene("sphere(3);", None);
        let initial = initial.unwrap();
        assert!(initial.shader.contains("fn fs_main("));

        let (invalid, output) = prepare_scene(
            r#"print("before error"); throw "stop";"#,
            Some(&initial.functions),
        );
        assert!(matches!(invalid, Err(SceneLoadError::Script(_))));
        assert_eq!(output, ["before error"]);

        let (edited, _) = prepare_scene("sphere(5);", Some(&initial.functions));
        let edited = edited.unwrap();
        assert_eq!(edited.scene.bounds(), ([-5.0; 3], [5.0; 3]));
        assert_ne!(edited.functions, initial.functions);
        assert!(edited.shader.contains("fn fs_main("));
    }
}
