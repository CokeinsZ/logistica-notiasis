import { useId } from 'react';

import { meses, resolver, type Atajo, type Eleccion } from './rangos';

/** Los días de una parte de la pantalla: atajos, un mes (opcional) y las fechas a mano, en una fila encima de lo
 * que filtran. Mientras no se sabe el día de la empresa (la primera respuesta), solo los atajos. */
export function SelectorDeRango({
  etiqueta,
  atajos,
  eleccion,
  hoy,
  conMes = false,
  porOmision,
  alCambiar,
}: {
  etiqueta: string;
  atajos: Atajo[];
  eleccion: Eleccion;
  hoy: string | undefined;
  conMes?: boolean;
  porOmision: string;
  alCambiar: (eleccion: Eleccion) => void;
}) {
  const id = useId();
  const rango = hoy ? resolver(eleccion, hoy) : {};
  return (
    <div className="rango" role="group" aria-label={etiqueta}>
      <div className="chips">
        {atajos.map((a) => (
          <button key={a.clave} type="button" className="chip" aria-pressed={eleccion.clave === a.clave} onClick={() => alCambiar({ clave: a.clave })}>
            {a.texto}
          </button>
        ))}
      </div>
      {hoy && (
        <div className="rango-fechas">
          {conMes && (
            <select
              aria-label="Un mes"
              value={eleccion.clave.startsWith('mes:') ? eleccion.clave : ''}
              onChange={(e) => alCambiar({ clave: e.target.value || porOmision })}
            >
              <option value="">Mes…</option>
              {meses(hoy).map((m) => (
                <option key={m.valor} value={`mes:${m.valor}`}>
                  {m.texto}
                </option>
              ))}
            </select>
          )}
          <label htmlFor={`${id}-desde`}>Desde</label>
          <input
            id={`${id}-desde`}
            type="date"
            value={rango.desde ?? ''}
            max={hoy}
            onChange={(e) => alCambiar({ clave: 'fechas', desde: e.target.value || undefined, hasta: rango.hasta })}
          />
          <label htmlFor={`${id}-hasta`}>Hasta</label>
          <input
            id={`${id}-hasta`}
            type="date"
            value={rango.hasta ?? ''}
            max={hoy}
            onChange={(e) => alCambiar({ clave: 'fechas', desde: rango.desde, hasta: e.target.value || undefined })}
          />
        </div>
      )}
    </div>
  );
}
