import { spawnSync } from "node:child_process";
import { copyFileSync } from "node:fs";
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
  "--target", "web", "--out-dir", "public/app/wasm", "--no-typescript",
  "--remove-name-section",
]);
copyFileSync(
  new URL("../assets/bontan.rhai", import.meta.url),
  new URL("public/app/bontan.rhai", import.meta.url),
);
