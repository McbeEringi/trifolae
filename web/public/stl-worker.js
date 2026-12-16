import init, { export_stl } from "./wasm/trifolae_web_engine.js";

self.onmessage = async ({ data: { source, cellSize, tolerance } }) => {
  if (!self.navigator.gpu) {
    self.postMessage({ type: "unsupported" });
    return;
  }
  try {
    await init();
    self.postMessage({ type: "started" });
    let lastPercent = -1;
    const bytes = await export_stl(source, cellSize, tolerance, progress => {
      const percent = Math.floor(progress * 100);
      if (percent !== lastPercent) {
        lastPercent = percent;
        self.postMessage({ type: "progress", progress });
      }
    }, messages => self.postMessage({ type: "rhai_log", messages }));
    self.postMessage({ type: "done", bytes }, [bytes.buffer]);
  } catch (error) {
    self.postMessage({ type: "error", message: String(error) });
  }
};
