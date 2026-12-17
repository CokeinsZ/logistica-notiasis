import { useQuery } from '@tanstack/react-query';

import { api, datos, empresaElegida } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';

export type Miembro = components['schemas']['MiembroRespuesta'];
export type Perfil = components['schemas']['PerfilRespuesta'];
export type Invitacion = components['schemas']['InvitacionRespuesta'];
export type CambiosMiembro = components['schemas']['CambiosMiembroPeticion'];
export type Permiso = components['schemas']['Permiso'];
export type Pausa = components['schemas']['PausaRespuesta'];
export type PausaPeticion = components['schemas']['PausaPeticion'];

export function useMiembros(activo = true) {
  return useQuery({
    queryKey: ['equipo', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/miembros')),
    enabled: activo,
  });
}

export function usePerfiles() {
  return useQuery({
    queryKey: ['perfiles', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/perfiles')),
  });
}

export function useInvitaciones() {
  return useQuery({
    queryKey: ['invitaciones', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/invitaciones')),
  });
}

/** EMP-21 · Las pausas activas en curso y programadas de la empresa. */
export function usePausas() {
  return useQuery({
    queryKey: ['pausas', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/pausas')),
  });
}

export const programarPausas = async (pausa: PausaPeticion) => datos(await api.POST('/api/v1/pausas', { body: pausa }));

export const cancelarPausa = async (id: number) =>
  datos(await api.DELETE('/api/v1/pausas/{id}', { params: { path: { id } } }));

export const actualizarMiembro = async ({ usuario, cambios }: { usuario: number; cambios: CambiosMiembro }) =>
  datos(await api.PATCH('/api/v1/miembros/{usuario}', { params: { path: { usuario } }, body: cambios }));

export const asignarPermisos = async ({ usuario, permisos, perfil }: { usuario: number; permisos?: Permiso[]; perfil?: number }) =>
  datos(
    await api.PUT('/api/v1/miembros/{usuario}/permisos', {
      params: { path: { usuario } },
      body: { permisos: permisos ?? null, perfil: perfil ?? null },
    }),
  );

export const enlaceDeAcceso = async (usuario: number) =>
  datos(await api.POST('/api/v1/miembros/{usuario}/enlace-acceso', { params: { path: { usuario } } }));

/** Dirección completa de un enlace (el código va después de `#`). */
export function direccion(ruta: '/unirse' | '/acceso/enlace', codigo: string): string {
  return `${window.location.origin}${ruta}#${codigo}`;
}
