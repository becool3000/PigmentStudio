// Bump on every deployment that changes the painter, including the WASM build.
// Let existing tabs finish before switching to a new set of files.
const prefix = "pigment:" + self.registration.scope + ":";
const version = prefix + "075-2";
const shell = ["index.html","style.css","page.js","install.js","journal.js","brushes.js",
  "studies.js","pkg/pigment_web.js","pkg/pigment_web_bg.wasm","app.webmanifest",
  "icon-180.png","icon-192.png","icon-512.png"];
const urls = new Set(shell.map(path => new URL(path,self.registration.scope).href));

self.addEventListener("install", event => event.waitUntil(
  caches.open(version).then(cache => cache.addAll([...urls].map(url => new Request(url,{cache:"reload"}))))
));
self.addEventListener("activate", event => event.waitUntil((async () => {
  for (const name of await caches.keys()) {
    if (name.startsWith(prefix) && name !== version) await caches.delete(name);
  }
  await self.clients.claim();
})()));
self.addEventListener("fetch", event => {
  if (event.request.method !== "GET") return;
  const url = new URL(event.request.url);
  if (event.request.mode === "navigate") {
    url.search = "";
    if (url.href === self.registration.scope) url.pathname += "index.html";
  }
  if (!urls.has(url.href)) return;
  event.respondWith(caches.open(version).then(async cache =>
    (await cache.match(url.href)) || fetch(event.request)));
});
