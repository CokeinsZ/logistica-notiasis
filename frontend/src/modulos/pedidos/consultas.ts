import { keepPreviousData, useInfiniteQuery, useQuery } from '@tanstack/react-query';

import { ambito, api, datos } from '@compartido/api/cliente';
import { guardarDescarga } from '@compartido/api/descarga';
import type { components } from '@compartido/api/esquema';

export type Pedido = components['schemas']['PedidoRespuesta'];
export type FichaPedido = components['schemas']['FichaPedidoRespuesta'];
export type EstadoDropi = components['schemas']['EstadoDropiRespuesta'];
export type GrupoEstado = components['schemas']['GrupoEstado'];
export type ProductoSinCatalogo = components['schemas']['ProductoSinCatalogoRespuesta'];
export type HistorialCliente = components['schemas']['HistorialDelClienteRespuesta'];
export type MotivoDeNovedad = components['schemas']['MotivoDeNovedadRespuesta'];
export type TextoSinMotivo = components['schemas']['TextoSinMotivoRespuesta'];

/** Lo mínimo para buscar (como el backend: menos de 3 letras no busca). */
export const LARGO_MINIMO = 3;

/** PED-07 · Busca por número, celular, nombre, producto, ciudad o guía (hasta 100, del más nuevo). */
export function useBusqueda(texto: string) {
  const q = texto.trim();
  return useQuery({
    queryKey: ['pedidos', ambito(), 'busqueda', q],
    queryFn: async () => datos(await api.GET('/api/v1/pedidos', { params: { query: { q } } })),
    enabled: q.length >= LARGO_MINIMO,
    placeholderData: keepPreviousData,
  });
}

/** Los pedidos de una lista (PED-10): los creados entre `desde` y `hasta` (ambos incluidos, en la zona de la
 * empresa) en alguno de los `grupos` (vacío: todos). */
export interface FiltroDeLista {
  grupos: GrupoEstado[];
  desde?: string;
  hasta?: string;
}

/** Los parámetros de la API: el texto solo si alcanza para buscar (como el backend). */
function consultaDeLista(filtro: FiltroDeLista, texto: string) {
  const q = texto.trim();
  return {
    grupos: filtro.grupos.length ? filtro.grupos.join(',') : undefined,
    desde: filtro.desde || undefined,
    hasta: filtro.hasta || undefined,
    q: q.length >= LARGO_MINIMO ? q : undefined,
  };
}

/** PED-10 · Una lista por páginas de 100, del más nuevo al más viejo; el total llega con la primera. */
export function useListaDePedidos(filtro: FiltroDeLista, texto: string) {
  const consulta = consultaDeLista(filtro, texto);
  return useInfiniteQuery({
    queryKey: ['pedidos', ambito(), 'lista', consulta],
    queryFn: async ({ pageParam }) =>
      datos(await api.GET('/api/v1/pedidos', { params: { query: { ...consulta, cursor: pageParam } } })),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (pagina) => pagina.siguiente ?? undefined,
    placeholderData: keepPreviousData,
  });
}

/** PED-11 · Descarga la lista (hasta 20.000) en CSV o Excel, con el nombre que pone el servidor. */
export async function descargarLista(filtro: FiltroDeLista, texto: string, formato: 'csv' | 'xlsx') {
  const query = consultaDeLista(filtro, texto);
  const resultado =
    formato === 'csv'
      ? await api.GET('/api/v1/pedidos/exportacion.csv', { params: { query }, parseAs: 'blob' })
      : await api.GET('/api/v1/pedidos/exportacion.xlsx', { params: { query }, parseAs: 'blob' });
  guardarDescarga(datos(resultado) as Blob, resultado.response, `pedidos.${formato}`);
}

/** PED-05 · La ficha de un pedido con sus productos y su historial de grupos. */
export function useFicha(id: number) {
  return useQuery({
    queryKey: ['pedidos', ambito(), 'ficha', id],
    queryFn: async () => datos(await api.GET('/api/v1/pedidos/{id}', { params: { path: { id } } })),
  });
}

/** PED-04 · Los estados de Dropi de la empresa con su grupo (solo administradores). */
export function useEstadosDropi() {
  return useQuery({
    queryKey: ['estados-dropi', ambito()],
    queryFn: async () => datos(await api.GET('/api/v1/estados-dropi')),
  });
}

/** PED-08 · Productos que llegan en los pedidos y no están en el catálogo (quien gestiona productos). */
export function useProductosSinCatalogo(activo: boolean) {
  return useQuery({
    queryKey: ['productos-sin-catalogo', ambito()],
    queryFn: async () => datos(await api.GET('/api/v1/pedidos/productos-sin-catalogo')),
    enabled: activo,
  });
}

export const asignarGrupo = async ({ id, version, grupo }: { id: number; version: number; grupo: GrupoEstado | null }) =>
  datos(await api.PUT('/api/v1/estados-dropi/{id}', { params: { path: { id } }, body: { version, grupo_asignado: grupo } }));

/** NOV-01 · Los motivos de novedad de la empresa, por su orden (solo administradores). Con la clave de `pedidos`: se
 * recargan con los cambios en vivo (cada cambio de un motivo vuelve a clasificar las novedades). */
export function useMotivosDeNovedad() {
  return useQuery({
    queryKey: ['pedidos', ambito(), 'motivos-de-novedad'],
    queryFn: async () => datos(await api.GET('/api/v1/novedades/motivos')),
  });
}

/** NOV-01 · Los textos de novedad que ninguna regla reconoce y se repiten. */
export function useTextosSinMotivo() {
  return useQuery({
    queryKey: ['pedidos', ambito(), 'textos-sin-motivo'],
    queryFn: async () => datos(await api.GET('/api/v1/novedades/textos-sin-motivo')),
  });
}

export const crearMotivoDeNovedad = async (nombre: string, palabras: string[]) =>
  datos(await api.POST('/api/v1/novedades/motivos', { body: { nombre, palabras } }));

export const editarMotivoDeNovedad = async (m: { id: number; version: number; nombre: string; palabras: string[] }) =>
  datos(
    await api.PUT('/api/v1/novedades/motivos/{id}', {
      params: { path: { id: m.id } },
      body: { version: m.version, nombre: m.nombre, palabras: m.palabras },
    }),
  );

export const borrarMotivoDeNovedad = async (id: number) => {
  datos(await api.DELETE('/api/v1/novedades/motivos/{id}', { params: { path: { id } } }));
};

export const ordenarMotivosDeNovedad = async (ids: number[]) =>
  datos(await api.PUT('/api/v1/novedades/motivos-orden', { body: { ids } }));

/** DRO-07 · Pide traer de Dropi un pedido (lo hace el worker en segundos; llega por el tema `pedidos`). */
export const actualizarDeDropi = async (id: number) => {
  datos(await api.POST('/api/v1/pedidos/{id}/refresco', { params: { path: { id } } }));
};
