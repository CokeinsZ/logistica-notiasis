import { useQuery } from '@tanstack/react-query';
import { useMemo } from 'react';

import { api, datos, empresaElegida } from '@compartido/api/cliente';
import { guardarDescarga } from '@compartido/api/descarga';
import type { components } from '@compartido/api/esquema';
import { normalizar } from '@compartido/formato/texto';

export type Transportadora = components['schemas']['TransportadoraRespuesta'];
export type TransportadoraDeEmpresa = components['schemas']['TransportadoraDeEmpresaRespuesta'];
export type TransportadoraElegida = components['schemas']['TransportadoraElegida'];
export type Recomendacion = components['schemas']['RecomendacionRespuesta'];
export type RecomendacionDeProductos = components['schemas']['RecomendacionDeProductosRespuesta'];
export type ProductoDeCiudad = components['schemas']['ProductoDeCiudadRespuesta'];
export type Oficina = components['schemas']['OficinaRespuesta'];
export type Municipio = components['schemas']['MunicipioRespuesta'];
export type Propuesta = components['schemas']['PropuestaRespuesta'];
export type Revision = components['schemas']['RevisionRespuesta'];
export type PropuestasAgregadas = components['schemas']['PropuestasAgregadasRespuesta'];
type RecomendacionPeticion = components['schemas']['RecomendacionPeticion'];
type OficinaPeticion = components['schemas']['OficinaPeticion'];
type TransportadorasDeEmpresaPeticion = components['schemas']['TransportadorasDeEmpresaPeticion'];

/** El país de las recomendaciones y las oficinas: por ahora Colombia, el único con sus municipios cargados. */
export const PAIS_DE_LAS_CIUDADES = 'CO';

/** El catálogo de todos los países, por país y nombre, también las desactivadas: para elegir las de la empresa. */
export function useTransportadorasParaElegir(activo = true) {
  return useQuery({
    queryKey: ['envios', 'transportadoras', 'todos-los-paises'],
    queryFn: async () =>
      datos(
        await api.GET('/api/v1/envios/transportadoras', {
          params: { query: { todos_los_paises: true, incluir_inactivas: true } },
        }),
      ),
    enabled: activo,
  });
}

/** Las transportadoras con que trabaja la empresa (las que ofrecen los formularios), con la versión de la lista. */
export function useTransportadorasDeLaEmpresa() {
  return useQuery({
    queryKey: ['envios', empresaElegida(), 'mis-transportadoras'],
    queryFn: async () => datos(await api.GET('/api/v1/envios/mis-transportadoras')),
  });
}

/** Reemplaza la lista de la empresa (con la `version` que se leyó). */
export const guardarTransportadorasDeLaEmpresa = async (cuerpo: TransportadorasDeEmpresaPeticion) =>
  datos(await api.PUT('/api/v1/envios/mis-transportadoras', { body: cuerpo }));

/** ENV-01 · La transportadora recomendada para cada ciudad, con los productos que van con otra en cada una. */
export function useRecomendaciones() {
  return useQuery({
    queryKey: ['envios', empresaElegida(), 'recomendaciones'],
    queryFn: async () => datos(await api.GET('/api/v1/envios/recomendaciones')),
  });
}

/** ENV-02 · Los productos que se pueden elegir en una ciudad (los activos de Colombia): solo los pide quien edita. */
export function useProductosParaElegir() {
  return useQuery({
    queryKey: ['envios', empresaElegida(), 'productos'],
    queryFn: async () => datos(await api.GET('/api/v1/envios/productos')),
  });
}

/** La transportadora de un producto en una ciudad: la suya, si va con otra allí, o la de la ciudad (`null` si la
 * ciudad no tiene una para todos, solo la de algunos productos). */
export function paraElProducto(
  r: Recomendacion,
  producto: number | null,
): { transportadora: TransportadoraElegida | null; alterna?: TransportadoraElegida | null; nota?: string | null; propia: boolean } {
  const suya = producto === null ? undefined : r.por_producto.find((p) => p.productos.some((x) => x.id === producto));
  return suya
    ? { ...suya, propia: true }
    : { transportadora: r.transportadora ?? null, alterna: r.alterna, nota: r.nota, propia: false };
}

/** La transportadora de la lista de la empresa para una ciudad: por su municipio o, si no se reconoció, por el
 * nombre sin tildes (como el sistema anterior). Para la columna «En tu lista» del tablero, que va por ciudad: la de
 * los productos que van con otra no cuenta (y una ciudad que solo tiene esas no tiene ninguna). */
