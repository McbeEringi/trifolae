async function exportInWorker(input, onProgress, onLog, signal) {
  signal.throwIfAborted();
  let worker;
  try {
    worker = new Worker(new URL("./stl-worker.js", import.meta.url), { type: "module" });
  } catch {
    return null;
  }
  let onAbort;
  try {
    return await new Promise((resolve, reject) => {
      onAbort = () => reject(signal.reason);
      signal.addEventListener("abort", onAbort, { once: true });
      worker.onmessage = ({ data }) => {
        if (signal.aborted) return;
        switch (data.type) {
          case "started": onLog(["STL 書き出し · WebGPU は Worker スレッドで実行"]); break;
          case "progress": onProgress(data.progress); break;
          case "rhai_log": onLog(data.messages); break;
          case "done": resolve(data.bytes); break;
          case "unsupported": resolve(null); break;
          case "error": reject(new Error(data.message)); break;
        }
      };
      worker.onerror = event => reject(new Error(event.message || "STL ワーカーを起動できません"));
      worker.onmessageerror = () => reject(new Error("STL ワーカーの応答を読み取れません"));
      worker.postMessage(input);
    });
  } finally {
    signal.removeEventListener("abort", onAbort);
    worker.terminate();
  }
}

export function setupStlExport(engine, scene, download, onLog) {
  const button = document.getElementById("stl-export");
  const dialog = document.getElementById("stl-options");
  const mainThreadDialog = document.getElementById("stl-main-thread");
  const form = dialog.querySelector("form");
  const cell = form.elements.namedItem("cell-size");
  const tolerance = form.elements.namedItem("tolerance");
  const feedback = document.getElementById("stl-feedback");
  const status = document.getElementById("stl-status");
  const progressBar = document.getElementById("stl-progress");
  const cancel = document.getElementById("stl-cancel");
  let activeExport;

  button.disabled = false;
  button.onclick = () => dialog.showModal();
  cancel.onclick = () => {
    cancel.disabled = true;
    status.textContent = "STL を中断中…";
    activeExport?.abort();
  };
  form.onsubmit = async event => {
    event.preventDefault();
    if (event.submitter?.value === "cancel") {
      dialog.close();
      return;
    }
    if (activeExport) return;
    const cellSize = cell.valueAsNumber;
    if (!(cellSize > 0)) {
      cell.setCustomValidity("セルサイズは 0 より大きい値を指定してください。");
      cell.reportValidity();
      return;
    }
    const input = { ...scene(), cellSize, tolerance: tolerance.valueAsNumber };
    activeExport = new AbortController();
    const { signal } = activeExport;
    dialog.close();
    button.disabled = true;
    status.textContent = "STL を生成中…";
    progressBar.removeAttribute("value");
    progressBar.hidden = false;
    cancel.hidden = false;
    cancel.disabled = false;
    feedback.hidden = false;
    const onProgress = progress => {
      if (signal.aborted) return;
      const percent = Math.floor(Math.max(0, Math.min(1, progress)) * 100);
      const label = `STL を生成中… ${percent}%`;
      if (status.textContent === label) return;
      progressBar.value = percent;
      status.textContent = label;
    };
    try {
      let bytes = await exportInWorker(input, onProgress, onLog, signal);
      signal.throwIfAborted();
      if (!bytes) {
        if (!navigator.gpu) throw new Error("このブラウザでは WebGPU を利用できません。");
        status.textContent = "書き出しの確認待ち…";
        progressBar.hidden = true;
        cancel.hidden = true;
        mainThreadDialog.returnValue = "cancel";
        mainThreadDialog.showModal();
        await new Promise(resolve => mainThreadDialog.addEventListener("close", resolve, { once: true }));
        signal.throwIfAborted();
        if (mainThreadDialog.returnValue !== "export") {
          status.textContent = "STL の書き出しを中止しました。";
          return;
        }
        status.textContent = "STL を生成中…";
        progressBar.hidden = false;
        cancel.hidden = false;
        bytes = await engine.export_stl(input.source, input.cellSize, input.tolerance, onProgress, onLog, signal);
      }
      signal.throwIfAborted();
      const filename = input.name.replace(/\.rhai$/i, "") + ".stl";
      download(filename, bytes, "model/stl");
      status.textContent = "STL を生成しました。";
    } catch (error) {
      status.textContent = signal.aborted
        ? "STL の書き出しを中断しました。"
        : `STL を生成できません。 ${error.message ?? error}`;
    } finally {
      activeExport = undefined;
      progressBar.hidden = true;
      cancel.hidden = true;
      button.disabled = false;
    }
  };
  cell.oninput = () => cell.setCustomValidity("");
}
