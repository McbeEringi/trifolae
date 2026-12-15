import { fileURLToPath } from "node:url";
import { Miniflare } from "miniflare";
import config from "./cloudflare.config.ts";
import { generateSdfCompletions } from "./sdf-completions.mjs";

generateSdfCompletions();
const { name, compatibilityDate, assets } = config.worker;
const server = new Miniflare({
  host: "127.0.0.1",
  port: 8787,
  workers: [{
    config: {
      name,
      compatibilityDate,
      // Miniflare requires a module when it assembles the local runtime.
      manifest: {
        mainModule: "dev-worker.js",
        modules: {
          "dev-worker.js": {
            type: "esm",
            contents: 'export default { fetch: () => new Response("Not Found", { status: 404 }) };',
          },
        },
      },
      assets: {
        ...assets,
        directory: fileURLToPath(new URL("./public/", import.meta.url)),
      },
    },
  }],
});

console.log(new URL(`${assets.basePath}/`, await server.ready).href);

for (const signal of ["SIGINT", "SIGTERM"]) {
  process.once(signal, () => void server.dispose());
}
