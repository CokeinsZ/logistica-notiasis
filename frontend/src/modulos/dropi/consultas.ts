import { useQuery } from '@tanstack/react-query';

import { api, datos, empresaElegida } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';

export type Pais = components['schemas']['PaisDropiRespuesta'];
export type Cuenta = components['schemas']['CuentaDropiRespuesta'];
export type ConfiguracionDeCuenta = components['schemas']['ConfiguracionDeCuenta'];
export type EstadoDeCuenta = components['schemas']['EstadoDeCuentaRespuesta'];
export type Conciliacion = components['schemas']['ConciliacionRespuesta'];
export type Ejecucion = components['schemas']['EjecucionRespuesta'];
export type TipoDeSincronizacion = components['schemas']['TipoDeSincronizacionPeticion'];
type CuentaPeticion = components['schemas']['CuentaDropiPeticion'];
type EdicionPeticion = components['schemas']['EdicionCuentaDropiPeticion'];

/** Los valores de siempre (ADR 0006): nuevos cada 2 min de día y 15 de noche, cambios cada 5 y 30, pendientes
 * cada 2; el día de 7 a 21 en la hora de la cuenta. */
export const CONFIGURACION_INICIAL: ConfiguracionDeCuenta = {
  nuevos_dia_min: 2,
  nuevos_noche_min: 15,
  cambios_dia_min: 5,
  cambios_noche_min: 30,
  pendientes_dia_min: 2,
  dia_desde: 7,
  dia_hasta: 21,
};

/** Los países donde se puede conectar una cuenta (solo administradores). */
export function usePaises(activo: boolean) {
  return useQuery({
    queryKey: ['dropi', empresaElegida(), 'paises'],
    queryFn: async () => datos(await api.GET('/api/v1/dropi/paises')),
    enabled: activo,
    staleTime: Infinity,
  });
}

/** DRO-01 · Las cuentas de Dropi de la empresa (solo administradores; el token nunca llega). Mientras
 * `esperando`, se pregunta cada 2 s (la prueba del token tarda segundos). */
export function useCuentas(activo: boolean, esperando = false) {
  return useQuery({
    queryKey: ['dropi', empresaElegida(), 'cuentas'],
    queryFn: async () => datos(await api.GET('/api/v1/dropi/cuentas')),
    enabled: activo,
    refetchInterval: esperando ? 2_000 : 180_000,
  });
}

/** DRO-09 · El estado de la sincronización de cada cuenta y la conciliación de los últimos días. */
export function useEstadoDeSincronizacion() {
  return useQuery({
    queryKey: ['dropi', empresaElegida(), 'estado'],
    queryFn: async () => datos(await api.GET('/api/v1/dropi/estado')),
  });
}

/** DRO-09 · Las últimas vueltas (de una cuenta o de todas). */
export function useEjecuciones(cuenta: number | null) {
  return useQuery({
    queryKey: ['dropi', empresaElegida(), 'ejecuciones', cuenta],
    queryFn: async () =>
      datos(await api.GET('/api/v1/dropi/ejecuciones', { params: { query: cuenta === null ? {} : { cuenta } } })),
  });
}

export const conectarCuenta = async (cuerpo: CuentaPeticion) => datos(await api.POST('/api/v1/dropi/cuentas', { body: cuerpo }));

export const editarCuenta = async ({ id, cuerpo }: { id: number; cuerpo: EdicionPeticion }) =>
  datos(await api.PUT('/api/v1/dropi/cuentas/{id}', { params: { path: { id } }, body: cuerpo }));

/** DRO-14 · Vuelve a probar el token (el resultado llega a la cuenta en segundos). */
export const probarCuenta = async (id: number) => {
  datos(await api.POST('/api/v1/dropi/cuentas/{id}/prueba', { params: { path: { id } } }));
};

/** DRO-06, DRO-08 y DRO-10 · Pide una sincronización; sin `cuenta`, de todas. Devuelve cuántas cuentas. */
export const pedirSincronizacion = async ({ tipo, cuenta }: { tipo: TipoDeSincronizacion; cuenta?: number }) =>
  datos(await api.POST('/api/v1/dropi/sincronizaciones', { body: { tipo, cuenta: cuenta ?? null } })).cuentas;
