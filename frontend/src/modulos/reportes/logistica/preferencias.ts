import { useCallback, useState } from 'react';

import type { ColumnaDeLogistica, DimensionDeLogistica } from '../consultas';
import { OCULTAS_POR_OMISION } from './columnas';

/** LOG-11 · Lo que se recuerda en este navegador, por empresa: las columnas ocultas, sus anchos (también el de la
 * columna del nombre) y la vista. */
export interface Preferencias {
  ocultas: ColumnaDeLogistica[];
  anchos: Partial<Record<ColumnaDeLogistica | 'nombre', number>>;
  vista: DimensionDeLogistica;
}

const POR_OMISION: Preferencias = { ocultas: OCULTAS_POR_OMISION, anchos: {}, vista: 'producto' };
const VISTAS: DimensionDeLogistica[] = ['producto', 'transportadora', 'departamento', 'ciudad'];

function leer(clave: string): Preferencias {
  try {
    const crudo: unknown = JSON.parse(localStorage.getItem(clave) ?? 'null');
    if (!crudo || typeof crudo !== 'object') return POR_OMISION;
    const { ocultas, anchos, vista } = crudo as Partial<Preferencias>;
    return {
      ocultas: Array.isArray(ocultas) ? ocultas.filter((c): c is ColumnaDeLogistica => typeof c === 'string') : POR_OMISION.ocultas,
      anchos:
        anchos && typeof anchos === 'object'
          ? Object.fromEntries(Object.entries(anchos).filter(([, v]) => typeof v === 'number' && v >= 60 && v <= 600))
          : {},
      vista: vista && VISTAS.includes(vista) ? vista : POR_OMISION.vista,
    };
  } catch {
    return POR_OMISION;
  }
}

/** Las preferencias de la empresa y cómo cambiarlas (se guardan al cambiar; si el navegador no deja, solo duran la visita). */
export function usePreferencias(empresa: number | undefined): [Preferencias, (cambio: Partial<Preferencias>) => void] {
  const clave = `notiasis.logistica.${empresa ?? 0}`;
  const [preferencias, setPreferencias] = useState<Preferencias>(() => leer(clave));
  const cambiar = useCallback(
    (cambio: Partial<Preferencias>) => {
      setPreferencias((p) => {
        const nuevas = { ...p, ...cambio };
        try {
          localStorage.setItem(clave, JSON.stringify(nuevas));
        } catch {
          // Sin almacenamiento (ventana privada): vale para esta visita.
        }
        return nuevas;
      });
    },
    [clave],
  );
  return [preferencias, cambiar];
}
