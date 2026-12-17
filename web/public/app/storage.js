function openWorkspace() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("trifolae", 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore("scenes", { keyPath: "id" });
      request.result.createObjectStore("workspace");
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

export async function loadWorkspace() {
  const db = await openWorkspace();
  return new Promise((resolve, reject) => {
    const transaction = db.transaction(["scenes", "workspace"]);
    const scenes = transaction.objectStore("scenes").getAll();
    const active = transaction.objectStore("workspace").get("active");
    transaction.oncomplete = () => resolve({ scenes: scenes.result, active: active.result });
    transaction.onabort = () => reject(transaction.error);
  }).finally(() => db.close());
}

export async function saveScene(scene) {
  const db = await openWorkspace();
  return new Promise((resolve, reject) => {
    const transaction = db.transaction(["scenes", "workspace"], "readwrite");
    transaction.oncomplete = resolve;
    transaction.onabort = () => reject(transaction.error);
    transaction.objectStore("scenes").put(scene);
    transaction.objectStore("workspace").put(scene.id, "active");
  }).finally(() => db.close());
}
