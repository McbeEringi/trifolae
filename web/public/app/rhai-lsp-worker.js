import init, { initialize, create_lsp } from "./lsp/rhai_wasm.js";
import sdfCompletions from "./sdf-completions.js";
import { createLspCompletion } from "./rhai-lsp-completion.js";

const root = "/trifolae";
const configPath = `${root}/Rhai.toml`;
const definitionsPath = `${root}/trifolae.d.rhai`;

async function loadAsset(name) {
  const response = await fetch(new URL(`./lsp/${name}`, import.meta.url));
  if (!response.ok) throw new Error(`${name} の読み込みに失敗しました (HTTP ${response.status})`);
  return new Uint8Array(await response.arrayBuffer());
}

async function start() {
  const [, config, definitions] = await Promise.all([
    init(), loadAsset("Rhai.toml"), loadAsset("trifolae.d.rhai"),
  ]);
  const files = new Map([[configPath, config], [definitionsPath, definitions]]);
  const decoder = new TextDecoder();
  const respond = message => self.postMessage(JSON.stringify(message));
  const completions = createLspCompletion(sdfCompletions, respond);
  initialize();
  const server = create_lsp({
    js_env_var: () => undefined,
    js_atty_stderr: () => false,
    js_on_stdin: async () => new Uint8Array(),
    js_on_stdout: async bytes => bytes.length,
    js_on_stderr: async bytes => {
      console.debug(decoder.decode(bytes, { stream: true }));
      return bytes.length;
    },
    // Rhai.toml includes *.rhai in this virtual workspace.
    js_glob_files: pattern => pattern === `${root}/*.rhai` ? [definitionsPath] : [],
    js_read_file: async path => {
      const contents = files.get(path);
      if (!contents) throw new Error(`仮想ファイルが見つかりません: ${path}`);
      return contents;
    },
    js_write_file: async () => { throw new Error("Rhai LSP の仮想ワークスペースは読み取り専用です"); },
    js_sleep: ms => new Promise(resolve => setTimeout(resolve, ms)),
    js_is_absolute: path => path.startsWith("/"),
    js_cwd: () => root,
    js_discover_rhai_config: path => path === root || path === `${root}/` ? configPath : undefined,
    js_is_dir: path => path === root || path === `${root}/`,
    js_url_to_file_path: value => {
      const url = new URL(value);
      if (url.protocol === "file:" && (url.pathname === root || url.pathname.startsWith(`${root}/`))) {
        return decodeURIComponent(url.pathname);
      }
    },
  }, {
    js_on_message(message) {
      if (message.method === "workspace/configuration") {
        // Use the server defaults for the virtual workspace.
        queueMicrotask(() => server.send({
          jsonrpc: "2.0",
          id: message.id,
          result: message.params.items.map(() => ({})),
        }));
        return;
      }
      respond(completions.reply(message));
    },
  });
  self.addEventListener("message", event => {
    try {
      const message = JSON.parse(event.data);
      if (completions.forward(message)) server.send(message);
    } catch (error) {
      self.postMessage({ error: String(error) });
    }
  });
  self.postMessage(JSON.stringify({ rootUri: `file://${root}/` }));
}

start().catch(error => self.postMessage({ error: String(error) }));
