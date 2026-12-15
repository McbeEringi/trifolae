import { createPreview } from "./preview.js";
import { rhaiParser } from "./rhai-language.js";
import { loadWorkspace, saveScene } from "./storage.js";

const DEFAULT_SCENE = `// Trifolae scene
sphere(10);
`;

const element = id => document.getElementById(id);
const source = element("source");
const scenePicker = element("scenes");
const shaderButton = element("shader");
const fitButton = element("fit");
const status = text => { element("status").textContent = text; };
const storageStatus = text => { element("storage").textContent = text; };

let preview;
let previewError;
let editor;
let compiler;
let timer;
let revision = 0;
let busy = false;
let currentShader;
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

function compile(text) {
  compiler ??= new Worker(new URL("./compiler-worker.js", import.meta.url), { type: "module" });
  const worker = compiler;
  return new Promise((resolve, reject) => {
    const fail = message => {
      clearTimeout(timeout);
      worker.terminate();
      compiler = undefined;
      reject(new Error(message));
    };
    const timeout = setTimeout(() => fail("シーンのコンパイルがタイムアウトしました。"), 15000);
    worker.onmessage = ({ data }) => {
      clearTimeout(timeout);
      if (data.error) reject(new Error(data.error));
      else resolve(data);
    };
    worker.onerror = event => fail(event.message || "Wasm の読み込みに失敗しました。");
    worker.postMessage(text);
  });
}

async function updatePreview() {
  if (busy) return;
  busy = true;
  const requested = revision;
  status("シーンをコンパイル中…");
  try {
    const { shader, bounds } = await compile(text());
    if (requested !== revision) return;
    currentShader = shader;
    shaderButton.disabled = false;
    if (preview && !previewError) {
      const pipeline = await preview.prepare(shader);
      if (requested !== revision || previewError) return;
      preview.show(pipeline, bounds, fitOnNextScene);
      fitOnNextScene = false;
      fitButton.disabled = false;
      status("ドラッグで回転、2本指ドラッグでパン、ピンチまたはスクロールで拡大・縮小");
    } else {
      status(previewError ?? "WebGPU を初期化中…");
    }
  } catch (error) {
    if (requested === revision) status(error.message);
  } finally {
    busy = false;
    if (requested !== revision) scheduleCompile();
  }
}

function scheduleCompile() {
  clearTimeout(timer);
  timer = setTimeout(updatePreview, 250);
}

function changeDocument() {
  if (replacing) return;
  revision += 1;
  currentShader = undefined;
  shaderButton.disabled = true;
  scheduleCompile();
  activeScene.source = text();
  queueSave();
}

function queueSave() {
  const snapshot = { ...activeScene };
  storageStatus("保存中…");
  // Queue saves in edit order so an earlier transaction cannot restore older text.
  saving = saving.then(
    () => saveScene(snapshot),
  ).then(
    () => storageStatus("端末内に保存済み"),
    () => storageStatus("端末内に保存できません"),
  );
}

function selectScene(scene, save = true) {
  activeScene = scene;
  scenePicker.value = scene.id;
  fitOnNextScene = true;
  replacing = true;
  try {
    setText(scene.source);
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

function download(filename, contents) {
  const url = URL.createObjectURL(new Blob([contents], { type: "text/plain;charset=utf-8" }));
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
  storageStatus("端末内の保存データを読み込めません");
}
if (!restoredScene) {
  try {
    const response = await fetch(new URL("./bontan.rhai", import.meta.url));
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    restoredScene = newScene("bontan.rhai", await response.text());
  } catch (error) {
    console.warn("初期シーンの読み込みに失敗しました", error);
    restoredScene = newScene("scene.rhai", DEFAULT_SCENE);
  }
}
selectScene(restoredScene, false);
source.disabled = false;
source.addEventListener("input", changeDocument);
for (const id of ["scenes", "new", "open", "save"]) element(id).disabled = false;

import("https://cm.6ca.me/index.mjs").then(({ EditorView, StreamLanguage, setup }) => {
  editor = new EditorView({
    parent: element("editor"),
    doc: source.value,
    extensions: [
      setup,
      StreamLanguage ? StreamLanguage.define(rhaiParser) : [],
      EditorView.contentAttributes.of({ "aria-label": "Rhai ソース" }),
      EditorView.updateListener.of(update => {
        if (update.docChanged) changeDocument();
      }),
    ],
  });
  source.hidden = true;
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
    status(`${file.name} を読み込めません。`);
  }
};
element("save").onclick = () => download(activeScene.name, text());
shaderButton.onclick = () => {
  if (currentShader) download(activeScene.name.replace(/\.rhai$/i, "") + ".wgsl", currentShader);
};
fitButton.onclick = () => preview.fit();

status("WebGPU を初期化中…");
try {
  preview = await createPreview(element("view"), message => {
    previewError = message;
    fitButton.disabled = true;
    status(message);
  });
} catch (error) {
  previewError = error.message;
}
scheduleCompile();
