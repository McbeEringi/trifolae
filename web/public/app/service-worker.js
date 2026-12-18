importScripts("./offline-assets.js");

const scope = self.registration.scope;
const alpha = new URL("alpha/", scope);
const codeMirrorOrigin = "https://cm.6ca.me";
const cachePrefix = "trifolae-alpha-";
const cacheName = cachePrefix + TRIFOLAE_OFFLINE.version;
const assets = new Set(TRIFOLAE_OFFLINE.assets.map(path => new URL(path, scope).href));
const entryPaths = new Set([new URL(scope).pathname, alpha.pathname].flatMap(path => [
  path, path.slice(0, -1),
]));

self.addEventListener("install", event => {
  event.waitUntil((async () => {
    const cache = await caches.open(cacheName);
    await cache.addAll([...assets].map(url => new Request(url, { cache: "reload" })));
  })());
});

self.addEventListener("activate", event => {
  event.waitUntil((async () => {
    const names = await caches.keys();
    await Promise.all(names
      .filter(name => name.startsWith(cachePrefix) && name !== cacheName)
      .map(name => caches.delete(name)));
    await self.clients.claim();
  })());
});

self.addEventListener("fetch", event => {
  const { request } = event;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  if (request.mode === "navigate" && url.origin === self.location.origin && entryPaths.has(url.pathname)) {
    if (url.pathname !== alpha.pathname) {
      event.respondWith(fetch(request).catch(() => Response.redirect(alpha.href + url.search, 302)));
    } else {
      event.respondWith(caches.open(cacheName).then(async cache => await cache.match(alpha.href) ?? fetch(request)));
    }
    return;
  }
  if (assets.has(url.href)) {
    event.respondWith(caches.open(cacheName).then(async cache => await cache.match(url.href) ?? fetch(request)));
    return;
  }
  if (request.destination === "script" && url.origin === codeMirrorOrigin) {
    event.respondWith((async () => {
      const cache = await caches.open(cacheName);
      const cached = await cache.match(request);
      if (cached) return cached;
      const response = await fetch(request);
      if (response.ok) {
        try {
          await cache.put(request, response.clone());
        } catch {
          // The editor can still use the network response if storage is unavailable.
        }
      }
      return response;
    })());
  }
});
