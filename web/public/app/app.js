import { createCameraIndicator } from "./camera-indicator.js";
import { withSdfCompletions } from "./rhai-completion.js";
import { rhaiParser } from "./rhai-language.js";
import { loadWorkspace, saveScene } from "./storage.js";
import { setupStlExport } from "./stl-export.js";

const DEFAULT_SCENE = `// Trifolae scene
sphere(10);
`;

const element = id => document.getElementById(id);
const source = element("source");
const scenePicker = element("scenes");
const shaderButton = element("shader");
const fitButton = element("fit");
const canvas = element("view");
const resolution = element("resolution");
const cameraIndicator = element("camera-indicator");
const appLog = element("app-log");
let lastLogMessage;

function appendLog(messages) {
  const footer = appLog.parentElement;
  const atEnd = footer.scrollHeight - footer.scrollTop - footer.clientHeight < 2;
  for (const message of [].concat(messages).slice(-256)) {
    appLog.append(`${message}\n`);
    lastLogMessage = message;
  }
  while (appLog.childNodes.length > 256) appLog.firstChild.remove();
  if (atEnd) footer.scrollTop = footer.scrollHeight;
}

let engine;
let viewportStarted = false;
let editor;
let sceneLsp;
let timer;
let revision = 0;
let fitOnNextScene = true;
let saving = Promise.resolve();
const scenes = new Map();
let activeScene;
let replacing = false;

const text = () => editor ? editor.state.doc.toString() : source.value;
const setText = value => {
  if (editor) {
    editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: value } });
  } else {
    source.value = value;
  }
};

function schedulePreview() {
  clearTimeout(timer);
  timer = setTimeout(() => {
    if (!viewportStarted) return;
    try {
      engine.update_scene(activeScene.name, text(), fitOnNextScene);
      fitOnNextScene = false;
    } catch (error) {
      appendLog(String(error));
    }
  }, 250);
}

function changeDocument() {
  if (replacing) return;
  revision += 1;
  schedulePreview();
  activeScene.source = text();
  queueSave();
}

function queueSave() {
  const snapshot = { ...activeScene };
  const savingRevision = revision;
  const reportSaved = message => {
    if (savingRevision === revision && lastLogMessage !== message) appendLog(message);
  };
  // Queue saves in edit order so an earlier transaction cannot restore older text.
  saving = saving.then(
    () => saveScene(snapshot),
  ).then(
    () => reportSaved("端末内に保存済み"),
    () => reportSaved("端末内に保存できません"),
  );
}

function selectScene(scene, save = true) {
  activeScene = scene;
  scenePicker.value = scene.id;
  fitOnNextScene = true;
  replacing = true;
  try {
    sceneLsp?.setScene(null);
    setText(scene.source);
    sceneLsp?.setScene(scene);
  } finally {
    replacing = false;
  }
  if (save) changeDocument();
}

function rememberScene(scene) {
  scenes.set(scene.id, scene);
  scenePicker.append(new Option(scene.name, scene.id));
  return scene;
}

function newScene(name, value) {
  const stem = name.replace(/\.rhai$/i, "");
  const names = new Set(Array.from(scenes.values(), scene => scene.name));
  let candidate = name;
  for (let i = 2; names.has(candidate); i++) candidate = `${stem}-${i}.rhai`;
  return rememberScene({ id: crypto.randomUUID(), name: candidate, source: value });
}

function download(filename, contents, type = "text/plain;charset=utf-8") {
  const url = URL.createObjectURL(new Blob([contents], { type }));
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}

let restoredScene;
try {
  const saved = await loadWorkspace();
  saved.scenes.forEach(rememberScene);
  restoredScene = scenes.get(saved.active) ?? saved.scenes[0];
} catch {
  appendLog("端末内の保存データを読み込めません");
}
if (!restoredScene) {
  try {
    const response = await fetch(new URL("./bontan.rhai", import.meta.url));
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    restoredScene = newScene("bontan.rhai", await response.text());
  } catch (error) {
    appendLog(`初期シーンの読み込みに失敗しました。 ${error}`);
    restoredScene = newScene("scene.rhai", DEFAULT_SCENE);
  }
}
selectScene(restoredScene, false);
source.disabled = false;
source.addEventListener("input", changeDocument);
for (const id of ["scenes", "new", "open", "save"]) element(id).disabled = false;

const useRhaiLsp = new URLSearchParams(location.search).get("lsp") === "1";

