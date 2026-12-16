async function exportInWorker(input, onProgress, onPrint) {
  let worker;
  try {
    worker = new Worker(new URL("./stl-worker.js", import.meta.url), { type: "module" });
  } catch {
    return null;
  }
  try {
    return await new Promise((resolve, reject) => {
      worker.onmessage = ({ data }) => {
        switch (data.type) {
          case "progress": onProgress(data.progress); break;
          case "rhai_log": onPrint(data.messages); break;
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
    worker.terminate();
  }
}

export function setupStlExport(engine, scene, download, onPrint) {
  const button = document.getElementById("stl-export");
  const dialog = document.getElementById("stl-options");
  const form = dialog.querySelector("form");
  const cell = form.elements.namedItem("cell-size");
  const tolerance = form.elements.namedItem("tolerance");
  const status = document.getElementById("stl-status");

  button.disabled = false;
  button.onclick = () => dialog.showModal();
  form.onsubmit = async event => {
    event.preventDefault();
    if (event.submitter?.value === "cancel") {
      dialog.close();
      return;
    }
    const cellSize = cell.valueAsNumber;
    if (!(cellSize > 0)) {
      cell.setCustomValidity("セルサイズは 0 より大きい値を指定してください。");
      cell.reportValidity();
      return;
    }
    const input = { ...scene(), cellSize, tolerance: tolerance.valueAsNumber };
    dialog.close();
    button.disabled = true;
    status.textContent = "STL を生成中…";
    const onProgress = progress => {
      const label = `STL を生成中… ${Math.floor(progress * 100)}%`;
      if (status.textContent !== label) status.textContent = label;
    };
    try {
      let bytes = await exportInWorker(input, onProgress, onPrint);
      if (!bytes) {
        if (!navigator.gpu) throw new Error("このブラウザでは WebGPU を利用できません。");
        bytes = await engine.export_stl(input.source, input.cellSize, input.tolerance, onProgress, onPrint);
      }
      const filename = input.name.replace(/\.rhai$/i, "") + ".stl";
      download(filename, bytes, "model/stl");
      status.textContent = "STL を生成しました。";
    } catch (error) {
      status.textContent = `STL を生成できません。 ${error.message ?? error}`;
    } finally {
      button.disabled = false;
    }
  };
  cell.oninput = () => cell.setCustomValidity("");
}
