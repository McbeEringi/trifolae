import init, { compile } from "./wasm/trifolae_web_engine.js";

let ready;

self.onmessage = async ({ data: source }) => {
  try {
    ready ??= init();
    await ready;
    const result = compile(source);
    try {
      const bounds = result.bounds();
      self.postMessage({ shader: result.take_shader(), bounds }, [bounds.buffer]);
    } finally {
      result.free();
    }
  } catch (error) {
    self.postMessage({ error: String(error) });
  }
};
