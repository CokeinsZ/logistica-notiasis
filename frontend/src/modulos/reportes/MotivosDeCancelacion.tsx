import { useId, useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { Desplazable } from '@compartido/ui';

import { useMotivosDeCancelacion, type ProductoCancelado } from './consultas';
import { numero, porcentaje } from './formato';
import { Montos } from './Montos';
import type { Rango } from './rangos';

/** Cómo se reconoce un producto en la lista: por su ID en Dropi o, sin él, por su nombre. */
function clave(p: ProductoCancelado): string {
  return p.producto_id_externo != null ? `id:${p.producto_id_externo}` : `nombre:${p.nombre}`;
}

/** REP-07 · Por qué se cancelaron los pedidos del equipo en los días elegidos: de todos los productos o de uno. */
export function MotivosDeCancelacion({ rango, listo }: { rango: Rango; listo: boolean }) {
  const r = useMotivosDeCancelacion(rango, listo);
  const [elegido, setElegido] = useState('');
  const id = useId();
  const m = r.data;
  const producto = m?.productos.find((p) => clave(p) === elegido);
  const motivos = producto ? producto.motivos : (m?.motivos ?? []);
  const total = producto ? producto.pedidos : (m?.cancelados ?? 0);
  // DIN-06 · El valor, con `ver_valores` y de todos los productos (por producto no se reparte).
  const conValor = !producto && m?.valor_total != null;

  return (
    <>
      <h3 className="parte">Motivos de cancelación</h3>
      {r.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(r.error)}
        </div>
      )}
      {r.isPending && listo && <p className="cargando">Cargando…</p>}
      {m && m.cancelados === 0 && <p className="vacio">Ningún pedido cancelado por el equipo en estos días.</p>}
      {m && m.cancelados > 0 && (
        <div className={r.isPlaceholderData ? 'recargando' : undefined}>
          <p className="pequeno">
            Los {numero(m.cancelados)} pedidos que el equipo canceló en estos días (los cancelados de arriba), por qué se cancelaron. Un pedido
            con dos productos cuenta en los dos. Los motivos se cambian en Motivos.
            {m.valor_total != null && m.valor_total.length > 0 && (
              <>
                {' '}
                Valían <Montos valores={m.valor_total} /> (sin los que Dropi ya no tiene).
              </>
            )}
          </p>
          <div className="campo">
            <label htmlFor={`${id}-producto`}>Producto</label>
            <select id={`${id}-producto`} value={producto ? elegido : ''} onChange={(e) => setElegido(e.target.value)}>
              <option value="">Todos los productos</option>
              {m.productos.map((p) => (
                <option key={clave(p)} value={clave(p)}>
                  {p.nombre} ({numero(p.pedidos)})
                </option>
              ))}
            </select>
            {m.otros_productos > 0 && (
              <p className="pequeno">
                Y {numero(m.otros_productos)} productos más, con menos cancelados.
              </p>
            )}
          </div>
          <Desplazable etiqueta="Motivos de cancelación" clase="tarjeta">
            <table className="tabla">
              <caption className="oculto">
                Motivos de cancelación {producto ? `de ${producto.nombre}` : 'de todos los productos'}
              </caption>
              <thead>
                <tr>
                  <th scope="col">Motivo</th>
                  <th scope="col" className="numero">
                    Pedidos
                  </th>
                  <th scope="col" className="numero">
                    % de los cancelados
                  </th>
                  {conValor && (
                    <th scope="col" className="numero">
                      Valor
                    </th>
                  )}
                </tr>
              </thead>
              <tbody>
                {motivos.map((x) => (
                  <tr key={x.motivo ?? ''}>
                    <th scope="row">{x.motivo ?? 'Sin motivo'}</th>
                    <td className="numero">{numero(x.pedidos)}</td>
                    <td className="numero">{porcentaje(x.pedidos, total)}</td>
                    {conValor && (
                      <td className="numero sin-salto">
                        <Montos valores={x.valores ?? []} />
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </Desplazable>
        </div>
      )}
    </>
  );
}
