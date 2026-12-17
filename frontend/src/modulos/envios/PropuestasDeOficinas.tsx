import { useState } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { fechaYHora } from '@compartido/formato/fecha';
import { normalizar } from '@compartido/formato/texto';
import { Copiar, Mensaje } from '@compartido/ui';

import { AgregarPropuestas } from './AgregarPropuestas';
import { descartarPropuesta, revisarPropuestas, usePropuestas, type Propuesta, type Revision } from './consultas';

/** Cuántas se ven antes de «Ver todas». */
const PRIMERAS = 8;

function resumen(r: Revision): string {
  if (r.pedidos === 0) return 'Ningún pedido guardado se reclama en oficina («RECLAMA EN OFICINA - …»).';
  const propuestas = r.propuestas === 1 ? 'queda 1 propuesta' : `quedan ${r.propuestas} propuestas`;
  return `De ${r.pedidos} pedidos que se reclaman en oficina, ${r.en_la_lista} van a oficinas de la lista; ${propuestas}.`;
}

/** Dónde queda: el municipio reconocido o la ciudad como la escribe Dropi. */
export function lugarDePropuesta(p: Propuesta): { ciudad: string; departamento: string } {
  return { ciudad: p.municipio?.nombre ?? p.ciudad, departamento: p.municipio?.departamento ?? p.departamento };
}

/** ENV-09 · Para quien edita envíos: las direcciones «RECLAMA EN OFICINA - …» que se repiten en los pedidos y no son
 * de ninguna oficina de la lista. «Agregar» abre el formulario con sus datos (la oficina se queda con sus pedidos);
 * «Agregar todas» agrega de una vez las que se ven (con la búsqueda, solo esas), tal como están propuestas;
 * «Descartar» la quita mientras algún pedido tenga esa dirección. Se revisan cada hora, o ahora con el botón. */
export function PropuestasDeOficinas({ busqueda, alAgregar }: { busqueda: string; alAgregar: (p: Propuesta) => void }) {
  const propuestas = usePropuestas(true);
  const [todas, setTodas] = useState(false);
  const [revision, setRevision] = useState<Revision | null>(null);
  const [agregando, setAgregando] = useState<Propuesta[] | null>(null);
  const revisar = useCambio(revisarPropuestas, ['envios']);
  const descartar = useCambio(descartarPropuesta, ['envios']);
  const texto = normalizar(busqueda);
  const lista = (propuestas.data ?? []).filter((p) =>
    normalizar([p.departamento, p.ciudad, p.direccion, p.municipio?.nombre].join(' ')).includes(texto),
  );
  const visibles = todas ? lista : lista.slice(0, PRIMERAS);
  const total = propuestas.data?.length ?? 0;
  const filtradas = lista.length < total;

  return (
    <>
      <details className="propuestas-de-oficinas">
        <summary>
          Propuestas de oficinas{' '}
          <span className={total > 0 ? 'insignia alerta' : 'insignia'}>{propuestas.isPending ? '…' : total}</span>
        </summary>
        <p className="pequeno">
          Direcciones «RECLAMA EN OFICINA - …» que se repiten en 2 pedidos guardados o más y no están en la lista. Se
          revisan cada hora.
        </p>
        <div className="acciones">
          <button
            type="button"
            className="boton"
            disabled={revisar.isPending}
            onClick={() => revisar.mutate(undefined, { onSuccess: setRevision })}
          >
            {revisar.isPending ? 'Revisando…' : 'Revisar ahora'}
          </button>
          {lista.length > 1 && (
            <button type="button" className="boton" onClick={() => setAgregando(lista)}>
              {filtradas ? `Agregar estas ${lista.length}` : `Agregar todas (${lista.length})`}
            </button>
          )}
        </div>
        <Mensaje error={propuestas.error ?? revisar.error ?? descartar.error} exito={revision && resumen(revision)} />
        {propuestas.data && lista.length === 0 && (
          <p className="vacio">{total > 0 ? 'Ninguna propuesta para esa búsqueda.' : 'No hay oficinas por proponer.'}</p>
        )}
        <ul className="lista" aria-label="Direcciones propuestas">
          {visibles.map((p) => {
            const { ciudad, departamento } = lugarDePropuesta(p);
            return (
              <li key={p.id} className="tarjeta propuesta" aria-label={`Propuesta en ${ciudad}`}>
                <div className="fila">
                  <span className="nombre">{ciudad}</span>
                  <span className="pequeno">{departamento}</span>
                </div>
                <div className="direccion">
                  <span>{p.direccion}</span>
                  <Copiar texto={p.direccion} etiqueta={`Copiar la dirección propuesta en ${ciudad}`} />
                </div>
                <div className="nota">
                  {[p.transportadora?.nombre, `en ${p.pedidos} pedidos`, `el último: ${fechaYHora(p.ultimo_pedido_en)}`]
                    .filter(Boolean)
                    .join(' · ')}
                </div>
                <div className="acciones">
                  <button type="button" className="boton primario" onClick={() => alAgregar(p)}>
                    Agregar
                  </button>
                  <button
                    type="button"
                    className="boton"
                    disabled={descartar.isPending}
                    onClick={() => descartar.mutate(p.id)}
                    aria-label={`Descartar la propuesta en ${ciudad}: ${p.direccion}`}
                  >
                    Descartar
                  </button>
                </div>
              </li>
            );
          })}
        </ul>
        {lista.length > PRIMERAS && (
          <button type="button" className="boton" onClick={() => setTodas(!todas)}>
            {todas ? 'Ver menos' : `Ver las ${lista.length}`}
          </button>
        )}
      </details>
      {/* Fuera del panel: su resultado no se confunde con el de «Revisar ahora». */}
      {agregando && <AgregarPropuestas propuestas={agregando} alCerrar={() => setAgregando(null)} />}
    </>
  );
}
