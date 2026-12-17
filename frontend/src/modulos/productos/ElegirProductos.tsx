import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router';

import { normalizar } from '@compartido/formato/texto';

/** Lo que hace falta de un producto del catálogo para elegirlo. */
export interface ProductoParaElegir {
  id: number;
  nombre: string;
  activo: boolean;
  /** Si viene y la lista tiene de varios países, sale junto al nombre. */
  pais?: string;
}

/** Lo que dice el selector según para qué se eligen los productos. */
export interface TextosDeElegirProductos {
  leyenda: string;
  ayuda: string;
  /** El botón de la lista, sin ninguno elegido. */
  ninguno: string;
  /** El enlace para quitar todos los elegidos. */
  quitarTodos: string;
  /** Si no hay ninguno para elegir. Por omisión, que se agreguen en «Productos». */
  sinProductos?: ReactNode;
}

/** El nombre de un producto en la lista: con su país si la empresa vende en más de uno, y si está desactivado. */
export function nombreDeProducto(p: ProductoParaElegir, variosPaises: boolean): string {
  return `${p.nombre}${variosPaises && p.pais ? ` (${p.pais})` : ''}${p.activo ? '' : ' · desactivado'}`;
}

/** Productos del catálogo de la empresa: los elegidos como fichas que se quitan con ✕ y una lista desplegable con
 * buscador para marcar varios. Lo usan las plantillas de WhatsApp (NOT-01) y la transportadora por producto de cada
 * ciudad (ENV-02). Los desactivados no se ofrecen, pero se conservan si ya estaban elegidos. */
export function ElegirProductos({
  catalogo,
  elegidos,
  alCambiar,
  textos,
  ocupados,
  error,
}: {
  /** El catálogo; `undefined` mientras carga. */
  catalogo: ProductoParaElegir[] | undefined;
  elegidos: number[];
  alCambiar: (ids: number[]) => void;
  textos: TextosDeElegirProductos;
  /** Los que no se pueden marcar aquí, con el porqué (ej: ya van con otra transportadora). */
  ocupados?: ReadonlyMap<number, string>;
  error?: string;
}) {
  const id = useId();
  const [abierta, setAbierta] = useState(false);
  const [texto, setTexto] = useState('');
  const caja = useRef<HTMLDivElement>(null);

  // Se cierra al hacer clic o enfocar fuera, o con Escape.
  useEffect(() => {
    if (!abierta) return;
    const fuera = (evento: Event) => {
      if (caja.current && !caja.current.contains(evento.target as Node)) setAbierta(false);
    };
    document.addEventListener('pointerdown', fuera);
    document.addEventListener('focusin', fuera);
    return () => {
      document.removeEventListener('pointerdown', fuera);
      document.removeEventListener('focusin', fuera);
    };
  }, [abierta]);

  const lista = catalogo ?? [];
  const variosPaises = new Set(lista.map((p) => p.pais)).size > 1;
  const porId = new Map(lista.map((p) => [p.id, p]));
  const buscado = normalizar(texto);
  const visibles = lista
    .filter((p) => p.activo || elegidos.includes(p.id))
    .filter((p) => !buscado || normalizar(p.nombre).includes(buscado))
    .sort((a, b) => a.nombre.localeCompare(b.nombre, 'es'));
  const marcar = (producto: number, si: boolean) =>
    alCambiar(si ? [...elegidos.filter((x) => x !== producto), producto] : elegidos.filter((x) => x !== producto));
  const resumen =
    elegidos.length === 0 ? textos.ninguno : elegidos.length === 1 ? '1 producto elegido' : `${elegidos.length} productos elegidos`;

  return (
    <fieldset
      className="campo elegir-productos"
      aria-describedby={`${id}-ayuda${error ? ` ${id}-error` : ''}`}
      onKeyDown={(evento) => {
        // Escape cierra la lista, no la ventana del formulario.
        if (evento.key === 'Escape' && abierta) {
          evento.preventDefault();
          evento.stopPropagation();
          setAbierta(false);
        }
      }}
    >
      <legend>{textos.leyenda}</legend>
      <div className="ayuda" id={`${id}-ayuda`}>
        {textos.ayuda}
      </div>
      {elegidos.length > 0 && (
        <ul className="chips elegidos" aria-label="Productos elegidos">
          {elegidos.map((x) => {
            const producto = porId.get(x);
            const nombre = producto ? nombreDeProducto(producto, variosPaises) : `Producto ${x}`;
            return (
              <li key={x} className="chip">
                {nombre}
                <button type="button" className="quitar" aria-label={`Quitar ${nombre}`} onClick={() => marcar(x, false)}>
                  ✕
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <div className="combo" ref={caja}>
        <button type="button" className="combo-boton" aria-expanded={abierta} aria-controls={`${id}-lista`} onClick={() => setAbierta(!abierta)}>
          <span>{resumen}</span>
          <span aria-hidden="true">{abierta ? '▴' : '▾'}</span>
        </button>
        {abierta && (
          <div className="combo-panel" id={`${id}-lista`}>
            {catalogo === undefined ? (
              <p className="cargando">Cargando los productos…</p>
            ) : lista.length === 0 ? (
              <p className="pequeno">
                {textos.sinProductos ?? (
                  <>
                    Todavía no hay productos en el catálogo: agrégalos en <Link to="/app/productos">Productos</Link>.
                  </>
                )}
              </p>
            ) : (
              <>
                <input
                  type="search"
                  className="combo-buscar"
                  value={texto}
                  onChange={(e) => setTexto(e.target.value)}
                  placeholder="Buscar producto…"
                  aria-label="Buscar producto"
                  autoComplete="off"
                  autoFocus
                />
                <div className="combo-opciones" role="group" aria-label="Productos del catálogo">
                  {visibles.length === 0 && <p className="pequeno">Ningún producto coincide.</p>}
                  {visibles.map((p) => {
                    const motivo = elegidos.includes(p.id) ? undefined : ocupados?.get(p.id);
                    return (
                      <label key={p.id} className={motivo ? 'casilla ocupado' : 'casilla'}>
                        <input
                          type="checkbox"
                          checked={elegidos.includes(p.id)}
                          disabled={motivo !== undefined}
                          onChange={(e) => marcar(p.id, e.target.checked)}
                        />
                        {nombreDeProducto(p, variosPaises)}
                        {motivo && <span className="pequeno"> · {motivo}</span>}
                      </label>
                    );
                  })}
                </div>
                {elegidos.length > 0 && (
                  <button type="button" className="boton-enlace" onClick={() => alCambiar([])}>
                    {textos.quitarTodos}
                  </button>
                )}
              </>
            )}
          </div>
        )}
      </div>
      {error && (
        <div className="error-campo" id={`${id}-error`} role="alert">
          {error}
        </div>
      )}
    </fieldset>
  );
}
