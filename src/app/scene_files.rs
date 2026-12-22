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
    #[cfg(not(target_arch = "wasm32"))]
    Pipeline(String),
}

impl std::fmt::Display for SceneLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Script(error) => write!(f, "シーン記述のエラー: {error}"),
            Self::Shader(error) => write!(f, "WESLシェーダーの生成に失敗: {error}"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Pipeline(error) => write!(f, "描画パイプラインを作成できません: {error}"),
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

#[cfg(not(target_arch = "wasm32"))]
const SCENE_PIPELINE_CACHE_SIZE: usize = 4;

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub(super) struct SceneLoadQueue {
    revision: u64,
    running: Option<u64>,
    queued: bool,
    fit_pending: bool,
    cached_pipelines: VecDeque<(String, wgpu::RenderPipeline)>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SceneLoadQueue {
    pub(super) fn is_loading(&self) -> bool {
        self.running.is_some() || self.queued
    }

    fn request(&mut self, fit: bool) {
        self.revision = self.revision.wrapping_add(1);
        self.queued = true;
        self.fit_pending |= fit;
    }

    fn remember(&mut self, functions: &str, pipeline: &wgpu::RenderPipeline) {
        self.cached_pipelines
            .retain(|(source, _)| source != functions);
        self.cached_pipelines
            .push_front((functions.to_owned(), pipeline.clone()));
        self.cached_pipelines.truncate(SCENE_PIPELINE_CACHE_SIZE);
    }

    fn start(&mut self) -> Option<u64> {
        if self.running.is_some() || !self.queued {
            return None;
        }
        self.queued = false;
        self.running = Some(self.revision);
        self.running
    }

    fn finish(&mut self, revision: u64) -> bool {
        if self.running != Some(revision) {
            return false;
        }
        self.running = None;
        revision == self.revision
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct ScenePipelineReady {
    revision: u64,
    result: Result<ScenePipelines, SceneLoadError>,
    output: VecDeque<String>,
}

#[cfg(not(target_arch = "wasm32"))]
struct ScenePipelines {
    scene: Scene,
    functions: String,
    pipeline: wgpu::RenderPipeline,
    settled: Option<wgpu::RenderPipeline>,
}

impl State {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn reload_scene_if_changed(&mut self) {
        match self.scene_input.poll_update() {
            Ok(Some(_)) => self.queue_scene_load(false),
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
        self.queue_scene_load(true);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn queue_scene_load(&mut self, fit: bool) {
        if !self.scene_load.is_loading() {
            self.push_log("シーンを読み込み中…");
        }
        self.scene_load.request(fit);
        self.start_scene_pipeline();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_scene_pipeline(&mut self) {
        let Some(revision) = self.scene_load.start() else {
            return;
        };
        // A document switch can display the new scene as soon as its own pipeline is ready.
        let previous = (!self.scene_load.fit_pending).then(|| self.current_functions.clone());
        let cached_pipelines = self.scene_load.cached_pipelines.clone();
        let source = self.scene_input.source().text.clone();
        let device = self.device.clone();
        let layout = self.pipeline_layout.clone();
        let format = self.render_format;
        let proxy = self.event_loop_proxy.clone();
        let spawn = std::thread::Builder::new()
            .name("scene-pipeline".into())
            .spawn(move || {
                let (scene, output) = rhai_scene::compile_with_output(&source);
                let result = scene.map_err(SceneLoadError::Script).and_then(|scene| {
                    let functions = scene.wgsl();
                    let build = |from: &str| {
                        let shader =
                            shader::compose(from, &functions).map_err(SceneLoadError::Shader)?;
                        wgpu_layer::create_checked_pipeline(&device, format, &layout, &shader)
                            .map_err(|error| SceneLoadError::Pipeline(error.to_string()))
                    };
                    let cached = cached_pipelines
                        .into_iter()
                        .find(|(source, _)| source == &functions)
                        .map(|(_, pipeline)| pipeline);
                    let settled = match cached {
                        Some(pipeline) => pipeline,
                        None => build(&functions)?,
                    };
                    let (pipeline, settled) =
                        if let Some(previous) = previous.filter(|source| source != &functions) {
                            (build(&previous)?, Some(settled))
                        } else {
                            (settled, None)
                        };
                    Ok(ScenePipelines {
                        scene,
                        functions,
                        pipeline,
                        settled,
                    })
                });
                let _ = proxy.send_event(UserEvent::ScenePipelineReady(Box::new(
                    ScenePipelineReady {
                        revision,
                        result,
                        output,
                    },
                )));
            });
        if let Err(error) = spawn {
            self.complete_scene_pipeline(ScenePipelineReady {
                revision,
                result: Err(SceneLoadError::Pipeline(error.to_string())),
                output: VecDeque::new(),
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn complete_scene_pipeline(&mut self, ready: ScenePipelineReady) {
        if let Ok(pipelines) = &ready.result {
            self.scene_load.remember(
                &pipelines.functions,
                pipelines.settled.as_ref().unwrap_or(&pipelines.pipeline),
            );
        }
        if self.scene_load.finish(ready.revision) {
            let fit = self.scene_load.fit_pending;
            let result = ready.result.map(|pipelines| {
                let morph = pipelines.settled.is_some();
                self.settled_pipeline = pipelines.settled;
                self.install_scene_pipeline(
                    pipelines.scene,
                    pipelines.functions,
                    pipelines.pipeline,
                    morph,
                    fit,
                );
                self.scene_load.fit_pending = false;
            });
            if fit && result.is_ok() {
                self.push_log(&format!(
                    "{}を読み込みました",
                    self.scene_input.source().name
                ));
            }
            self.report_scene_update(
                SceneUpdate {
                    result,
                    output: ready.output,
                },
                !fit,
            );
        }
        self.start_scene_pipeline();
        self.redraw_requested = true;
        self.fps_refresh_only = false;
        self.window.request_redraw();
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

    #[cfg(target_arch = "wasm32")]
    fn apply_current_scene(&mut self, fit: bool) -> SceneUpdate {
        let (prepared, output) = prepare_scene(
            &self.scene_input.source().text,
            Some(&self.current_functions),
        );
        let result = prepared.map(|prepared| {
            let pipeline = wgpu_layer::create_pipeline(
                &self.device,
                self.render_format,
                &self.pipeline_layout,
                &prepared.shader,
            );
            self.install_scene_pipeline(prepared.scene, prepared.functions, pipeline, true, fit);
        });
        SceneUpdate { result, output }
    }

    fn install_scene_pipeline(
        &mut self,
        scene: Scene,
        functions: String,
        pipeline: wgpu::RenderPipeline,
        morph: bool,
        fit: bool,
    ) {
        self.pipeline = pipeline;
        self.current_functions = functions;
        let (new_min, new_max) = scene.bounds();
        self.render_bounds = if morph {
            let (old_min, old_max) = self.scene.bounds();
            (
                std::array::from_fn(|axis| old_min[axis].min(new_min[axis])),
                std::array::from_fn(|axis| old_max[axis].max(new_max[axis])),
            )
        } else {
            (new_min, new_max)
        };
        self.scene = scene;
        self.camera.morph = if morph { 0.0 } else { 1.0 };
        self.morph_started = Instant::now();
        if fit {
            self.held_camera_keys.clear();
            self.keyboard_camera_suppressed = false;
            self.apply_view_command(ViewCommand::ResetCamera);
        } else {
            self.update_camera();
        }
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
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(pipeline) = self.settled_pipeline.take() {
            self.pipeline = pipeline;
        }
        #[cfg(target_arch = "wasm32")]
        {
            let shader_source = shader::compose(&self.current_functions, &self.current_functions)
                .expect("compose settled scene shader");
            self.pipeline = wgpu_layer::create_pipeline(
                &self.device,
                self.render_format,
                &self.pipeline_layout,
                &shader_source,
            );
        }
        self.render_bounds = self.scene.bounds();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scene_load_queue_discards_superseded_results_and_keeps_the_latest_request() {
        let mut queue = SceneLoadQueue::default();
        queue.request(false);
        let first = queue.start().unwrap();
        queue.request(true);
        queue.request(false);
        assert!(queue.start().is_none());
        assert!(!queue.finish(first));
        assert!(queue.is_loading());
        let latest = queue.start().unwrap();
        assert_eq!(latest, first + 2);
        assert!(queue.fit_pending);
        assert!(!queue.finish(first));
        assert!(queue.is_loading());
        assert!(queue.finish(latest));
        assert!(!queue.is_loading());
    }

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
