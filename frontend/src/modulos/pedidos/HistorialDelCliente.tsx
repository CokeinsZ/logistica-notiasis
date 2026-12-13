import { dia } from '@compartido/formato/fecha';
import { Desplazable } from '@compartido/ui';

import { useFicha, type HistorialCliente } from './consultas';
import { claseDeGrupo, textoDeGrupo } from './grupos';

/** CLI-02 · Los pedidos del cliente en la empresa (reconocido por su celular): cuántos hay en cada grupo y los
 * más recientes. Solo con `ver_clientes` o `gestionar_pedidos`. */
export function HistorialDelCliente({ historial }: { historial: HistorialCliente }) {
  return (
    <section aria-label="Historial del cliente">
      <h4>Historial del cliente</h4>
      <p className="pequeno">
        {historial.pedidos === 1 ? 'Es su primer pedido.' : `${historial.pedidos} pedidos en total, contando este.`}
      </p>
      {historial.por_grupo.length > 0 && (
        <div className="insignias">
          {historial.por_grupo.map((g) => (
            <span key={g.grupo} className={claseDeGrupo(g.grupo)}>
              {textoDeGrupo(g.grupo)}: {g.pedidos}
            </span>
          ))}
        </div>
      )}
      {historial.otros.length > 0 && (
        <Desplazable etiqueta="Otros pedidos del cliente">
          <table className="tabla" aria-label="Otros pedidos del cliente">
            <thead>
              <tr>
                <th>Pedido</th>
                <th>Día</th>
                <th>Productos</th>
                <th>Grupo</th>
              </tr>
            </thead>
            <tbody>
              {historial.otros.map((p) => (
                <tr key={p.id}>
                  <td>#{p.id_externo}</td>
                  <td>{dia(p.fecha)}</td>
                  <td>{p.productos}</td>
                  <td>{textoDeGrupo(p.grupo)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Desplazable>
      )}
    </section>
  );
}

/** El historial del cliente de un pedido (lee la ficha del pedido). */
export function HistorialDelClienteDelPedido({ id }: { id: number }) {
  const ficha = useFicha(id);
  const historial = ficha.data?.historial_del_cliente;
  return historial ? <HistorialDelCliente historial={historial} /> : null;
}