Promise.all([
  import("https://cm.6ca.me/index.mjs"),
  useRhaiLsp ? { default: [] } : import("./sdf-completions.js").catch(() => ({ default: [] })),
]).then(([cm, { default: completions }]) => {
  const {
    EditorView, EditorSelection, StreamLanguage, Compartment,
    acceptCompletion, startCompletion, keymap, setup, touchPanel,
  } = cm;
  const lspCompartment = useRhaiLsp && Compartment ? new Compartment() : null;
  if (useRhaiLsp && !lspCompartment) appendLog("Rhai LSP には CodeMirror の Compartment が必要です。");
  editor = new EditorView({
    parent: element("editor"),
    doc: source.value,
    extensions: [
      keymap.of([{ key: "Tab", run: acceptCompletion }]),
      setup,
      touchPanel(),
      lspCompartment?.of([]) ?? [],
      StreamLanguage ? StreamLanguage.define(useRhaiLsp
        ? rhaiParser : withSdfCompletions(completions, { EditorSelection, startCompletion })) : [],
      EditorView.contentAttributes.of({ "aria-label": "Rhai ソース" }),
      EditorView.updateListener.of(update => {
        if (update.docChanged) changeDocument();
        if (sceneLsp && update.transactions.some(transaction => transaction.isUserEvent("input.complete"))) {
          const cursor = update.state.selection.main.head;
          const line = update.state.doc.lineAt(cursor);
          if (/\b\w+[ \t]*\($/.test(update.state.sliceDoc(line.from, cursor)) &&
              /^[ \t]*\)/.test(update.state.sliceDoc(cursor, line.to))) {
            queueMicrotask(() => {
              if (sceneLsp && update.view.state === update.state) startCompletion(update.view);
            });
          }
        }
      }),
    ],
  });
  source.hidden = true;
  if (lspCompartment) {
    Promise.all([
      import("./rhai-lsp.js"),
      import("https://cm.6ca.me/lsp-client.mjs"),
    ]).then(([{ connectRhaiLsp }, lsp]) =>
      connectRhaiLsp(editor, lspCompartment, lsp, error => {
        sceneLsp = undefined;
        appendLog(`Rhai LSP が切断されました。 ${error.message}`);
      }),
    ).then(connection => {
      sceneLsp = connection;
      sceneLsp.setScene(activeScene);
      appendLog("Rhai LSP に接続しました。");
    }).catch(error => appendLog(`Rhai LSP に接続できません。 ${error}`));
  }
}).catch(() => {
  // The textarea remains available when the editor host cannot be reached.
});

scenePicker.onchange = () => selectScene(scenes.get(scenePicker.value));
element("new").onclick = () => selectScene(newScene("scene.rhai", DEFAULT_SCENE));
element("open").onclick = () => element("file").click();
element("file").onchange = async ({ target }) => {
  const file = target.files[0];
  target.value = "";
  if (!file) return;
  const requested = revision;
  try {
    const value = await file.text();
    if (requested === revision) selectScene(newScene(file.name, value));
  } catch {
    appendLog(`${file.name} を読み込めません。`);
  }
};
element("save").onclick = () => download(activeScene.name, text());
shaderButton.onclick = () => {
  try {
    const scene = engine.compile(text());
    try {
      download(activeScene.name.replace(/\.rhai$/i, "") + ".wgsl", scene.take_shader());
    } finally {
      scene.free();
    }
  } catch (error) {
    appendLog(String(error));
  }
};
function viewportAction(action) {
  try {
    action();
  } catch (error) {
    appendLog(String(error));
  }
}

function showResolution(percent) {
  resolution.value = percent;
  const label = `${resolution.value}%`;
  element("resolution-value").value = label;
  resolution.setAttribute("aria-valuetext", label);
}

fitButton.onclick = () => viewportAction(() => engine.fit_viewport());
resolution.oninput = () => {
  showResolution(resolution.value);
  viewportAction(() => engine.set_render_resolution(resolution.valueAsNumber));
};
const showCamera = createCameraIndicator(cameraIndicator, axis =>
  viewportAction(() => engine.set_camera_view(axis)));
canvas.addEventListener("wheel", event => {
  if (!viewportStarted || !event.ctrlKey) return;
  event.preventDefault();
  // Do not let winit also interpret this gesture as a two-finger scroll.
  event.stopImmediatePropagation();
  const mode = event.deltaMode;
  const pixels = event.deltaY * (mode === 1 ? 16 : mode === 2 ? canvas.clientHeight : 1);
  if (pixels) viewportAction(() => engine.zoom_viewport(pixels * 0.01));
}, { capture: true, passive: false });

appendLog("WebGPU を初期化中…");
try {
  const wasm = await import("./wasm/trifolae_web_engine.js");
  await wasm.default();
  engine = wasm;
  setupStlExport(wasm, () => ({ name: activeScene.name, source: text() }), download, appendLog);
  shaderButton.disabled = false;
  viewportStarted = true;
  wasm.start_viewport(canvas, activeScene.name, text(), (event, message) => {
    switch (event) {
      case "ready":
        appendLog("WebGPU の初期化が完了しました。");
        fitButton.disabled = false;
        showResolution(message);
        resolution.disabled = false;
        break;
      case "camera":
        showCamera(message);
        break;
      case "scene_start":
        appLog.replaceChildren();
        lastLogMessage = undefined;
        break;
      case "scene":
        if (message) appendLog(message);
        break;
      case "rhai_log":
        appendLog(message);
        break;
      case "error":
        viewportStarted = false;
        appendLog(message);
        fitButton.disabled = true;
        resolution.disabled = true;
        cameraIndicator.hidden = true;
        break;
      case "new":
        element("new").click();
        break;
      case "open":
        element("open").click();
        break;
    }
  });
  clearTimeout(timer);
  fitOnNextScene = false;
} catch (error) {
  viewportStarted = false;
  appendLog(String(error));
}
