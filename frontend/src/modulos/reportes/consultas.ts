import { keepPreviousData, useQuery } from '@tanstack/react-query';

import { ambito, api, datos } from '@compartido/api/cliente';
import { guardarDescarga } from '@compartido/api/descarga';
import type { components } from '@compartido/api/esquema';

import type { Rango } from './rangos';

export type ConteoPorGrupo = components['schemas']['ConteoPorGrupo'];
export type TableroPeriodo = components['schemas']['TableroPeriodoRespuesta'];
export type Cifras = components['schemas']['CifrasRespuesta'];
export type CifrasDelDia = components['schemas']['CifrasDelDiaRespuesta'];
export type DesempenoHoy = components['schemas']['DesempenoHoyRespuesta'];
export type Desempeno = components['schemas']['DesempenoRespuesta'];
export type Corte = components['schemas']['CorteRespuesta'];
export type FilaDeCorte = components['schemas']['FilaDeCorteRespuesta'];
export type HorasDeCortes = components['schemas']['HorasDeCortesCuerpo'];
export type MotivoContado = components['schemas']['MotivoContadoRespuesta'];
export type ProductoCancelado = components['schemas']['ProductoCanceladoRespuesta'];
export type CiudadConTransportadoras = components['schemas']['CiudadConTransportadorasRespuesta'];
export type Rendimiento = components['schemas']['RendimientoRespuesta'];
export type CifrasDeEfectividad = components['schemas']['CifrasDeEfectividadRespuesta'];
export type CifrasDeLaCalculadora = components['schemas']['CifrasDeLaCalculadoraRespuesta'];
export type CifrasDeMoneda = components['schemas']['CifrasDeMonedaRespuesta'];
export type DineroAhora = components['schemas']['DineroAhoraRespuesta'];
export type DineroDelPeriodo = components['schemas']['DineroDelPeriodoRespuesta'];
export type ProductoRentable = components['schemas']['ProductoRentableRespuesta'];
export type AnalisisDeNovedades = components['schemas']['AnalisisDeNovedadesRespuesta'];
export type ConteoDeNovedades = components['schemas']['ConteoDeNovedadesRespuesta'];
export type DesenlaceDeNovedades = components['schemas']['DesenlaceRespuesta'];
export type MotivoAnalizado = components['schemas']['MotivoAnalizadoRespuesta'];
export type NovedadesDeTransportadora = components['schemas']['NovedadesDeTransportadoraRespuesta'];
export type NovedadesDeMotivo = components['schemas']['NovedadesDeMotivoRespuesta'];

export type ConsultaDeLogistica = components['schemas']['ConsultaDeLogisticaPeticion'];
export type DimensionDeLogistica = components['schemas']['DimensionDeLogistica'];
export type ColumnaDeLogistica = components['schemas']['ColumnaDeLogistica'];
export type CifraDeLogistica = components['schemas']['CifraDeLogistica'];
export type NivelDeLogistica = components['schemas']['NivelDeLogisticaRespuesta'];
export type FilaDeLogistica = components['schemas']['FilaDeLogisticaRespuesta'];
export type MedidasDeLogistica = components['schemas']['MedidasDeLogisticaRespuesta'];
export type OpcionesDeLogistica = components['schemas']['OpcionesDeLogisticaRespuesta'];
export type ValorDeLogistica = components['schemas']['ValorDeLogisticaRespuesta'];
export type DetalleDeProducto = components['schemas']['DetalleDeProductoRespuesta'];

export type Reporte = components['schemas']['ReporteRespuesta'];
export type DineroDelReporte = components['schemas']['DineroDelReporteRespuesta'];
export type CostosDelMes = components['schemas']['CostosDelMesRespuesta'];
export type CostosDeTienda = components['schemas']['CostosDeTiendaRespuesta'];
export type CostosEscritos = components['schemas']['CostosDelMesPeticion'];

/** CAJ-02 · Los porcentajes que se esperan (de 0 a 100). Sin uno, el real de cada moneda. */
export interface Esperado {
  confirmacion?: number;
  devolucion?: number;
}

/** Lo que se elige en los filtros del análisis de novedades: una transportadora y un motivo (o «sin motivo»). */
export interface FiltroDeNovedades {
  transportadora?: string;
  motivo?: string;
  sin_motivo?: 'otros' | 'sin_texto';
}

// Las claves empiezan por el tema de los cambios en vivo que las recarga (`cascaron/eventos.ts`): el tablero
// con `pedidos` y con `costos`; el desempeño con `pedidos` y `gestion`; los cortes con `cortes`.

