import { useQuery } from '@tanstack/react-query';
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from 'react';

import { api, datos, fijarTienda } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';

import { useEmpresa } from './empresa';
import { usePausaEmpezada } from './Pausa';

export type Tienda = components['schemas']['TiendaRespuesta'];

const clave = (empresa: number) => `notiasis_tienda_${empresa}`;

/** La tienda guardada de la empresa (la de esta pestaña o, en una pestaña nueva, la última que se eligió). */
function leer(empresa: number): number | null {
  try {
    const valor = Number(sessionStorage.getItem(clave(empresa)) ?? localStorage.getItem(clave(empresa)));
    // Una cabecera que no fuera un ID haría que la API no responda nada: lo raro se toma como «todas».
    return Number.isSafeInteger(valor) && valor > 0 ? valor : null;
  } catch {
    return null;
  }
}

function guardar(empresa: number, tienda: number | null) {
  try {
    for (const almacen of [sessionStorage, localStorage]) {
      if (tienda === null) almacen.removeItem(clave(empresa));
      else almacen.setItem(clave(empresa), String(tienda));
    }
  } catch {
    // Sin almacenamiento (modo privado): la elección vale para esta visita.
  }
}

interface ContextoTienda {
  /** La tienda con la que se trabaja; `null`: todas. */
  tienda: Tienda | null;
  /** Las de la empresa, por país y nombre. */
  tiendas: Tienda[];
  /** Hay una tienda guardada y aún no se sabe si sigue siendo de la empresa: las pantallas esperan. */
  cargando: boolean;
  elegir: (id: number | null) => void;
}

const Contexto = createContext<ContextoTienda | null>(null);

/**
 * La tienda de trabajo de esta pestaña (17/12/2026): una de las cuentas de Dropi de la empresa, o todas. Viaja en
 * `X-Notiasis-Tienda`; con ella, Mi día, «Por pasar a Dropi», novedades y oficina, el reparto, los pedidos, el
 * tablero, el desempeño, los cortes y el estado de Dropi muestran solo lo de esa tienda. Se recuerda por empresa.
 * Con una sola tienda no hay qué elegir: se trabaja con todas.
 */
export function ProveedorTienda({ children }: { children: ReactNode }) {
  const { empresa } = useEmpresa();
  const empresaId = empresa?.id ?? null;
  // EMP-21 · Durante una pausa activa la API no le responde: no se piden (quedan las que ya se tenían).
  const enPausa = usePausaEmpezada(empresa);
  const activa = empresaId !== null && !enPausa;
  // Lo elegido en esta visita, por empresa; lo demás sale de lo guardado.
  const [elegidas, setElegidas] = useState<Record<number, number | null>>({});
  const guardada = empresaId === null ? null : empresaId in elegidas ? (elegidas[empresaId] ?? null) : leer(empresaId);
  const consulta = useQuery({
    queryKey: ['tiendas', empresaId],
    queryFn: async () => datos(await api.GET('/api/v1/tiendas')),
    enabled: activa,
  });
  const tiendas = useMemo(() => consulta.data ?? [], [consulta.data]);
  const tienda = tiendas.length > 1 ? (tiendas.find((t) => t.id === guardada) ?? null) : null;
  // Se fija antes de que las pantallas pidan datos (la cabecera X-Notiasis-Tienda y la clave de sus consultas).
  fijarTienda(tienda?.id ?? null);
  const cargando = activa && guardada !== null && consulta.isPending;

  const elegir = useCallback(
    (id: number | null) => {
      if (empresaId === null) return;
      guardar(empresaId, id);
      setElegidas((e) => ({ ...e, [empresaId]: id }));
      fijarTienda(id);
    },
    [empresaId],
  );
  const valor = useMemo<ContextoTienda>(
    () => ({ tienda, tiendas, cargando, elegir }),
    [tienda, tiendas, cargando, elegir],
  );
  return <Contexto.Provider value={valor}>{children}</Contexto.Provider>;
}

export function useTienda(): ContextoTienda {
  const contexto = useContext(Contexto);
  if (!contexto) throw new Error('useTienda fuera de ProveedorTienda');
  return contexto;
}
