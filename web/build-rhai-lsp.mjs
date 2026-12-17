import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { generateSdfCompletions } from "./sdf-completions.mjs";

const web = fileURLToPath(new URL(".", import.meta.url));
const checkout = process.argv[2] ?? resolve(web, "vendor/rhai-lsp");
const manifest = resolve(checkout, "crates/rhai-wasm/Cargo.toml");
if (!existsSync(manifest)) {
  console.error("Rhai LSP checkout is missing. Run git submodule update --init web/vendor/rhai-lsp from the repository root, or pass a checkout path to build:lsp.");
  process.exit(2);
}

const target = resolve(web, "../target/rhai-lsp-wasm");
const output = resolve(web, "public/app/lsp");
mkdirSync(output, { recursive: true });

function run(command, args) {
  const result = spawnSync(command, args, { cwd: web, stdio: "inherit" });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

run("cargo", [
  "build", "--release", "--target", "wasm32-unknown-unknown",
  "--manifest-path", manifest, "--target-dir", target,
]);
run("wasm-bindgen", [
  resolve(target, "wasm32-unknown-unknown/release/rhai_wasm.wasm"),
  "--target", "web", "--out-dir", output, "--no-typescript",
]);
run("cargo", [
  "run", "--locked", "--manifest-path", "../Cargo.toml", "--features", "rhai-lsp-definitions",
  "--", "--rhai-definitions", resolve(output, "trifolae.d.rhai"),
]);
copyFileSync(resolve(web, "lsp/Rhai.toml"), resolve(output, "Rhai.toml"));
copyFileSync(resolve(checkout, "LICENSE.md"), resolve(output, "LICENSE.md"));
generateSdfCompletions();