/** REP-01 · «Ahora mismo»: cuántos pedidos hay en cada grupo de los creados en el rango (sin rango, todos). */
export function useTableroAhora(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'ahora', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/tablero/ahora', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** REP-02 a REP-04, CLI-03 · Los pedidos creados en el periodo, por grupo, día, transportadora, ciudad y estado. */
export function useTableroPeriodo(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'periodo', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/tablero/periodo', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** ENV-10 · Cómo le fue a cada transportadora en cada ciudad con los pedidos creados en el rango. */
export function useTransportadorasPorCiudad(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'transportadoras-por-ciudad', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () =>
      datos(await api.GET('/api/v1/tablero/transportadoras-por-ciudad', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** DIN-07 · La rentabilidad por producto de los pedidos creados en el rango (pide `ver_valores`). */
export function useRentabilidad(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'rentabilidad', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/tablero/rentabilidad', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** CAL-05 · Las cifras reales de los pedidos creados en el rango, por moneda, para llenar la calculadora. Con la
 * clave del tablero: se recargan con los mismos cambios en vivo. */
export function useCifrasDeLaCalculadora(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'calculadora', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/calculadora/cifras', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** NOV-02 a NOV-05 · El análisis de novedades de los pedidos creados en el rango que la transportadora ya recogió. Con
 * la clave del tablero: se recarga con los mismos cambios en vivo. */
export function useAnalisisDeNovedades(rango: Rango, filtro: FiltroDeNovedades, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'novedades', rango.desde ?? '', rango.hasta ?? '', filtro.transportadora ?? '', filtro.motivo ?? '', filtro.sin_motivo ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/novedades/analisis', { params: { query: { ...rango, ...filtro } } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** LOG-01 a LOG-05, LOG-07 y LOG-10 · Un nivel de la logística: el que sigue a la `ruta` en la `vista`. Con la clave
 * del tablero: se recarga con los mismos cambios en vivo. */
export function useNivelDeLogistica(consulta: ConsultaDeLogistica, vista: DimensionDeLogistica, ruta: string[], activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'logistica', vista, ruta, consulta],
    queryFn: async () => datos(await api.POST('/api/v1/logistica', { body: { ...consulta, vista, ruta } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** LOG-06 · Lo que se puede elegir en los filtros de la logística del periodo, en la moneda de trabajo. */
export function useOpcionesDeLogistica(rango: Rango, moneda: string | undefined, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'logistica-opciones', rango.desde ?? '', rango.hasta ?? '', moneda ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/logistica/opciones', { params: { query: { ...rango, moneda } } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** LOG-08 · El detalle de un producto en la logística. */
export function useProductoDeLogistica(rango: Rango, moneda: string | undefined, producto: string | null) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'logistica-producto', rango.desde ?? '', rango.hasta ?? '', moneda ?? '', producto ?? ''],
    queryFn: async () =>
      datos(await api.GET('/api/v1/logistica/producto', { params: { query: { ...rango, moneda, producto: producto ?? undefined } } })),
    enabled: producto !== null,
  });
}

/** LOG-09 · Descarga en Excel la vista de logística con las columnas que se ven. */
export async function descargarLogistica(consulta: ConsultaDeLogistica, vista: DimensionDeLogistica, columnas: ColumnaDeLogistica[]) {
  const resultado = await api.POST('/api/v1/logistica/exportacion.xlsx', { body: { ...consulta, vista, columnas }, parseAs: 'blob' });
  guardarDescarga(datos(resultado) as Blob, resultado.response, 'logistica.xlsx');
}

/** CAJ-02, CAJ-03 y CAJ-05 · El reporte de los pedidos creados en el rango. Con la clave del tablero: se recarga con los
 * mismos cambios en vivo, y con los costos del mes. */
export function useReporte(rango: Rango, esperado: Esperado, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', ambito(), 'reporte', rango.desde ?? '', rango.hasta ?? '', esperado.confirmacion ?? '', esperado.devolucion ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/reporte', { params: { query: { ...rango, ...esperado } } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** CAJ-06 · Descarga en Excel el reporte que se ve. */
export async function descargarReporte(rango: Rango, esperado: Esperado) {
  const resultado = await api.GET('/api/v1/reporte/exportacion.xlsx', { params: { query: { ...rango, ...esperado } }, parseAs: 'blob' });
  guardarDescarga(datos(resultado) as Blob, resultado.response, 'reporte.xlsx');
}

/** CAJ-01 · Los costos de un mes (AAAA-MM) de cada tienda de trabajo (administradores). */
export function useCostosDelMes(mes: string) {
  return useQuery({
    queryKey: ['costos', ambito(), mes],
    queryFn: async () => datos(await api.GET('/api/v1/costos-del-mes', { params: { query: { mes } } })),
  });
}

/** CAJ-01 · Escribir los de una tienda con la versión que se leyó (409 si otra persona los cambió). */
export const guardarCostosDelMes = async (costos: CostosEscritos) => datos(await api.PUT('/api/v1/costos-del-mes', { body: costos }));

/** REP-05 · Lo de hoy, del equipo y de cada persona. */
export function useDesempenoHoy() {
  return useQuery({
    queryKey: ['desempeno', ambito(), 'hoy'],
    queryFn: async () => datos(await api.GET('/api/v1/desempeno/hoy')),
    placeholderData: keepPreviousData,
  });
}

/** REP-05 · Día por día (hasta 120 días). */
export function useDesempeno(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['desempeno', ambito(), 'dias', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/desempeno', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** REP-07 · Los cancelados del equipo por motivo y por producto (los mismos días del desempeño). Con `motivos` en
 * vivo, también cuando se renombra un motivo. */
export function useMotivosDeCancelacion(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['desempeno', ambito(), 'motivos', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/desempeno/motivos', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** REP-06 · De los pedidos que salieron confirmados de pendiente en los días del desempeño, cómo van hoy, por quien
 * los marcó. */
export function useEfectividadReal(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['desempeno', ambito(), 'efectividad', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/desempeno/efectividad', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** COR-03 · Los cortes del periodo, del más nuevo al más viejo. */
export function useCortes(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['cortes', ambito(), 'lista', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/cortes', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** CFG-02 · Las horas de los cortes, con su versión. */
export function useHorasDeCortes() {
  return useQuery({
    queryKey: ['cortes', ambito(), 'horas'],
    queryFn: async () => datos(await api.GET('/api/v1/cortes/horas')),
  });
}

/** COR-02 · Tomar un corte ahora (administradores): el de gestión y el de plataforma. */
export const tomarCorte = async () => datos(await api.POST('/api/v1/cortes'));

/** CFG-02 · Cambiar las horas con la versión que se leyó (409 si otra persona las cambió). */
export const cambiarHoras = async (horas: HorasDeCortes) => datos(await api.PUT('/api/v1/cortes/horas', { body: horas }));
