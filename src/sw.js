const CACHE = `feather-${self.PRECACHE_VERSION}`
const FILES = self.PRECACHE_FILES

self.addEventListener('install', (event) => {
  if (!self.registration.active) self.skipWaiting()
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES)))
})

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  )
})

self.addEventListener('message', (event) => {
  if (event.data === 'skipWaiting') self.skipWaiting()
})

async function respond(request) {
  const cache = await caches.open(CACHE)
  const navigate = request.mode === 'navigate'
  const response =
    (navigate ? await cache.match(`${new URL(request.url).pathname}.html`) : undefined) ??
    (await cache.match(navigate ? 'index.html' : request, { ignoreVary: true })) ??
    (await fetch(request))
  if (response.status === 0) return response
  const headers = new Headers(response.headers)
  headers.set('Cross-Origin-Embedder-Policy', 'require-corp')
  headers.set('Cross-Origin-Opener-Policy', 'same-origin')
  headers.set('Cross-Origin-Resource-Policy', 'cross-origin')
  return new Response(response.body, {
    status: response.status,
    statusText: response.statusText,
    headers,
  })
}

self.addEventListener('fetch', (event) => {
  const { request } = event
  if (request.cache === 'only-if-cached' && request.mode !== 'same-origin') return
  event.respondWith(respond(request))
})
