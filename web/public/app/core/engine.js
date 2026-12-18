import init from "./wasm/trifolae_web_engine.js";

let enginePromise;

export function initializeEngine() {
  return enginePromise ??= init().catch(error => {
    enginePromise = undefined;
    throw error;
  });
}
