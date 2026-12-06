/*
 * Place Me service worker — deliberately minimal.
 *
 * Rules:
 *  - Cache ONLY immutable static assets under /_next/static/. Everything
 *    else (pages, /api, icons, manifest) goes straight to the network.
 *    In particular /api responses carry the reader's private data and must
 *    never sit in Cache Storage on a phone.
 *  - Navigations are network-first. If the laptop is unreachable (asleep,
 *    app stopped, tailnet down), show the offline page instead of the
 *    browser's error — the user needs to know the laptop is the problem,
 *    not the app.
 *  - Versioned cache, purged on activate, so a rebuild (`update.sh`)
 *    cannot strand stale chunks on the phone.
 */
const VERSION = "place-me-v1";
const STATIC_CACHE = VERSION + "-static";
const OFFLINE_URL = "/offline.html";

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(STATIC_CACHE)
      .then((cache) => cache.add(OFFLINE_URL))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(
          keys
            .filter((key) => key !== STATIC_CACHE)
            .map((key) => caches.delete(key)),
        ),
      )
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") return;

  let url;
  try {
    url = new URL(request.url);
  } catch {
    return;
  }
  if (url.origin !== self.location.origin) return;

  // Immutable build assets: cache-first, then network (and refresh cache).
  if (url.pathname.startsWith("/_next/static/")) {
    event.respondWith(
      caches.open(STATIC_CACHE).then(async (cache) => {
        const cached = await cache.match(request);
        if (cached) return cached;
        const response = await fetch(request);
        if (response.ok) cache.put(request, response.clone());
        return response;
      }),
    );
    return;
  }

  // Page navigations: network-first, offline page as the only fallback.
  if (request.mode === "navigate") {
    event.respondWith(
      fetch(request).catch(async () => {
        const cache = await caches.open(STATIC_CACHE);
        return cache.match(OFFLINE_URL);
      }),
    );
    return;
  }
  // Everything else: plain network. No caching of /api, ever.
});