export function useTransportadoraDeLaLista(): (ciudad: string, municipio?: number | null) => string | null {
  const recomendaciones = useRecomendaciones();
  return useMemo(() => {
    const porMunicipio = new Map<number, string>();
    const porNombre = new Map<string, string>();
    for (const r of recomendaciones.data ?? []) {
      if (!r.transportadora) continue;
      if (r.municipio) porMunicipio.set(r.municipio.id, r.transportadora.nombre);
      porNombre.set(normalizar(r.ciudad), r.transportadora.nombre);
    }
    return (ciudad, municipio) =>
      (municipio != null ? porMunicipio.get(municipio) : undefined) ?? porNombre.get(normalizar(ciudad)) ?? null;
  }, [recomendaciones.data]);
}

/** ENV-03 · Oficinas para reclamar. Las desactivadas solo llegan a quien edita envíos. */
export function useOficinas(incluirInactivas: boolean) {
  return useQuery({
    queryKey: ['envios', empresaElegida(), 'oficinas', incluirInactivas],
    queryFn: async () =>
      datos(await api.GET('/api/v1/envios/oficinas', { params: { query: { incluir_inactivas: incluirInactivas } } })),
  });
}

/** ENV-09 · Las oficinas propuestas a partir de los pedidos: solo las pide quien edita envíos. */
export function usePropuestas(activo: boolean) {
  return useQuery({
    queryKey: ['envios', empresaElegida(), 'propuestas'],
    queryFn: async () => datos(await api.GET('/api/v1/envios/oficinas/propuestas')),
    enabled: activo,
  });
}

/** Revisa ahora los pedidos guardados: los usos de las oficinas y las propuestas (el worker lo hace cada hora). */
export const revisarPropuestas = async () => datos(await api.POST('/api/v1/envios/oficinas/propuestas/revisar'));

/** Cuántas propuestas se agregan de una vez. */
export const PROPUESTAS_POR_VEZ = 500;

/** Agrega varias propuestas a la vez, tal como están: cada una queda como oficina, con sus pedidos. */
export const agregarPropuestas = async (propuestas: number[]) =>
  datos(await api.POST('/api/v1/envios/oficinas/propuestas/agregar', { body: { propuestas } }));

/** Descarta una propuesta: no vuelve mientras algún pedido tenga esa dirección. */
export const descartarPropuesta = async (id: number) =>
  datos(await api.DELETE('/api/v1/envios/oficinas/propuestas/{id}', { params: { path: { id } } }));

/** Lo que se edita: `id` nulo es uno nuevo; `version` es la que se leyó. */
export interface Edicion<T> {
  id: number | null;
  version: number;
  datos: T;
}

export const guardarRecomendacion = async ({ id, version, datos: cuerpo }: Edicion<RecomendacionPeticion>) =>
  id === null
    ? datos(await api.POST('/api/v1/envios/recomendaciones', { body: cuerpo }))
    : datos(await api.PUT('/api/v1/envios/recomendaciones/{id}', { params: { path: { id } }, body: { ...cuerpo, version } }));

export const borrarRecomendacion = async (id: number) =>
  datos(await api.DELETE('/api/v1/envios/recomendaciones/{id}', { params: { path: { id } } }));

export const guardarOficina = async ({ id, version, datos: cuerpo }: Edicion<OficinaPeticion>) =>
  id === null
    ? datos(await api.POST('/api/v1/envios/oficinas', { body: cuerpo }))
    : datos(await api.PUT('/api/v1/envios/oficinas/{id}', { params: { path: { id } }, body: { ...cuerpo, version } }));

/** Municipios que coinciden con lo escrito (desde 2 letras). */
export function useMunicipios(texto: string) {
  const limpio = texto.trim();
  return useQuery({
    queryKey: ['envios', 'municipios', limpio],
    queryFn: async () => datos(await api.GET('/api/v1/envios/municipios', { params: { query: { texto: limpio } } })),
    enabled: limpio.length >= 2,
    staleTime: Infinity,
  });
}

/** ENV-11 · Descarga las transportadoras por ciudad y producto y las oficinas en un Excel de dos hojas, con el nombre
 * que pone el servidor. */
export async function descargarExcel() {
  const resultado = await api.GET('/api/v1/envios/descarga', { parseAs: 'blob' });
  guardarDescarga(datos(resultado) as Blob, resultado.response, 'transportadoras-y-oficinas.xlsx');
}
