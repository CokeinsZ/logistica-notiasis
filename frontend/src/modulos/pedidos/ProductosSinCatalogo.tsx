import { mensajeDeError } from '@compartido/api/cliente';
import { fechaYHora } from '@compartido/formato/fecha';
import { nombreDelPais } from '@compartido/formato/pais';

import { useProductosSinCatalogo } from './consultas';

/** PED-08 · Productos que llegan en los pedidos de Dropi sin estar en el catálogo: agregarlos (con su ID de
 * Dropi) une sus pedidos al producto y a sus precios. Solo para quien gestiona productos. */
export function ProductosSinCatalogo() {
  const productos = useProductosSinCatalogo(true);
  if (productos.data?.length === 0) return null;
  // Con cuentas en varios países, el producto se agrega en el país de la cuenta donde llega.
  const variosPaises = new Set((productos.data ?? []).map((p) => p.pais)).size > 1;
  return (
    <section aria-labelledby="titulo-sin-catalogo">
      <h2 id="titulo-sin-catalogo">Llegan en pedidos y no están en el catálogo</h2>
      {productos.isPending && <p className="cargando">Cargando…</p>}
      {productos.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(productos.error)}
        </div>
      )}
      {productos.data && (
        <>
          <p className="pequeno">Agrégalos con su ID de Dropi para ver sus precios y especificaciones en los pedidos.</p>
          <table className="tabla" aria-label="Productos sin catálogo">
            <thead>
              <tr>
                <th>Producto</th>
                {variosPaises && <th>País</th>}
                <th>ID Dropi</th>
                <th className="numero">Pedidos</th>
                <th>Último pedido</th>
              </tr>
            </thead>
            <tbody>
              {productos.data.map((p) => (
                <tr key={`${p.pais}-${p.producto_id_externo ?? 'sin-id'}-${p.nombre}`}>
                  <td>{p.nombre}</td>
                  {variosPaises && <td>{nombreDelPais(p.pais)}</td>}
                  <td>{p.producto_id_externo ?? '—'}</td>
                  <td className="numero">{p.pedidos}</td>
                  <td>{fechaYHora(p.ultimo_pedido_en)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </section>
  );
}
