import { useQuery } from '@tanstack/react-query';

import { api, datos } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';

export type TransportadoraPeticion = components['schemas']['TransportadoraPeticion'];
export type AliasMunicipio = components['schemas']['AliasMunicipioRespuesta'];
export type CiudadSinReconocer = components['schemas']['CiudadSinReconocerRespuesta'];

/** ENV-05 · Todas las transportadoras de todos los países, con las desactivadas. */
export function useCatalogoDeTransportadoras() {
  return useQuery({
    queryKey: ['plataforma', 'transportadoras'],
    queryFn: async () => datos(await api.GET('/api/v1/plataforma/transportadoras')),
  });
}

export const guardarTransportadora = async ({ id, pais, datos: cuerpo }: { id: number | null; pais: string; datos: TransportadoraPeticion }) =>
  id === null
    ? datos(await api.POST('/api/v1/plataforma/transportadoras', { body: { ...cuerpo, pais } }))
    : datos(await api.PUT('/api/v1/plataforma/transportadoras/{id}', { params: { path: { id } }, body: cuerpo }));

/** ENV-06 · Los otros nombres con que llegan las ciudades de Colombia. */
export function useAliasDeCiudades() {
  return useQuery({
    queryKey: ['plataforma', 'alias-municipios'],
    queryFn: async () => datos(await api.GET('/api/v1/plataforma/municipios/alias', { params: { query: { pais: 'CO' } } })),
  });
}

/** Ciudades escritas en recomendaciones u oficinas (de todas las empresas) que no son ningún municipio. */
export function useCiudadesSinReconocer() {
  return useQuery({
    queryKey: ['plataforma', 'sin-reconocer'],
    queryFn: async () => datos(await api.GET('/api/v1/plataforma/municipios/sin-reconocer')),
  });
}

export const guardarAliasDeCiudad = async (alias: { departamento: string; ciudad: string; municipio_id: number }) =>
  datos(
    await api.PUT('/api/v1/plataforma/municipios/alias', {
      body: { pais: 'CO', departamento: alias.departamento || null, ciudad: alias.ciudad, municipio_id: alias.municipio_id },
    }),
  );

export const borrarAliasDeCiudad = async (alias: AliasMunicipio) =>
  datos(
    await api.DELETE('/api/v1/plataforma/municipios/alias', {
      params: { query: { pais: alias.pais, departamento: alias.departamento || undefined, ciudad: alias.ciudad } },
    }),
  );
