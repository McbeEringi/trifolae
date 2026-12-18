import { initializeEngine } from "./engine.js";
import { compile, export_stl } from "./wasm/trifolae_web_engine.js";

export async function compileShader(source) {
  await initializeEngine();
  const scene = compile(source);
  try {
    return scene.take_shader();
  } finally {
    scene.free();
  }
}

async function exportInWorker(input, { onProgress, onLog, onExecution, signal }) {
  signal.throwIfAborted();
  let worker;
  try {
    worker = new Worker(new URL("./stl-worker.js", import.meta.url), { type: "module" });
  } catch {
    return null;
  }
  let onAbort;
  try {
    return await new Promise((resolve, reject) => {
      onAbort = () => reject(signal.reason);
      signal.addEventListener("abort", onAbort, { once: true });
      worker.onmessage = ({ data }) => {
        if (signal.aborted) return;
        switch (data.type) {
          case "started": onExecution?.("worker"); break;
          case "progress": onProgress?.(data.progress); break;
          case "rhai_log": onLog?.(data.messages); break;
          case "done": resolve(data.bytes); break;
          case "unsupported": resolve(null); break;
          case "error": reject(new Error(data.message)); break;
        }
      };
      worker.onerror = event => reject(new Error(event.message || "STL ワーカーを起動できません"));
      worker.onmessageerror = () => reject(new Error("STL ワーカーの応答を読み取れません"));
      worker.postMessage(input);
    });
  } finally {
    signal.removeEventListener("abort", onAbort);
    worker.terminate();
  }
}

export async function exportStl(source, {
  cellSizeMm, toleranceMm = 0, signal = new AbortController().signal,
  onProgress, onLog, onExecution, allowMainThread,
}) {
  const options = { onProgress, onLog, onExecution, signal };
  const bytes = await exportInWorker({ source, cellSize: cellSizeMm, tolerance: toleranceMm }, options);
  signal.throwIfAborted();
  if (bytes) return bytes;

  if (!navigator.gpu) throw new Error("このブラウザでは WebGPU を利用できません。");
  if (!await allowMainThread?.()) throw new DOMException("STL の書き出しを中止しました。", "AbortError");
  signal.throwIfAborted();
  await initializeEngine();
  signal.throwIfAborted();
  onExecution?.("main");
  return export_stl(source, cellSizeMm, toleranceMm, onProgress ?? (() => {}), onLog, signal);
}
