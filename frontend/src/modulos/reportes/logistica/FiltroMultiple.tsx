import { useId, useState } from 'react';

import { normalizar } from '@compartido/formato/texto';

import type { ValorDeLogistica } from '../consultas';

/** LOG-06 · Un filtro de selección múltiple con buscador y «Seleccionar todo»: sin nada elegido, valen todos. */
export function FiltroMultiple({
  etiqueta,
  opciones,
  elegidos,
  alCambiar,
}: {
  etiqueta: string;
  opciones: ValorDeLogistica[];
  elegidos: string[];
  alCambiar: (elegidos: string[]) => void;
}) {
  const id = useId();
  const [texto, setTexto] = useState('');
  const buscado = normalizar(texto);
  const visibles = opciones.filter((o) => !buscado || normalizar(`${o.nombre} ${o.detalle ?? ''}`).includes(buscado));
  const resumen = elegidos.length === 0 ? 'Todos' : `${elegidos.length} de ${opciones.length}`;
  const cambiar = (clave: string, elegido: boolean) =>
    alCambiar(elegido ? [...elegidos, clave] : elegidos.filter((c) => c !== clave));
  return (
    <details className="filtro-multiple">
      <summary>
        {etiqueta}: <strong>{resumen}</strong>
      </summary>
      <div className="filtro-multiple-panel" role="group" aria-label={etiqueta}>
        <input type="search" value={texto} onChange={(e) => setTexto(e.target.value)} placeholder="Buscar…" aria-label={`Buscar en ${etiqueta}`} />
        <div className="acciones">
          <button type="button" className="boton" onClick={() => alCambiar([...new Set([...elegidos, ...visibles.map((o) => o.clave)])])}>
            Seleccionar todo
          </button>
          <button type="button" className="boton" disabled={elegidos.length === 0} onClick={() => alCambiar([])}>
            Quitar todo
          </button>
        </div>
        <ul className="filtro-multiple-lista">
          {visibles.map((o) => (
            <li key={o.clave}>
              <label htmlFor={`${id}-${o.clave}`}>
                <input id={`${id}-${o.clave}`} type="checkbox" checked={elegidos.includes(o.clave)} onChange={(e) => cambiar(o.clave, e.target.checked)} />
                {o.nombre}
                {o.detalle && <span className="pequeno"> {o.detalle}</span>}
              </label>
            </li>
          ))}
          {visibles.length === 0 && <li className="pequeno">Nada coincide.</li>}
        </ul>
      </div>
    </details>
  );
}
