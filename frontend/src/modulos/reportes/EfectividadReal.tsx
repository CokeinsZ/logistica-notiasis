import { mensajeDeError } from '@compartido/api/cliente';
import { Desplazable } from '@compartido/ui';

import { useEfectividadReal, type CifrasDeEfectividad } from './consultas';
import { numero, porcentaje } from './formato';
import type { Rango } from './rangos';

function Fila({ nombre, c }: { nombre: string; c: CifrasDeEfectividad }) {
  return (
    <tr>
      <th scope="row">{nombre}</th>
      <td className="numero">
        {porcentaje(c.entregados, c.terminados)}
        {c.terminados > 0 && <div className="pequeno">de {numero(c.terminados)}</div>}
      </td>
      <td className="numero">{numero(c.confirmados)}</td>
      <td className="numero texto-bien">{numero(c.entregados)}</td>
      <td className="numero">
        {numero(c.devueltos)}
        {c.perdidos > 0 && (
          <div className="pequeno">{c.perdidos === 1 ? 'y 1 perdido' : `y ${numero(c.perdidos)} perdidos`}</div>
        )}
      </td>
      <td className="numero">{numero(c.cancelados)}</td>
      <td className="numero">{numero(c.en_curso)}</td>
    </tr>
  );
}

/** REP-06 · La efectividad real: de los pedidos que salieron de pendiente como confirmados en los días elegidos, cómo
 * van hoy, por quien los marcó (cada pedido en su última salida confirmada), con lo que nadie marcó y el equipo. */
export function EfectividadReal({ rango, listo }: { rango: Rango; listo: boolean }) {
  const r = useEfectividadReal(rango, listo);
  const e = r.data;

  return (
    <>
      <h3 className="parte">Efectividad real</h3>
      {r.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(r.error)}
        </div>
      )}
      {r.isPending && listo && <p className="cargando">Cargando…</p>}
      {e && e.equipo.confirmados === 0 && <p className="vacio">Ningún pedido salió confirmado de pendiente en estos días.</p>}
      {e && e.equipo.confirmados > 0 && (
        <div className={r.isPlaceholderData ? 'recargando' : undefined}>
          <p className="pequeno">
            De los {numero(e.equipo.confirmados)} pedidos que salieron de pendiente como confirmados en estos días, cómo van hoy, según
            quién los marcó. <b>Efectividad</b>: de los que terminaron (entregados, devueltos, perdidos o cancelados después de
            confirmarlos), la parte entregada. Los de los últimos días todavía van <b>en curso</b>: para ver la efectividad, elige un
            mes que ya pasó.
          </p>
          <Desplazable etiqueta="Efectividad real" clase="tarjeta">
            <table className="tabla">
              <caption className="oculto">Efectividad real de cada persona</caption>
              <thead>
                <tr>
                  <th scope="col">Persona</th>
                  <th scope="col" className="numero">
                    Efectividad
                  </th>
                  <th scope="col" className="numero">
                    Confirmados
                  </th>
                  <th scope="col" className="numero">
                    Entregados
                  </th>
                  <th scope="col" className="numero">
                    Devueltos
                  </th>
                  <th scope="col" className="numero">
                    Cancelados después
                  </th>
                  <th scope="col" className="numero">
                    En curso
                  </th>
                </tr>
              </thead>
              <tbody>
                {e.personas.map((p) => (
                  <Fila key={p.usuario_id} nombre={p.nombre || 'Persona sin nombre'} c={p.cifras} />
                ))}
                {e.sin_marcar.confirmados > 0 && <Fila nombre="Sin marcar" c={e.sin_marcar} />}
              </tbody>
              <tfoot>
                <Fila nombre="Equipo" c={e.equipo} />
              </tfoot>
            </table>
          </Desplazable>
        </div>
      )}
    </>
  );
}
