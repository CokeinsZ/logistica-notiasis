import { keepPreviousData, useQuery } from '@tanstack/react-query';

import { api, datos, empresaElegida } from '@compartido/api/cliente';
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

// Las claves empiezan por el tema de los cambios en vivo que las recarga (`cascaron/eventos.ts`): el tablero
// con `pedidos`; el desempeño con `pedidos` y `gestion`; los cortes con `cortes`.

/** REP-01 · «Ahora mismo»: cuántos pedidos hay en cada grupo de los creados en el rango (sin rango, todos). */
export function useTableroAhora(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', empresaElegida(), 'ahora', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/tablero/ahora', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** REP-02 a REP-04, CLI-03 · Los pedidos creados en el periodo, por grupo, día, transportadora, ciudad y estado. */
export function useTableroPeriodo(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', empresaElegida(), 'periodo', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/tablero/periodo', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** ENV-10 · Cómo le fue a cada transportadora en cada ciudad con los pedidos creados en el rango. */
export function useTransportadorasPorCiudad(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['tablero', empresaElegida(), 'transportadoras-por-ciudad', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () =>
      datos(await api.GET('/api/v1/tablero/transportadoras-por-ciudad', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** REP-05 · Lo de hoy, del equipo y de cada persona. */
export function useDesempenoHoy() {
  return useQuery({
    queryKey: ['desempeno', empresaElegida(), 'hoy'],
    queryFn: async () => datos(await api.GET('/api/v1/desempeno/hoy')),
    placeholderData: keepPreviousData,
  });
}

/** REP-05 · Día por día (hasta 120 días). */
export function useDesempeno(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['desempeno', empresaElegida(), 'dias', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/desempeno', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** REP-07 · Los cancelados del equipo por motivo y por producto (los mismos días del desempeño). Con `motivos` en
 * vivo, también cuando se renombra un motivo. */
export function useMotivosDeCancelacion(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['desempeno', empresaElegida(), 'motivos', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/desempeno/motivos', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** REP-06 · De los pedidos que salieron confirmados de pendiente en los días del desempeño, cómo van hoy, por quien
 * los marcó. */
export function useEfectividadReal(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['desempeno', empresaElegida(), 'efectividad', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/desempeno/efectividad', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** COR-03 · Los cortes del periodo, del más nuevo al más viejo. */
export function useCortes(rango: Rango, activo: boolean) {
  return useQuery({
    queryKey: ['cortes', empresaElegida(), 'lista', rango.desde ?? '', rango.hasta ?? ''],
    queryFn: async () => datos(await api.GET('/api/v1/cortes', { params: { query: rango } })),
    enabled: activo,
    placeholderData: keepPreviousData,
  });
}

/** CFG-02 · Las horas de los cortes, con su versión. */
export function useHorasDeCortes() {
  return useQuery({
    queryKey: ['cortes', empresaElegida(), 'horas'],
    queryFn: async () => datos(await api.GET('/api/v1/cortes/horas')),
  });
}

/** COR-02 · Tomar un corte ahora (administradores): el de gestión y el de plataforma. */
export const tomarCorte = async () => datos(await api.POST('/api/v1/cortes'));

/** CFG-02 · Cambiar las horas con la versión que se leyó (409 si otra persona las cambió). */
export const cambiarHoras = async (horas: HorasDeCortes) => datos(await api.PUT('/api/v1/cortes/horas', { body: horas }));
