// The native application and the browser compile the same scene and shader.
mod rhai_scene;
#[allow(dead_code)] // Also provides the native mesh bounds and Lipschitz helpers.
mod scene;
#[allow(dead_code)] // Also composes native presentation and mesh shaders.
mod shader;

#[cfg(target_arch = "wasm32")]
use web_time as time;
#[cfg(target_arch = "wasm32")]
mod app;
#[cfg(target_arch = "wasm32")]
mod camera;
#[cfg(target_arch = "wasm32")]
mod io;
#[cfg(target_arch = "wasm32")]
mod mesh;
#[cfg(target_arch = "wasm32")]
mod mesh_gpu;
#[cfg(target_arch = "wasm32")]
mod wgpu_layer;
#[cfg(target_arch = "wasm32")]
mod wgpu_util;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct CompiledScene {
    shader: String,
    bounds: [f32; 6],
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl CompiledScene {
    pub fn take_shader(&mut self) -> String {
        std::mem::take(&mut self.shader)
    }

    pub fn bounds(&self) -> Vec<f32> {
        self.bounds.to_vec()
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn compile(source: &str) -> Result<CompiledScene, String> {
    let scene = rhai_scene::compile(source)?;
    let (min, max) = scene.bounds();
    if !min.iter().chain(&max).all(|bound| bound.is_finite()) {
        return Err("シーンの寸法が有限ではありません".to_owned());
    }
    let functions = scene.wgsl();
    Ok(CompiledScene {
        shader: shader::compose(&functions, &functions)?,
        bounds: [min[0], min[1], min[2], max[0], max[1], max[2]],
    })
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn export_stl(
    source: String,
    cell_size_mm: f32,
    simplify_mm: f32,
    on_progress: js_sys::Function,
    on_print: Option<js_sys::Function>,
    signal: Option<web_sys::AbortSignal>,
) -> Result<Vec<u8>, String> {
    use futures_util::future::{AbortHandle, Abortable};

    let cancelled = || "STL の書き出しを中断しました".to_owned();
    if signal.as_ref().is_some_and(web_sys::AbortSignal::aborted) {
        return Err(cancelled());
    }
    let mut output = std::io::Cursor::new(Vec::new());
    let job = mesh::ExportJob {
        source: mesh::ExportSource::Rhai(&source),
        options: mesh::ExportOptions {
            format: mesh::ExportFormat::Stl,
            cell_size_mm,
            simplify_mm,
        },
    };
    let mut report = |event| match event {
        mesh::ExportEvent::Progress(value) => {
            let _ = on_progress.call1(&JsValue::UNDEFINED, &value.into());
        }
        mesh::ExportEvent::ScriptOutput(messages) => {
            if let Some(callback) = &on_print {
                let _ = callback.call1(&JsValue::UNDEFINED, &rhai_output_array(messages));
            }
        }
    };
    let export = job.write_to(&mut output, &mut report);
    if let Some(signal) = signal {
        let (handle, registration) = AbortHandle::new_pair();
        let on_abort = Closure::<dyn FnMut()>::new(move || handle.abort());
        let callback = on_abort.as_ref().unchecked_ref();
        signal
            .add_event_listener_with_callback("abort", callback)
            .map_err(|_| "中断イベントを登録できません".to_owned())?;
        let result = Abortable::new(export, registration).await;
        let _ = signal.remove_event_listener_with_callback("abort", callback);
        result.map_err(|_| cancelled())??;
    } else {
        export.await?;
    }
    Ok(output.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_rhai_and_composes_the_preview_shader() {
        let mut output = compile("sphere(3).move([1, 2, 3]);").unwrap();
        assert_eq!(output.bounds(), [-2.0, -1.0, 0.0, 4.0, 5.0, 6.0]);
        let shader = output.take_shader();
        assert!(shader.contains("fn vs_main("));
        assert!(shader.contains("fn fs_main("));
    }

    #[test]
    fn reports_script_errors() {
        let error = compile("sphere(").err().unwrap();
        assert!(error.starts_with("Rhai:"));
    }
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static VIEWPORT_PROXY: std::cell::OnceCell<winit::event_loop::EventLoopProxy<app::UserEvent>> =
        const { std::cell::OnceCell::new() };
    static HOST_CALLBACK: std::cell::OnceCell<js_sys::Function> =
        const { std::cell::OnceCell::new() };
    static REPORTED_CAMERA_ANGLES: std::cell::Cell<Option<[f32; 2]>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn start_viewport(
    canvas: web_sys::HtmlCanvasElement,
    name: String,
    source: String,
    keyboard_shortcuts: bool,
    callback: js_sys::Function,
) -> Result<(), String> {
    HOST_CALLBACK
        .with(|slot| slot.set(callback))
        .map_err(|_| "ビューは起動済みです".to_owned())?;
    let proxy = app::run_web(
        canvas,
        io::SceneInput::from_text(name, source),
        keyboard_shortcuts,
    )?;
    VIEWPORT_PROXY
        .with(|slot| slot.set(proxy))
        .map_err(|_| "イベントループは起動済みです".to_owned())
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn update_scene(name: String, source: String, fit: bool) -> Result<(), String> {
    send_viewport_event(app::UserEvent::WebSceneChanged {
        input: io::SceneInput::from_text(name, source),
        fit,
    })
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn fit_viewport() -> Result<(), String> {
    send_view_command(app::ViewCommand::ResetCamera)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn toggle_projection() -> Result<(), String> {
    send_view_command(app::ViewCommand::ToggleProjection)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn set_render_resolution(percent: u32) -> Result<(), String> {
    send_view_command(app::ViewCommand::SetRenderResolution(percent))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn set_focus_blur(amount: f32) -> Result<(), String> {
    if !amount.is_finite() {
        return Err("ボケ量が不正です".to_owned());
    }
    send_view_command(app::ViewCommand::SetFocusBlur(amount))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn zoom_viewport(log_delta: f32) -> Result<(), String> {
    if !log_delta.is_finite() {
        return Err("ズーム量が不正です".to_owned());
    }
    send_view_command(app::ViewCommand::Zoom(log_delta.clamp(-1.0, 1.0)))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn set_camera_view(axis: &str) -> Result<(), String> {
    use camera::CameraView::*;
    let view = match axis {
        "+X" => PositiveX,
        "-X" => NegativeX,
        "+Y" => PositiveY,
        "-Y" => NegativeY,
        "+Z" => PositiveZ,
        "-Z" => NegativeZ,
        _ => return Err("カメラの軸が不正です".to_owned()),
    };
    send_view_command(app::ViewCommand::SelectCameraView(view))
}

#[cfg(target_arch = "wasm32")]
fn send_view_command(command: app::ViewCommand) -> Result<(), String> {
    send_viewport_event(app::UserEvent::View(command))
}

#[cfg(target_arch = "wasm32")]
fn send_viewport_event(event: app::UserEvent) -> Result<(), String> {
    VIEWPORT_PROXY.with(|slot| {
        let proxy = slot
            .get()
            .ok_or_else(|| "ビューを起動していません".to_owned())?;
        proxy
            .send_event(event)
            .map_err(|_| "ビューが終了しました".to_owned())
    })
}

#[cfg(target_arch = "wasm32")]
fn notify_web(event: &str, message: &str) {
    notify_web_value(event, &message.into());
}

#[cfg(target_arch = "wasm32")]
fn notify_web_projection(orthographic: bool) {
    notify_web_value("projection", &orthographic.into());
}

#[cfg(target_arch = "wasm32")]
fn rhai_output_array(output: std::collections::VecDeque<String>) -> js_sys::Array {
    output.into_iter().map(JsValue::from).collect()
}

#[cfg(target_arch = "wasm32")]
fn notify_rhai_output(output: std::collections::VecDeque<String>) {
    if !output.is_empty() {
        notify_web_value("rhai_log", &rhai_output_array(output));
    }
}

#[cfg(target_arch = "wasm32")]
fn notify_web_camera(camera: camera::Camera) {
    let angles = [camera.yaw, camera.pitch];
    if REPORTED_CAMERA_ANGLES.with(|reported| reported.replace(Some(angles))) == Some(angles) {
        return;
    }
    let ([rx, ry, rz], [ux, uy, uz]) = camera.screen_axes();
    let axes = js_sys::Float32Array::from(&[rx, ry, rz, ux, uy, uz][..]);
    notify_web_value("camera", axes.as_ref());
}

#[cfg(target_arch = "wasm32")]
fn notify_web_value(event: &str, value: &JsValue) {
    HOST_CALLBACK.with(|slot| {
        if let Some(callback) = slot.get() {
            let _ = callback.call2(&JsValue::UNDEFINED, &event.into(), value);
        }
    });
}
