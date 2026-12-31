import { useQuery, useQueryClient } from '@tanstack/react-query';
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from 'react';

import { api, datos, fijarEmpresa } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';

export type MiEmpresa = components['schemas']['MiEmpresaRespuesta'];
export type Permiso = components['schemas']['Permiso'];

const CLAVE = 'notiasis_empresa';

function leer(): number | null {
  try {
    const valor = sessionStorage.getItem(CLAVE) ?? localStorage.getItem(CLAVE);
    return valor ? Number(valor) : null;
  } catch {
    return null;
  }
}

function guardar(id: number) {
  try {
    sessionStorage.setItem(CLAVE, String(id));
    localStorage.setItem(CLAVE, String(id));
  } catch {
    // Sin almacenamiento (modo privado): la elección vale para esta visita.
  }
}

interface ContextoEmpresa {
  /** La empresa con la que se trabaja (miembro activo de una empresa activa), si hay. */
  empresa: MiEmpresa | null;
  empresas: MiEmpresa[];
  cargando: boolean;
  elegir: (id: number) => void;
  puede: (permiso: Permiso) => boolean;
  esAdministrador: boolean;
}

const Contexto = createContext<ContextoEmpresa | null>(null);

/** Mis empresas. Se pregunta cada 30 segundos y siempre al volver a la pestaña: es lo que tarda en quitarse la
 * pantalla de alguien a quien bloquearon si los cambios en vivo no le llegan. */
export function useMisEmpresas() {
  return useQuery({
    queryKey: ['mis-empresas'],
    queryFn: async () => datos(await api.GET('/api/v1/yo/empresas')),
    refetchInterval: 30_000,
    refetchOnWindowFocus: 'always',
  });
}

/** Empresa de trabajo de esta pestaña. Al cambiarla se limpian los datos de la anterior. */
export function ProveedorEmpresa({ children }: { children: ReactNode }) {
  const consultas = useQueryClient();
  const misEmpresas = useMisEmpresas();
  const [elegida, setElegida] = useState<number | null>(leer);
  const empresas = useMemo(() => misEmpresas.data ?? [], [misEmpresas.data]);
  const disponibles = empresas.filter((e) => e.disponible);
  const empresa =
    disponibles.find((e) => e.id === elegida) ?? (disponibles.length === 1 ? disponibles[0] : null) ?? null;
  // Se fija antes de que las pantallas pidan datos (la cabecera X-Notiasis-Empresa).
  fijarEmpresa(empresa?.id ?? null);

  const elegir = useCallback(
    (id: number) => {
      guardar(id);
      setElegida(id);
      fijarEmpresa(id);
      consultas.removeQueries({ predicate: (q) => !['sesion', 'mis-empresas'].includes(String(q.queryKey[0])) });
    },
    [consultas],
  );
  const valor = useMemo<ContextoEmpresa>(
    () => ({
      empresa,
      empresas,
      cargando: misEmpresas.isPending,
      elegir,
      puede: (permiso) => Boolean(empresa?.permisos.includes(permiso)),
      esAdministrador: empresa?.rol === 'administrador',
    }),
    [empresa, empresas, misEmpresas.isPending, elegir],
  );
  return <Contexto.Provider value={valor}>{children}</Contexto.Provider>;
}

export function useEmpresa(): ContextoEmpresa {
  const contexto = useContext(Contexto);
  if (!contexto) throw new Error('useEmpresa fuera de ProveedorEmpresa');
  return contexto;
}
