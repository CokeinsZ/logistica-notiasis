import { mensajeDeError } from '@compartido/api/cliente';
import { fechaYHora } from '@compartido/formato/fecha';
import { nombreDelPais } from '@compartido/formato/pais';
import { Desplazable } from '@compartido/ui';

import { useProductosSinCatalogo, type ProductoSinCatalogo } from './consultas';

/** PED-08 · Productos que llegan en los pedidos de Dropi sin estar en el catálogo: agregarlos (con su ID de
 * Dropi) une sus pedidos al producto y a sus precios. Solo para quien gestiona productos. Agregarlos lo hace
 * el módulo de productos (lo pasa la página: este módulo no depende de él), uno por uno o todos de una vez. */
export function ProductosSinCatalogo({
  alAgregar,
  alAgregarTodos,
}: {
  alAgregar?: (fila: ProductoSinCatalogo, todas: ProductoSinCatalogo[]) => void;
  alAgregarTodos?: (todas: ProductoSinCatalogo[]) => void;
}) {
  const productos = useProductosSinCatalogo(true);
  if (productos.data?.length === 0) return null;
  // Con cuentas en varios países, el producto se agrega en el país de la cuenta donde llega.
  const variosPaises = new Set((productos.data ?? []).map((p) => p.pais)).size > 1;
  return (
    <section aria-labelledby="titulo-sin-catalogo">
      <div className="encabezado-seccion">
        <h2 id="titulo-sin-catalogo">Llegan en pedidos y no están en el catálogo</h2>
        {alAgregarTodos && productos.data && (
          <button type="button" className="boton primario" onClick={() => alAgregarTodos(productos.data)}>
            Agregar todos al catálogo
          </button>
        )}
      </div>
      {productos.isPending && <p className="cargando">Cargando…</p>}
      {productos.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(productos.error)}
        </div>
      )}
      {productos.data && (
        <>
          <p className="pequeno">Agrégalos con su ID de Dropi para ver sus precios y especificaciones en los pedidos.</p>
          <Desplazable etiqueta="Productos sin catálogo">
            <table className="tabla" aria-label="Productos sin catálogo">
              <thead>
                <tr>
                  <th>Producto</th>
                  {variosPaises && <th>País</th>}
                  <th>ID Dropi</th>
                  <th className="numero">Pedidos</th>
                  <th>Último pedido</th>
                  {alAgregar && (
                    <th>
                      <span className="oculto">Agregar</span>
                    </th>
                  )}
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
                    {alAgregar && (
                      <td>
                        <button type="button" className="boton" aria-label={`Agregar ${p.nombre} al catálogo`}
                          onClick={() => alAgregar(p, productos.data)}>
                          Agregar
                        </button>
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </Desplazable>
        </>
      )}
    </section>
  );
}
