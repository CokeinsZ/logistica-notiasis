import { useMemo, useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { monedaDelPais, nombreDelPais } from '@compartido/formato/pais';
import { normalizar } from '@compartido/formato/texto';
import { useEmpresa } from '@modulos/cascaron';
import { ProductosSinCatalogo, type ProductoSinCatalogo } from '@modulos/pedidos';

import { AgregarTodos, productoDeLaFila } from './AgregarSinCatalogo';
import { useProductos, type Producto, type ProductoNuevo } from './consultas';
import { FormularioProducto } from './FormularioProducto';
import { HistorialDePrecios } from './HistorialDePrecios';
import { Proveedores } from './Proveedores';

/** Lo que se busca de un producto: nombre, IDs de Dropi, proveedor y especificaciones. */
function buscable(p: Producto): string {
  return normalizar([p.nombre, p.ids_dropi.join(' '), p.proveedor?.nombre, p.proveedor?.id_externo, p.especificaciones].join(' '));
}

/** PRO-01 a PRO-03 y PRO-05 · Los productos de la empresa: quien confirma los consulta (precios por
 * cantidad, especificaciones y proveedor); quien tiene `gestionar_productos` los cambia. */
export function PaginaProductos() {
  const { puede } = useEmpresa();
  const gestiona = puede('gestionar_productos');
  const [busqueda, setBusqueda] = useState('');
  const [conDesactivados, setConDesactivados] = useState(false);
  const [editando, setEditando] = useState<Producto | 'nuevo' | null>(null);
  const [historial, setHistorial] = useState<Producto | null>(null);
  // PED-08 · Uno que llega en los pedidos (el formulario sale lleno) o todos los de la lista.
  const [desdePedido, setDesdePedido] = useState<ProductoNuevo | null>(null);
  const [porAgregar, setPorAgregar] = useState<ProductoSinCatalogo[] | null>(null);
  const productos = useProductos(gestiona && conDesactivados);
  const texto = normalizar(busqueda);
  const todos = productos.data ?? [];
  const visibles = useMemo(() => todos.filter((p) => buscable(p).includes(texto)), [todos, texto]);
  // Con cuentas de Dropi en varios países, cada producto dice el suyo.
  const variosPaises = new Set(todos.map((p) => p.pais)).size > 1;

  return (
    <>
      <section aria-labelledby="titulo-productos">
        <div className="encabezado-seccion">
          <h2 id="titulo-productos">Productos</h2>
          {gestiona && (
            <button type="button" className="boton primario" onClick={() => setEditando('nuevo')}>
              Agregar producto
            </button>
          )}
        </div>
        <div className="buscador">
          <input
            type="search"
            value={busqueda}
            onChange={(e) => setBusqueda(e.target.value)}
            placeholder="Buscar producto, ID o proveedor…"
            aria-label="Buscar producto"
            autoComplete="off"
          />
          <button type="button" onClick={() => setBusqueda('')}>
            Borrar
          </button>
        </div>
        {gestiona && (
          <label className="casilla">
            <input type="checkbox" checked={conDesactivados} onChange={(e) => setConDesactivados(e.target.checked)} />
            Ver también los desactivados
          </label>
        )}
        {productos.isPending && <p className="cargando">Cargando productos…</p>}
        {productos.error && (
          <div className="aviso" role="alert">
            {mensajeDeError(productos.error)}
          </div>
        )}
        {productos.data && (
          <p className="pequeno" aria-live="polite">
            {todos.length === 0
              ? 'Todavía no hay productos registrados.'
              : `${visibles.length} de ${todos.length} productos.${gestiona ? '' : ' Solo lectura.'}`}
          </p>
        )}
        <ul className="lista" aria-label="Lista de productos">
          {visibles.map((p) => (
            <li key={p.id} className="tarjeta" aria-label={p.nombre}>
              <div className="fila">
                <span className="nombre">{p.nombre}</span>
                {!p.activo && <span className="insignia">Desactivado</span>}
              </div>
              <div className="pequeno">
                {variosPaises && `${nombreDelPais(p.pais)} · `}
                IDs Dropi: {p.ids_dropi.join(', ') || '–'}
                {p.proveedor && ` · Proveedor: ${p.proveedor.nombre}`}
                {p.proveedor?.id_externo && ` (ID ${p.proveedor.id_externo})`}
                {p.proveedor?.ciudad_bodega && ` · Bodega en ${p.proveedor.ciudad_bodega}`}
              </div>
              <div className="precios">
                {p.precios.length === 0 && <span>Sin precios</span>}
                {p.precios.map((x) => (
                  <span key={x.cantidad}>
                    x{x.cantidad} <b>{dinero(x.precio, monedaDelPais(p.pais))}</b>
                  </span>
                ))}
              </div>
              {p.especificaciones && <div className="especificaciones">{p.especificaciones}</div>}
              <div className="acciones">
                {gestiona && (
                  <button type="button" className="boton" onClick={() => setEditando(p)}>
                    Editar
                  </button>
                )}
                <button type="button" className="boton" onClick={() => setHistorial(p)}>
                  Precios anteriores
                </button>
              </div>
            </li>
          ))}
        </ul>
      </section>
      {gestiona && (
        <ProductosSinCatalogo
          alAgregar={(fila, todas) => setDesdePedido(productoDeLaFila(fila, todas))}
          alAgregarTodos={setPorAgregar}
        />
      )}
      {gestiona && <Proveedores />}
      {editando && <FormularioProducto producto={editando === 'nuevo' ? null : editando} alCerrar={() => setEditando(null)} />}
      {desdePedido && <FormularioProducto producto={null} inicial={desdePedido} alCerrar={() => setDesdePedido(null)} />}
      {porAgregar && <AgregarTodos filas={porAgregar} alCerrar={() => setPorAgregar(null)} />}
      {historial && <HistorialDePrecios producto={historial} alCerrar={() => setHistorial(null)} />}
    </>
  );
}
