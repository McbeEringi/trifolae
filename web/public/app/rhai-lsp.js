function textOnlyMarkup(html) {
  const template = document.createElement("template");
  template.innerHTML = html;
  const escaped = document.createElement("span");
  escaped.textContent = template.content.textContent;
  return escaped.innerHTML;
}

export async function connectRhaiLsp(view, compartment, { LSPClient, languageServerExtensions }, onClose) {
  const worker = new Worker(new URL("./rhai-lsp-worker.js", import.meta.url), { type: "module" });
  const listeners = new Set();
  const workspace = Promise.withResolvers();
  const disconnected = Promise.withResolvers();
  let ready = false;
  let connected = false;
  let closed = false;
  let client;

  function close(error) {
    if (closed) return;
    closed = true;
    clearTimeout(timeout);
    worker.terminate();
    client?.disconnect();
    if (connected) {
      view.dispatch({ effects: compartment.reconfigure([]) });
      onClose(error);
    } else {
      workspace.reject(error);
      disconnected.reject(error);
    }
  }

  const timeout = setTimeout(() => close(new Error("Rhai LSP の起動がタイムアウトしました")), 15000);
  worker.addEventListener("error", event => close(new Error(event.message || "Rhai LSP を起動できません")));
  worker.addEventListener("messageerror", () => close(new Error("Rhai LSP の応答を受信できません")));
  worker.addEventListener("message", event => {
    if (closed) return;
    if (event.data?.error) {
      close(new Error(event.data.error));
      return;
    }
    if (ready) {
      for (const listener of listeners) listener(event.data);
      return;
    }
    try {
      const { rootUri } = JSON.parse(event.data);
      if (typeof rootUri !== "string" || new URL(rootUri).protocol !== "file:") {
        throw new Error("Rhai LSP のワークスペース URI が不正です");
      }
      ready = true;
      workspace.resolve(rootUri);
    } catch (error) {
      close(error);
    }
  });
  try {
    const rootUri = await Promise.race([workspace.promise, disconnected.promise]);
    let initializing = true;
    client = new LSPClient({
      rootUri,
      extensions: languageServerExtensions(),
      sanitizeHTML: textOnlyMarkup,
    }).connect({
      send(message) {
        if (closed) return;
        if (initializing) {
          // Rhai LSP discovers definitions through workspaceFolders, not rootUri.
          const request = JSON.parse(message);
          request.params.workspaceFolders = [{ uri: rootUri, name: "Trifolae" }];
          message = JSON.stringify(request);
          initializing = false;
        }
        worker.postMessage(message);
      },
      subscribe: listener => listeners.add(listener),
      unsubscribe: listener => listeners.delete(listener),
    });
    await Promise.race([client.initializing, disconnected.promise]);
    clearTimeout(timeout);
    connected = true;

    return {
      setScene(scene) {
        const extension = scene
          ? client.plugin(new URL(`scene-${encodeURIComponent(scene.id)}.rhai`, rootUri).href, "rhai")
          : [];
        view.dispatch({ effects: compartment.reconfigure(extension) });
      },
    };
  } catch (error) {
    close(error);
    throw error;
  }
}
