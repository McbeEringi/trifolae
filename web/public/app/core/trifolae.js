import { initializeEngine } from "./engine.js";
import {
  fit_viewport,
  set_camera_view,
  set_focus_blur,
  set_render_resolution,
  start_viewport,
  toggle_projection,
  update_scene,
  zoom_viewport,
} from "./wasm/trifolae_web_engine.js";

export async function createViewport(canvas, {
  scene, keyboardShortcuts = true, onSceneReload, onSceneResult, onCameraChange, onProjectionChange, onLog, onError, onFileCommand,
}) {
  await initializeEngine();
  return new Promise((resolve, reject) => {
    let ready = false;
    const viewport = {
      setScene({ name, source }, { fitCamera = false } = {}) {
        update_scene(name, source, fitCamera);
      },
      resetCamera: () => fit_viewport(),
      setCameraAxis: axis => set_camera_view(axis),
      toggleProjection: () => toggle_projection(),
      zoomBy: logDelta => zoom_viewport(logDelta),
      setPreviewResolution: percent => set_render_resolution(percent),
      setFocusBlur: amount => set_focus_blur(amount),
    };

    function zoomFromWheel(event) {
      event.preventDefault();
      if (!event.ctrlKey) return;
      event.stopImmediatePropagation();
      const scale = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? canvas.clientHeight : 1;
      const pixels = event.deltaY * scale;
      if (pixels) {
        try {
          viewport.zoomBy(pixels * 0.01);
        } catch (error) {
          onLog?.([String(error)]);
        }
      }
    }

    const preventContextMenu = event => event.preventDefault();

    start_viewport(canvas, scene.name, scene.source, keyboardShortcuts, (event, value) => {
      switch (event) {
        case "ready":
          ready = true;
          canvas.addEventListener("wheel", zoomFromWheel, { capture: true, passive: false });
          if (!keyboardShortcuts) canvas.addEventListener("contextmenu", preventContextMenu);
          resolve({ ...viewport, initialPreviewResolution: Number(value) });
          break;
        case "camera":
          onCameraChange?.(value);
          break;
        case "projection":
          onProjectionChange?.(value);
          break;
        case "scene_reload":
          onSceneReload?.();
          break;
        case "scene":
          onSceneResult?.({ error: value || null });
          break;
        case "rhai_log":
          onLog?.(value);
          break;
        case "error":
          canvas.removeEventListener("wheel", zoomFromWheel, true);
          canvas.removeEventListener("contextmenu", preventContextMenu);
          if (ready) onError?.(new Error(value));
          else reject(new Error(value));
          break;
        case "new":
        case "open":
          onFileCommand?.(event);
          break;
      }
    });
  });
}
