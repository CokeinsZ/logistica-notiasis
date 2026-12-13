// OPS-05 · El service worker de la app instalable. Hace una sola cosa: si al abrir una página no hay conexión,
// muestra «Sin conexión» (sin-conexion.html). No guarda nada de la API ni de las pantallas: los datos de los clientes
// nunca quedan en el celular y cada despliegue se ve de una vez. Si cambian los archivos de abajo, suba VERSION.
const VERSION = 'notiasis-sin-conexion-1';
const PAGINA = '/sin-conexion.html';
const ARCHIVOS = [PAGINA, '/sin-conexion.css', '/iconos/notiasis-192.png', '/favicon.svg'];

self.addEventListener('install', (evento) => {
  evento.waitUntil(
    (async () => {
      const cache = await caches.open(VERSION);
      await cache.addAll(ARCHIVOS);
      await self.skipWaiting();
    })(),
  );
});

self.addEventListener('activate', (evento) => {
  evento.waitUntil(
    (async () => {
      const claves = await caches.keys();
      await Promise.all(claves.filter((clave) => clave !== VERSION).map((clave) => caches.delete(clave)));
      await self.clients.claim();
    })(),
  );
});

/** De la red; si la red falla, lo guardado en `ruta`. */
async function deLaRed(peticion, ruta) {
  try {
    return await fetch(peticion);
  } catch {
    return (await caches.match(ruta, { cacheName: VERSION })) || Response.error();
  }
}

self.addEventListener('fetch', (evento) => {
  const peticion = evento.request;
  const url = new URL(peticion.url);
  if (peticion.method !== 'GET' || url.origin !== self.location.origin) return;
  if (peticion.mode === 'navigate') {
    evento.respondWith(deLaRed(peticion, PAGINA));
  } else if (ARCHIVOS.includes(url.pathname)) {
    evento.respondWith(deLaRed(peticion, url.pathname));
  }
  // Lo demás (la API, los eventos en vivo, el código de la app) va directo a la red, sin pasar por aquí.
});
