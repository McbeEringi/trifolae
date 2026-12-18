function openDatabase(name) {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(name, 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore("scenes", { keyPath: "id" });
      request.result.createObjectStore("workspace");
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

export function createSceneStore({ databaseName = "trifolae" } = {}) {
  let pendingWrite = Promise.resolve();

  async function transact(mode, run) {
    const db = await openDatabase(databaseName);
    try {
      return await new Promise((resolve, reject) => {
        const transaction = db.transaction(["scenes", "workspace"], mode);
        transaction.onabort = () => reject(transaction.error);
        try {
          const readResult = run(transaction.objectStore("scenes"), transaction.objectStore("workspace"));
          transaction.oncomplete = () => resolve(readResult?.());
        } catch (error) {
          transaction.abort();
          reject(error);
        }
      });
    } finally {
      db.close();
    }
  }

  return {
    async loadWorkspace() {
      await pendingWrite;
      return transact("readonly", (scenes, workspace) => {
        const all = scenes.getAll();
        const active = workspace.get("active");
        return () => ({ scenes: all.result, active: active.result });
      });
    },
    saveScene(scene) {
      const snapshot = { ...scene };
      // Keep edit order even if several saves are requested before the database opens.
      const write = pendingWrite.then(() => transact("readwrite", (scenes, workspace) => {
        scenes.put(snapshot);
        workspace.put(snapshot.id, "active");
      }));
      pendingWrite = write.catch(() => {});
      return write;
    },
  };
}
