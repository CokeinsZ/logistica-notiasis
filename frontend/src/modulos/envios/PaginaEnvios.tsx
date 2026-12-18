import { useMutation } from '@tanstack/react-query';
import { useId, useMemo, useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { normalizar } from '@compartido/formato/texto';
import { Copiar } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import {
  descargarExcel,
  paraElProducto,
  useOficinas,
  useRecomendaciones,
  useTransportadorasDeLaEmpresa,
  type Oficina,
  type ProductoDeCiudad,
  type Propuesta,
  type Recomendacion,
  type RecomendacionDeProductos,
  type TransportadoraElegida,
} from './consultas';
import { FormularioOficina } from './FormularioOficina';
import { FormularioRecomendacion } from './FormularioRecomendacion';
import { PropuestasDeOficinas } from './PropuestasDeOficinas';
import { TransportadorasDeLaEmpresa } from './TransportadorasDeLaEmpresa';

type Vista = 'todo' | 'transportadoras' | 'oficinas';
type Edicion =
  | { tipo: 'recomendacion'; registro: Recomendacion | null }
  | { tipo: 'oficina'; registro: Oficina | null; propuesta?: Propuesta };

/** Dónde queda una recomendación: la ciudad escrita y el municipio que se reconoció. */
function lugar(r: Recomendacion): string {
  return [r.ciudad, r.municipio?.nombre, r.municipio?.departamento].join(' ');
}

/** Los productos de una línea, como se ven en la tarjeta de la ciudad. */
function nombres(productos: ProductoDeCiudad[]): string {
  return productos.map((p) => (p.activo ? p.nombre : `${p.nombre} (desactivado)`)).join(', ');
}

/** Las transportadoras de una ciudad: la suya y las de sus productos. */
function transportadorasDe(r: Recomendacion): (TransportadoraElegida | null | undefined)[] {
  return [r.transportadora, r.alterna, ...r.por_producto.flatMap((p) => [p.transportadora, p.alterna])];
}

/** Una transportadora con su alterna, como en el sistema actual: «TCC o Envía». */
function ConAlterna({ transportadora, alterna }: { transportadora: TransportadoraElegida; alterna?: TransportadoraElegida | null }) {
  return (
    <span>
      <span className="transportadora">{transportadora.nombre}</span>
      {alterna && <span className="pequeno"> o {alterna.nombre}</span>}
    </span>
  );
}

/** Los productos que van con otra transportadora en la ciudad, una línea por transportadora. */
function PorProducto({ ciudad, lineas }: { ciudad: string; lineas: RecomendacionDeProductos[] }) {
  return (
    <div className="por-producto" role="group" aria-label={`Productos con otra transportadora en ${ciudad}`}>
      {lineas.map((p) => (
        <div key={p.productos[0]?.id} className="linea-de-productos">
          <div className="fila">
            <span className="productos">{nombres(p.productos)}</span>
            <ConAlterna transportadora={p.transportadora} alterna={p.alterna} />
          </div>
          {p.nota && <div className="nota">{p.nota}</div>}
        </div>
      ))}
    </div>
  );
}

/** Para quien edita: la ciudad u oficina tiene una transportadora que la empresa quitó de su lista. */
function FueraDeLaLista({ transportadoras }: { transportadoras: (TransportadoraElegida | null | undefined)[] }) {
  return transportadoras.some((t) => t && !t.de_la_empresa) ? (
    <span className="insignia alerta">Transportadora fuera de la lista</span>
  ) : null;
}

/** ENV-01 a ENV-04 · «Transportadoras y oficinas», como en el sistema actual: se escribe la ciudad y sale
 * con qué transportadora enviar (la de la ciudad y la de los productos que van con otra allí; eligiendo un producto,
 * la de ese producto en cada ciudad) y en qué oficinas puede reclamar el cliente (en cada ciudad, primero las más
 * usadas: ENV-09). Quien edita ve además las oficinas propuestas a partir de los pedidos. Abajo, las
 * transportadoras con que trabaja la empresa (las que se eligen en cada ciudad y oficina). Con `exportar`, todo se
 * descarga en un Excel de dos hojas (ENV-11). */
export function PaginaEnvios() {
  const { puede } = useEmpresa();
  const editor = puede('editar_envios');
  const [busqueda, setBusqueda] = useState('');
  const [vista, setVista] = useState<Vista>('todo');
  const [conDesactivadas, setConDesactivadas] = useState(false);
  const [edicion, setEdicion] = useState<Edicion | null>(null);
  const [producto, setProducto] = useState<number | null>(null);
  const idProducto = useId();
  const recomendaciones = useRecomendaciones();
  const oficinas = useOficinas(editor && conDesactivadas);
  const deLaEmpresa = useTransportadorasDeLaEmpresa();
  const lista = deLaEmpresa.data?.transportadoras ?? [];

  const texto = normalizar(busqueda);
  const R = useMemo(
    () => (recomendaciones.data ?? []).filter((r) => normalizar(lugar(r)).includes(texto)),
    [recomendaciones.data, texto],
  );
  const O = useMemo(
    () =>
      (oficinas.data ?? []).filter((o) =>
        normalizar([o.departamento, o.ciudad, o.direccion, o.municipio?.nombre].join(' ')).includes(texto),
      ),
    [oficinas.data, texto],
  );
  // Los productos que van con otra transportadora en alguna ciudad: con los demás, la de la ciudad vale para todos.
  const conOtra = useMemo(() => {
    const porId = new Map<number, ProductoDeCiudad>();
    for (const p of (recomendaciones.data ?? []).flatMap((r) => r.por_producto.flatMap((x) => x.productos))) porId.set(p.id, p);
    return [...porId.values()].sort((a, b) => a.nombre.localeCompare(b.nombre, 'es'));
  }, [recomendaciones.data]);
  const elegido = conOtra.find((p) => p.id === producto) ?? null;
  const error = recomendaciones.error ?? oficinas.error ?? deLaEmpresa.error;
  const cerrar = () => setEdicion(null);
  const descarga = useMutation({ mutationFn: descargarExcel });

  return (
    <>
      <div className="buscador">
        <input
          type="search"
          value={busqueda}
          onChange={(e) => setBusqueda(e.target.value)}
          placeholder="Escribe la ciudad (ej: medellin)"
          aria-label="Buscar ciudad"
          autoComplete="off"
        />
        <button type="button" onClick={() => setBusqueda('')}>
          Borrar
        </button>
      </div>
      <div className="chips filtros" role="group" aria-label="Qué mostrar">
        {(
          [
            ['todo', 'Todo', null],
            ['transportadoras', 'Transportadoras', R.length],
            ['oficinas', 'Oficinas', O.length],
          ] as const
        ).map(([clave, nombre, cuantas]) => (
          <button key={clave} type="button" className="chip" aria-pressed={vista === clave} onClick={() => setVista(clave)}>
            {nombre} {cuantas !== null && <b>{cuantas}</b>}
          </button>
        ))}
      </div>
      {puede('exportar') && (
        <div className="acciones descargar-envios">
          <button type="button" className="boton" disabled={descarga.isPending} onClick={() => descarga.mutate()}>
            {descarga.isPending ? 'Preparando el Excel…' : 'Descargar Excel'}
          </button>
          <span className="pequeno">Dos hojas: transportadoras por ciudad y producto, y oficinas.</span>
        </div>
      )}
      {descarga.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(descarga.error)}
        </div>
      )}
      {error && (
        <div className="aviso" role="alert">
          {mensajeDeError(error)}
        </div>
      )}

      {vista !== 'oficinas' && (
        <section aria-labelledby="titulo-recomendaciones">
          <div className="encabezado-seccion">
            <h2 id="titulo-recomendaciones">Transportadora por ciudad y producto</h2>
            {editor && (
              <button type="button" className="boton primario" onClick={() => setEdicion({ tipo: 'recomendacion', registro: null })}>
                Agregar ciudad
              </button>
            )}
          </div>
          {conOtra.length > 0 && (
            <div className="filtro-producto">
              <label htmlFor={idProducto}>Producto</label>
              <select id={idProducto} value={elegido?.id ?? ''} onChange={(e) => setProducto(e.target.value ? Number(e.target.value) : null)}>
                <option value="">Todos los productos</option>
                {conOtra.map((p) => (
                  <option key={p.id} value={p.id}>
                    {nombres([p])}
                  </option>
                ))}
              </select>
            </div>
          )}
          {recomendaciones.isPending && <p className="cargando">Cargando…</p>}
          {recomendaciones.data && R.length === 0 && <p className="vacio">Esta ciudad no está en la lista de transportadoras.</p>}
          <ul className="lista" aria-label="Transportadora por ciudad y producto">
            {R.map((r) => {
              const delProducto = paraElProducto(r, elegido?.id ?? null);
              return (
                <li key={r.id} className="tarjeta recomendacion" aria-label={r.ciudad}>
                  <div className="fila">
                    <span className="nombre">{r.ciudad}</span>
                    {delProducto.transportadora ? (
                      <ConAlterna transportadora={delProducto.transportadora} alterna={delProducto.alterna} />
                    ) : (
                      // La ciudad no tiene una para todos («Ninguna»): solo la de los productos de abajo.
                      <span className="pequeno">{elegido ? 'Ninguna' : 'Solo por producto'}</span>
                    )}
                  </div>
                  {r.municipio ? (
                    <div className="pequeno">
                      {r.municipio.nombre}, {r.municipio.departamento}
                    </div>
                  ) : (
                    editor && <span className="insignia alerta">Ciudad sin reconocer</span>
                  )}
                  {elegido && delProducto.propia && <span className="insignia">Para {elegido.nombre}</span>}
                  {delProducto.nota && <div className="nota">{delProducto.nota}</div>}
                  {!elegido && r.por_producto.length > 0 && <PorProducto ciudad={r.ciudad} lineas={r.por_producto} />}
                  {editor && <FueraDeLaLista transportadoras={transportadorasDe(r)} />}
                  {editor && (
                    <div className="acciones">
                      <button type="button" className="boton" onClick={() => setEdicion({ tipo: 'recomendacion', registro: r })}>
                        Editar
                      </button>
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {vista !== 'transportadoras' && (
        <section aria-labelledby="titulo-oficinas">
          <div className="encabezado-seccion">
            <h2 id="titulo-oficinas">Oficinas · reclama en oficina</h2>
            {editor && (
              <button type="button" className="boton primario" onClick={() => setEdicion({ tipo: 'oficina', registro: null })}>
                Agregar oficina
              </button>
            )}
          </div>
          {editor && (
            <PropuestasDeOficinas
              busqueda={busqueda}
              alAgregar={(propuesta) => setEdicion({ tipo: 'oficina', registro: null, propuesta })}
            />
          )}
          {editor && (
            <label className="casilla">
              <input type="checkbox" checked={conDesactivadas} onChange={(e) => setConDesactivadas(e.target.checked)} />
              Ver también las desactivadas
            </label>
          )}
          {oficinas.isPending && <p className="cargando">Cargando…</p>}
          {oficinas.data && O.length === 0 && <p className="vacio">No hay oficinas para esa búsqueda.</p>}
          <ul className="lista" aria-label="Oficinas">
            {O.map((o) => (
              <li key={o.id} className="tarjeta" aria-label={`Oficina de ${o.ciudad}`}>
                <div className="fila">
                  <span className="nombre">{o.ciudad}</span>
                  <span className="pequeno">{o.departamento}</span>
                </div>
                <div className="direccion">
                  <span>{o.direccion}</span>
                  <Copiar texto={o.direccion} etiqueta={`Copiar la dirección de ${o.ciudad}`} />
                </div>
                <div className="nota">
                  {[o.transportadora?.nombre, o.nota].filter(Boolean).join(' · ')}{' '}
                  {!o.activa && <span className="insignia">Desactivada</span>}
                </div>
                {o.usos > 0 && (
                  <div className="pequeno">{o.usos === 1 ? 'Usada en 1 pedido' : `Usada en ${o.usos} pedidos`}</div>
                )}
                {editor && <FueraDeLaLista transportadoras={[o.transportadora]} />}
                {editor && (
                  <div className="acciones">
                    <button type="button" className="boton" onClick={() => setEdicion({ tipo: 'oficina', registro: o })}>
                      Editar
                    </button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {deLaEmpresa.data && (
        <TransportadorasDeLaEmpresa lista={lista} version={deLaEmpresa.data.version} editor={editor} />
      )}

      {edicion?.tipo === 'recomendacion' && (
        <FormularioRecomendacion recomendacion={edicion.registro} deLaEmpresa={lista} alCerrar={cerrar} />
      )}
      {edicion?.tipo === 'oficina' && (
        <FormularioOficina
          oficina={edicion.registro}
          propuesta={edicion.propuesta ?? null}
          deLaEmpresa={lista}
          alCerrar={cerrar}
        />
      )}
    </>
  );
}
