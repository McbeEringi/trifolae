import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { generateSdfCompletions } from "./sdf-completions.mjs";

const web = fileURLToPath(new URL(".", import.meta.url));
const target = "../target/web-engine";
generateSdfCompletions();

function run(command, args) {
  const result = spawnSync(command, args, { cwd: web, stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

run("cargo", [
  "build", "--locked", "--release", "--target", "wasm32-unknown-unknown",
  "--manifest-path", "engine/Cargo.toml", "--target-dir", target,
]);
run("wasm-bindgen", [
  `${target}/wasm32-unknown-unknown/release/trifolae_web_engine.wasm`,
  "--target", "web", "--out-dir", "public/app/core/wasm", "--no-typescript",
  "--remove-name-section",
]);
copyFileSync(
  new URL("../assets/bontan.rhai", import.meta.url),
  new URL("public/app/alpha/bontan.rhai", import.meta.url),
);

const app = new URL("public/app/", import.meta.url);
const offlineAssets = [
  "alpha/",
  "alpha/app.js",
  "alpha/style.css",
  "alpha/camera-indicator.js",
  "alpha/stl-export.js",
  "alpha/bontan.rhai",
  "alpha/manifest.webmanifest",
  "alpha/icon-192.png",
  "alpha/icon-512.png",
  "alpha/icon.svg",
  "core/engine.js",
  "core/trifolae.js",
  "core/scene-pipeline.js",
  "core/export.js",
  "core/stl-worker.js",
  "core/wasm/trifolae_web_engine.js",
  "core/wasm/trifolae_web_engine_bg.wasm",
  "lib/editor.js",
  "lib/rhai-completion.js",
  "lib/rhai-language.js",
  "lib/sdf-completions.js",
  "lib/storage.js",
];
const hash = createHash("sha256");
for (const asset of ["service-worker.js", ...offlineAssets]) {
  const path = asset.endsWith("/") ? asset + "index.html" : asset;
  const bytes = readFileSync(new URL(path, app));
  hash.update(`${path}:${bytes.length}:`);
  hash.update(bytes);
}
const version = hash.digest("hex").slice(0, 16);
writeFileSync(new URL("offline-assets.js", app),
  `const TRIFOLAE_OFFLINE = ${JSON.stringify({ version, assets: offlineAssets })};\n`);
