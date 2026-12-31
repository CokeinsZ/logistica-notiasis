import { skipToken, useQuery, type QueryClient } from '@tanstack/react-query';

import { aErrorApi, api, datos, type ErrorApi } from '@compartido/api/cliente';

/** Por qué se cerró la sesión en esta pestaña: lo dice la pantalla de entrar. */
const CIERRE = ['cierre-de-sesion'];

export function useMotivoDelCierre(): string | undefined {
  return useQuery<string>({ queryKey: CIERRE, queryFn: skipToken }).data;
}

/** El servidor cerró la sesión (un bloqueo, una pausa activa, venció): en esta pestaña no queda nada de lo que se
 * veía. Sin sesión, `RequiereSesion` quita las pantallas y lleva a entrar; los datos que ya se habían traído se
 * borran, y la cookie y la caché del navegador también (`salir`). */
export function alPerderLaSesion(consultas: QueryClient, error: ErrorApi) {
  const habia = Boolean(consultas.getQueryData(['sesion']));
  // Quien llega sin sesión no necesita explicación, salvo que esté en una pausa activa.
  if (habia || error.codigo === 'pausa_activa') consultas.setQueryData(CIERRE, error.message);
  if (!habia) return;
  consultas.setQueryData(['sesion'], null);
  consultas.removeQueries({ predicate: (q) => ![CIERRE[0], 'sesion'].includes(String(q.queryKey[0])) });
  salir().catch(() => undefined);
}

/** La persona con sesión, o `null` si no hay sesión. */
export function useSesion() {
  return useQuery({
    queryKey: ['sesion'],
    queryFn: async ({ client }) => {
      const resultado = await api.GET('/api/v1/auth/sesion');
      if (resultado.response.status === 401) {
        alPerderLaSesion(client, aErrorApi(resultado.error, resultado.response));
        return null;
      }
      return datos(resultado);
    },
    staleTime: 5 * 60_000,
    refetchInterval: false,
  });
}

/** Entra y confirma que la sesión sirve: durante una pausa activa el servidor la cierra enseguida y dice hasta cuándo. */
export async function entrar(usuario: string, contrasena: string, recordarme = false) {
  datos(await api.POST('/api/v1/auth/sesion', { body: { usuario, contrasena, recordarme } }));
  return datos(await api.GET('/api/v1/auth/sesion'));
}

export async function salir() {
  await api.DELETE('/api/v1/auth/sesion');
}

/** Ruta segura para volver después de entrar (solo rutas propias). */
export function rutaDeVuelta(valor: string | null, porOmision = '/app/'): string {
  return valor && valor.startsWith('/') && !valor.startsWith('//') ? valor : porOmision;
}

/** Lee el código que va después de `#` y lo quita de la barra de direcciones. */
export function codigoDelEnlace(): string {
  const codigo = window.location.hash.slice(1);
  if (codigo) window.history.replaceState(null, '', window.location.pathname + window.location.search);
  return codigo;
}
