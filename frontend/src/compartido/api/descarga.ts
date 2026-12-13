/** Guarda en el equipo un archivo que mandó la API, con el nombre que pone el servidor (`Content-Disposition`) o
 * `porOmision`. Las descargas van con `fetch` y no con un enlace: la empresa viaja en `X-Notiasis-Empresa`. */
export function guardarDescarga(archivo: Blob, respuesta: Response, porOmision: string) {
  const disposicion = respuesta.headers.get('Content-Disposition') ?? '';
  const nombre = /filename="([^"]+)"/.exec(disposicion)?.[1] ?? porOmision;
  const url = URL.createObjectURL(archivo);
  const enlace = document.createElement('a');
  enlace.href = url;
  enlace.download = nombre;
  document.body.append(enlace);
  enlace.click();
  enlace.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
