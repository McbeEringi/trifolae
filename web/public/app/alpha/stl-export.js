import { exportStl } from "../core/export.js";

export function setupStlExport(scene, download, onLog) {
  const button = document.getElementById("stl-export");
  const dialog = document.getElementById("stl-options");
  const mainThreadDialog = document.getElementById("stl-main-thread");
  const form = dialog.querySelector("form");
  const cell = form.elements.namedItem("cell-size");
  const tolerance = form.elements.namedItem("tolerance");
  const feedback = document.getElementById("stl-feedback");
  const progressBar = document.getElementById("stl-progress");
  const percentOutput = document.getElementById("stl-percent");
  const cancel = document.getElementById("stl-cancel");
  let activeExport;

  button.disabled = false;
  button.onclick = () => dialog.showModal();
  cancel.onclick = () => {
    cancel.disabled = true;
    onLog("STL を中断中…");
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
    onLog("STL を生成中…");
    progressBar.removeAttribute("value");
    percentOutput.value = "0%";
    cancel.disabled = false;
    feedback.hidden = false;
    const onProgress = progress => {
      if (signal.aborted) return;
      const percent = Math.floor(Math.max(0, Math.min(1, progress)) * 100);
      if (progressBar.hasAttribute("value") && progressBar.value === percent) return;
      progressBar.value = percent;
      percentOutput.value = `${percent}%`;
    };
    try {
      const bytes = await exportStl(input.source, {
        cellSizeMm: input.cellSize, toleranceMm: input.tolerance, signal, onProgress, onLog,
        onExecution(mode) {
          if (mode === "worker") onLog(["STL 書き出し · WebGPU は Worker スレッドで実行"]);
        },
        async allowMainThread() {
          onLog("STL 書き出しの確認待ち…");
          feedback.hidden = true;
          mainThreadDialog.returnValue = "cancel";
          mainThreadDialog.showModal();
          await new Promise(resolve => mainThreadDialog.addEventListener("close", resolve, { once: true }));
          const confirmed = mainThreadDialog.returnValue === "export";
          if (confirmed) {
            onLog("メインスレッドで STL を生成中…");
            feedback.hidden = false;
          }
          return confirmed;
        },
      });
      signal.throwIfAborted();
      const filename = input.name.replace(/\.rhai$/i, "") + ".stl";
      download(filename, bytes, "model/stl");
      onLog("STL を生成しました。");
    } catch (error) {
      const message = signal.aborted
        ? "STL の書き出しを中断しました。"
        : error?.name === "AbortError" ? error.message : `STL を生成できません。 ${error.message ?? error}`;
      onLog(message);
    } finally {
      activeExport = undefined;
      feedback.hidden = true;
      button.disabled = false;
    }
  };
  cell.oninput = () => cell.setCustomValidity("");
}
