import { useState } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { nombreDelPais } from '@compartido/formato/pais';
import { normalizar } from '@compartido/formato/texto';
import { Dialogo } from '@compartido/ui';
import type { ProductoSinCatalogo } from '@modulos/pedidos';

import { agregarProductos, type ProductoNuevo } from './consultas';

const clave = (pais: string, nombre: string) => `${pais}|${normalizar(nombre)}`;

/** PED-08 · Lo que se agrega de las filas de «Llegan en pedidos y no están en el catálogo». Las que se llaman
 * igual en el mismo país (con IDs distintos) son un solo producto con todos sus IDs: el catálogo no admite
 * dos con el mismo nombre. Queda el nombre de la que llega en más pedidos (la lista viene así ordenada). */
export function agrupar(filas: ProductoSinCatalogo[]): ProductoNuevo[] {
  const grupos = new Map<string, { nombre: string; pais: string; ids_dropi: number[] }>();
  for (const f of filas) {
    const k = clave(f.pais, f.nombre);
    const grupo = grupos.get(k) ?? { nombre: f.nombre, pais: f.pais, ids_dropi: [] };
    if (f.producto_id_externo !== null && f.producto_id_externo !== undefined) grupo.ids_dropi.push(f.producto_id_externo);
    grupos.set(k, grupo);
  }
  return [...grupos.values()];
}

/** El producto de una fila, con los IDs de las otras que se llaman igual. */
export function productoDeLaFila(fila: ProductoSinCatalogo, todas: ProductoSinCatalogo[]): ProductoNuevo {
  const k = clave(fila.pais, fila.nombre);
  return agrupar(todas).find((p) => clave(p.pais ?? 'CO', p.nombre) === k) ?? { nombre: fila.nombre, pais: fila.pais, ids_dropi: [] };
}

const cuantos = (n: number) => (n === 1 ? '1 producto' : `${n} productos`);

/** Agregar de una vez todo lo de la lista: con su nombre, su país y su ID de Dropi, sin precios. Al terminar
 * dice cuántos quedaron y cuáles no, con el motivo. */
export function AgregarTodos({ filas, alCerrar }: { filas: ProductoSinCatalogo[]; alCerrar: () => void }) {
  // Lo que había al abrir: si la lista se recarga mientras tanto, no cambia lo que se va a agregar.
  const [nuevos] = useState(() => agrupar(filas));
  const agregado = useCambio(agregarProductos, ['productos', 'proveedores', 'productos-sin-catalogo']);
  const resultado = agregado.data;
  const variosPaises = new Set(nuevos.map((p) => p.pais)).size > 1;
  const error = agregado.error;
  return (
    <Dialogo titulo="Agregar todos al catálogo" alCerrar={alCerrar}>
      {resultado ? (
        <>
          <p role="status">
            {resultado.agregados.length === 1 ? 'Se agregó 1 producto.' : `Se agregaron ${resultado.agregados.length} productos.`}
            {resultado.agregados.length > 0 && ' Ponles los precios con «Editar» en la lista de productos.'}
          </p>
          {resultado.omitidos.length > 0 && (
            <>
              <p>No se {resultado.omitidos.length === 1 ? 'agregó' : 'agregaron'} {cuantos(resultado.omitidos.length)}:</p>
              <ul aria-label="No se agregaron">
                {resultado.omitidos.map((o) => (
                  <li key={`${o.pais}-${o.nombre}`}>
                    <strong>{o.nombre}</strong>
                    {variosPaises && ` (${nombreDelPais(o.pais)})`}: {o.motivo}
                  </li>
                ))}
              </ul>
            </>
          )}
          <div className="acciones">
            <button type="button" className="boton primario" onClick={alCerrar}>
              Listo
            </button>
          </div>
        </>
      ) : (
        <>
          <p>
            Se agregan {cuantos(nuevos.length)} con su nombre, su país y su ID de Dropi, sin precios ni proveedor: después les
            pones los precios con «Editar». Sus pedidos quedan unidos al producto.
          </p>
          {nuevos.length < filas.length && (
            <p className="pequeno">Las filas que se llaman igual quedan en un solo producto con todos sus IDs de Dropi.</p>
          )}
          <div className="acciones">
            <button type="button" className="boton primario" disabled={agregado.isPending} onClick={() => agregado.mutate(nuevos)}>
              {agregado.isPending ? 'Agregando…' : `Agregar ${cuantos(nuevos.length)}`}
            </button>
            <button type="button" className="boton" onClick={alCerrar}>
              Cancelar
            </button>
          </div>
          {error && (
            <p className="mensaje error" role="alert">
              {(error instanceof ErrorApi && error.campo('productos')) || mensajeDeError(error)}
            </p>
          )}
        </>
      )}
    </Dialogo>
  );
}
