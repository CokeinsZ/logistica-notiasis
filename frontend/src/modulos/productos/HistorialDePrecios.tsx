import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { monedaDelPais } from '@compartido/formato/pais';
import { dia } from '@compartido/formato/fecha';
import { Dialogo } from '@compartido/ui';

import { useHistorialDePrecios, type Producto } from './consultas';

/** PRO-03 · Los precios que ha tenido un producto, con su vigencia (para revisar pedidos de otros días). */
export function HistorialDePrecios({ producto, alCerrar }: { producto: Producto; alCerrar: () => void }) {
  const historial = useHistorialDePrecios(producto.id);
  return (
    <Dialogo titulo={`Precios de ${producto.nombre}`} alCerrar={alCerrar}>
      {historial.isPending && <p className="cargando">Cargando…</p>}
      {historial.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(historial.error)}
        </div>
      )}
      {historial.data?.length === 0 && <p className="vacio">Este producto no tiene precios.</p>}
      {historial.data && historial.data.length > 0 && (
        <table className="tabla">
          <thead>
            <tr>
              <th scope="col">Cantidad</th>
              <th scope="col" className="numero">
                Precio
              </th>
              <th scope="col">Desde</th>
              <th scope="col">Hasta</th>
            </tr>
          </thead>
          <tbody>
            {historial.data.map((p) => (
              <tr key={`${p.cantidad}-${p.desde}`}>
                <td>x{p.cantidad}</td>
                <td className="numero">{dinero(p.precio, monedaDelPais(producto.pais))}</td>
                <td>{dia(p.desde)}</td>
                <td>{p.hasta ? dia(p.hasta) : 'Vigente'}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <div className="acciones">
        <button type="button" className="boton" onClick={alCerrar}>
          Cerrar
        </button>
      </div>
    </Dialogo>
  );
}
