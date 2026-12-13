import { useQuery } from '@tanstack/react-query';

import { api, datos } from '@compartido/api/cliente';

/** La persona con sesión, o `null` si no hay sesión. */
export function useSesion() {
  return useQuery({
    queryKey: ['sesion'],
    queryFn: async () => {
      const resultado = await api.GET('/api/v1/auth/sesion');
      if (resultado.response.status === 401) return null;
      return datos(resultado);
    },
    staleTime: 5 * 60_000,
    refetchInterval: false,
  });
}

export async function entrar(usuario: string, contrasena: string, recordarme = false) {
  return datos(await api.POST('/api/v1/auth/sesion', { body: { usuario, contrasena, recordarme } }));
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
