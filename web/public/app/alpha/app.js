import { createCameraIndicator } from "./camera-indicator.js";
import { createRhaiExtensions } from "../lib/editor.js";
import { createViewport } from "../core/trifolae.js";
import { createSceneStore } from "../lib/storage.js";
import { setupStlExport } from "./stl-export.js";

// Start installation before loading the CDN editor so its modules can be cached
// by the service worker on the first visit.
const offlineReady = navigator.serviceWorker?.register(new URL("../service-worker.js", import.meta.url), {
  updateViaCache: "none",
})
  .then(registration => {
    const worker = registration.installing;
    if (registration.active || !worker) return;
    return new Promise(resolve => {
      function finish() {
        if (worker.state !== "activated" && worker.state !== "redundant") return;
        worker.removeEventListener("statechange", finish);
        resolve();
      }
      worker.addEventListener("statechange", finish);
      finish();
    });
  })
  .catch(() => {});

const DEFAULT_SCENE = `// Trifolae scene
sphere(10);
`;

const element = id => document.getElementById(id);
const source = element("source");
const scenePicker = element("scenes");
const newButton = element("new");
const fitButton = element("fit");
const projectionButton = element("projection");
const canvas = element("view");
const resolution = element("resolution");
const focusBlur = element("focus-blur");
const focusBlurValue = element("focus-blur-value");
const cameraIndicator = element("camera-indicator");
const appLog = element("app-log");
const saveStatus = element("save-status");
let statusTimeout;

function appendLog(messages) {
  const atEnd = appLog.scrollHeight - appLog.scrollTop - appLog.clientHeight < 2;
  for (const message of [].concat(messages).slice(-256)) {
    appLog.append(`${message}\n`);
  }
  while (appLog.childNodes.length > 256) appLog.firstChild.remove();
  if (atEnd) appLog.scrollTop = appLog.scrollHeight;
}

function showEditorStatus(messages) {
  const message = Array.isArray(messages) ? messages.at(-1) : messages;
  const line = (message ?? "").trimEnd().split(/\r\n?|\n/).at(-1);
  clearTimeout(statusTimeout);
  if (saveStatus.textContent !== line) {
    saveStatus.textContent = line;
    saveStatus.title = line;
  }
  statusTimeout = setTimeout(() => {
    saveStatus.textContent = "";
    saveStatus.removeAttribute("title");
  }, 2000);
}

let viewport;
let editor;
let timer;
let revision = 0;
let fitOnNextScene = true;
const sceneStore = createSceneStore();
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
    if (!viewport) return;
    try {
      viewport.setScene({ name: activeScene.name, source: text() }, { fitCamera: fitOnNextScene });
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
  const savingRevision = revision;
  const reportSaved = message => {
    if (savingRevision === revision) showEditorStatus(message);
  };
  sceneStore.saveScene(activeScene).then(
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

function download(filename, contents, type) {
  const url = URL.createObjectURL(new Blob([contents], { type }));
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}

let restoredScene;
try {
  const saved = await sceneStore.loadWorkspace();
  saved.scenes.forEach(rememberScene);
  restoredScene = scenes.get(saved.active) ?? saved.scenes[0];
} catch {
  showEditorStatus("端末内の保存データを読み込めません");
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
scenePicker.disabled = false;
newButton.disabled = false;

Promise.resolve(offlineReady).then(() => import("https://cm.6ca.me/index.mjs")).then(cm => {
  const { EditorView, setup, touchPanel } = cm;
  editor = new EditorView({
    parent: element("editor"),
    doc: source.value,
    extensions: [
      ...createRhaiExtensions(cm),
      setup,
      touchPanel(),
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
newButton.onclick = () => selectScene(newScene("scene.rhai", DEFAULT_SCENE));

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

fitButton.onclick = () => viewportAction(() => viewport.resetCamera());
projectionButton.onclick = () => viewportAction(() => viewport.toggleProjection());
resolution.oninput = () => {
  showResolution(resolution.value);
  viewportAction(() => viewport.setPreviewResolution(resolution.valueAsNumber));
};
focusBlur.oninput = () => {
  focusBlurValue.value = focusBlur.value;
  viewportAction(() => viewport.setFocusBlur(focusBlur.valueAsNumber));
};
const showCamera = createCameraIndicator(cameraIndicator, axis =>
  viewportAction(() => viewport.setCameraAxis(axis)));
appendLog("WebGPU を初期化中…");
setupStlExport(() => ({ name: activeScene.name, source: text() }), download, showEditorStatus);
try {
  const startingRevision = revision;
  fitOnNextScene = false;
  viewport = await createViewport(canvas, {
    scene: { name: activeScene.name, source: text() },
    onCameraChange: showCamera,
    onProjectionChange: orthographic => projectionButton.setAttribute("aria-pressed", String(orthographic)),
    onSceneReload: () => appLog.replaceChildren(),
    onSceneResult: ({ error }) => { if (error) appendLog(error); },
    onLog: appendLog,
    onError(error) {
      viewport = undefined;
      appendLog(error.message);
      fitButton.disabled = true;
      projectionButton.disabled = true;
      resolution.disabled = true;
      focusBlur.disabled = true;
      cameraIndicator.hidden = true;
    },
    onFileCommand: command => {
      if (command === "new") newButton.click();
    },
  });
  appendLog("WebGPU の初期化が完了しました。");
  fitButton.disabled = false;
  projectionButton.disabled = false;
  showResolution(viewport.initialPreviewResolution);
  resolution.disabled = false;
  focusBlur.value = focusBlur.defaultValue;
  focusBlurValue.value = focusBlur.value;
  focusBlur.disabled = false;
  if (revision !== startingRevision) schedulePreview();
} catch (error) {
  appendLog(String(error));
}
