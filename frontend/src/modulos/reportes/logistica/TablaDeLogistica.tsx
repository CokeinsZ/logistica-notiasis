import { useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { Desplazable } from '@compartido/ui';

import {
  useNivelDeLogistica,
  type ConsultaDeLogistica,
  type DimensionDeLogistica,
  type FilaDeLogistica,
  type MedidasDeLogistica,
} from '../consultas';
import { diferencia, enCuantos, semaforo, texto, type Columna } from './columnas';
import { PedidosQueFaltan } from './PedidosQueFaltan';

export const NOMBRE_DE_DIMENSION: Record<DimensionDeLogistica, string> = {
  producto: 'Producto',
  transportadora: 'Transportadora',
  departamento: 'Departamento',
  ciudad: 'Ciudad',
};

const ANCHO_MINIMO = 60;
const ANCHO_MAXIMO = 600;
export const ANCHO_DEL_NOMBRE = 240;

interface Contexto {
  consulta: ConsultaDeLogistica;
  vista: DimensionDeLogistica;
  columnas: Columna[];
  moneda: string;
  alAbrirProducto: (clave: string, nombre: string) => void;
}

/** LOG-11 · El encabezado de una columna, que se ensancha arrastrando su borde o con las flechas del teclado. */
function Encabezado({
  titulo,
  ancho,
  alCambiar,
  clase = 'numero',
}: {
  titulo: string;
  ancho: number;
  alCambiar: (ancho: number) => void;
  clase?: string;
}) {
  const inicio = useRef<{ x: number; ancho: number } | null>(null);
  const acotar = (a: number) => Math.min(ANCHO_MAXIMO, Math.max(ANCHO_MINIMO, Math.round(a)));
  const teclado = (e: KeyboardEvent) => {
    const paso = e.shiftKey ? 48 : 16;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      alCambiar(acotar(ancho + (e.key === 'ArrowRight' ? paso : -paso)));
    }
  };
  const empezar = (e: PointerEvent<HTMLSpanElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    inicio.current = { x: e.clientX, ancho };
  };
  const mover = (e: PointerEvent<HTMLSpanElement>) => {
    if (inicio.current) alCambiar(acotar(inicio.current.ancho + e.clientX - inicio.current.x));
  };
  return (
    <th scope="col" className={clase}>
      {titulo}
      <span
        role="separator"
        aria-orientation="vertical"
        aria-label={`Ancho de ${titulo}`}
        aria-valuenow={ancho}
        aria-valuemin={ANCHO_MINIMO}
        aria-valuemax={ANCHO_MAXIMO}
        tabIndex={0}
        className="ajustar-ancho"
        onKeyDown={teclado}
        onPointerDown={empezar}
        onPointerMove={mover}
        onPointerUp={() => (inicio.current = null)}
      />
    </th>
  );
}

/** Las celdas de unas medidas, con lo que se midió de cada tiempo y la comparación debajo, si las hay. */
function Celdas({
  medidas,
  total,
  antes,
  totalAntes,
  columnas,
  moneda,
}: {
  medidas: MedidasDeLogistica;
  total: MedidasDeLogistica;
  antes?: MedidasDeLogistica | null;
  totalAntes?: MedidasDeLogistica | null;
  columnas: Columna[];
  moneda: string;
}) {
  return (
    <>
      {columnas.map((c) => {
        const valor = c.valor(medidas, total);
        const anterior = antes && totalAntes ? c.valor(antes, totalAntes) : null;
        const cambio = antes ? diferencia(c, valor, anterior) : null;
        const medidos = c.medidos && enCuantos(c.medidos(medidas));
        const medidosAntes = antes && c.medidos && enCuantos(c.medidos(antes));
        return (
          <td key={c.clave} className={['numero', c.semaforo ? semaforo(valor) : undefined].filter(Boolean).join(' ')}>
            {texto(c.tipo, valor, moneda)}
            {medidos && <span className="medidos">{medidos}</span>}
            {antes && (
              <span className="antes">
                {texto(c.tipo, anterior, moneda)}
                {cambio && (
                  <span className={cambio.tono ? `texto-${cambio.tono}` : undefined}>
                    {' '}
                    {cambio.flecha} {cambio.texto}
                  </span>
                )}
              </span>
            )}
            {medidosAntes && <span className="antes">{medidosAntes}</span>}
          </td>
        );
      })}
    </>
  );
}

/** Una fila y, abierta, las suyas (se piden al abrirla). */
function FilaDeArbol({
  fila,
  nivel,
  ruta,
  dimension,
  debajo,
  total,
  totalAntes,
  ctx,
}: {
  fila: FilaDeLogistica;
  nivel: number;
  ruta: string[];
  dimension: DimensionDeLogistica;
  debajo: number;
  total: MedidasDeLogistica;
  totalAntes?: MedidasDeLogistica | null;
  ctx: Contexto;
}) {
  const [abierta, setAbierta] = useState(false);
  const nombre = (
    <>
      {dimension === 'producto' ? (
        <button type="button" className="enlace" onClick={() => ctx.alAbrirProducto(fila.clave, fila.nombre)}>
          {fila.nombre}
        </button>
      ) : (
        fila.nombre
      )}
      {fila.detalle && <span className="pequeno"> {fila.detalle}</span>}
    </>
  );
  return (
    <>
      <tr className={nivel > 0 ? 'subfila' : undefined}>
        <th scope="row" style={{ paddingLeft: `${8 + nivel * 18}px` }}>
          {debajo > 0 && (
            <button
              type="button"
              className="abrir-fila"
              aria-expanded={abierta}
              aria-label={`${abierta ? 'Cerrar' : 'Abrir'} ${fila.nombre}`}
              onClick={() => setAbierta(!abierta)}
            >
              {abierta ? '▾' : '▸'}
            </button>
          )}
          {nombre}
        </th>
        <Celdas medidas={fila.medidas} total={total} antes={fila.antes} totalAntes={totalAntes} columnas={ctx.columnas} moneda={ctx.moneda} />
      </tr>
      {abierta && <Hijos ruta={ruta} nivel={nivel + 1} ctx={ctx} />}
    </>
  );
}

/** Las filas de un nivel debajo de una fila abierta. */
function Hijos({ ruta, nivel, ctx }: { ruta: string[]; nivel: number; ctx: Contexto }) {
  const consulta = useNivelDeLogistica(ctx.consulta, ctx.vista, ruta, true);
  const n = consulta.data;
  if (consulta.error || !n) {
    return (
      <tr className="subfila">
        <td colSpan={ctx.columnas.length + 1} className="pequeno" style={{ paddingLeft: `${8 + nivel * 18}px` }}>
          {consulta.error ? mensajeDeError(consulta.error) : 'Cargando…'}
        </td>
      </tr>
    );
  }
  return (
    <>
      {n.filas.map((f) => (
        <FilaDeArbol
          key={f.clave}
          fila={f}
          nivel={nivel}
          ruta={[...ruta, f.clave]}
          dimension={n.dimension}
          debajo={n.debajo}
          total={n.total}
          totalAntes={n.total_antes}
          ctx={ctx}
        />
      ))}
    </>
  );
}

/** LOG-01 a LOG-05 · La tabla en árbol de la vista: el primer nivel, que abre los de abajo, y el total. */
export function TablaDeLogistica({
  consulta,
  vista,
  columnas,
  moneda,
  anchos,
  alCambiarAncho,
  alAbrirProducto,
}: {
  consulta: ConsultaDeLogistica;
  vista: DimensionDeLogistica;
  columnas: Columna[];
  moneda: string;
  anchos: Partial<Record<string, number>>;
  alCambiarAncho: (clave: string, ancho: number) => void;
  alAbrirProducto: (clave: string, nombre: string) => void;
}) {
  const raiz = useNivelDeLogistica(consulta, vista, [], true);
  const n = raiz.data;
  const ctx: Contexto = { consulta, vista, columnas, moneda, alAbrirProducto };
  const anchoDe = (c: Columna) => anchos[c.clave] ?? c.ancho;
  const anchoDelNombre = anchos.nombre ?? ANCHO_DEL_NOMBRE;
  if (raiz.error) {
    return (
      <div className="aviso" role="alert">
        {mensajeDeError(raiz.error)}
      </div>
    );
  }
  if (!n) return <p className="cargando">Cargando…</p>;
  if (n.filas.length === 0) {
    return (
      <>
        <PedidosQueFaltan nivel={n} />
        <p className="vacio">No hay pedidos confirmados con estos filtros.</p>
      </>
    );
  }
  return (
    <div className={raiz.isPlaceholderData ? 'recargando' : undefined}>
      <PedidosQueFaltan nivel={n} />
      <Desplazable etiqueta="Logística" clase="tarjeta">
        <table className="tabla tabla-logistica" style={{ width: anchoDelNombre + columnas.reduce((s, c) => s + anchoDe(c), 0) }}>
          <caption className="oculto">Logística por {NOMBRE_DE_DIMENSION[vista].toLowerCase()}</caption>
          <colgroup>
            <col style={{ width: anchoDelNombre }} />
            {columnas.map((c) => (
              <col key={c.clave} style={{ width: anchoDe(c) }} />
            ))}
          </colgroup>
          <thead>
            <tr>
              <Encabezado
                titulo={NOMBRE_DE_DIMENSION[vista]}
                ancho={anchoDelNombre}
                alCambiar={(a) => alCambiarAncho('nombre', a)}
                clase="columna-nombre"
              />
              {columnas.map((c) => (
                <Encabezado key={c.clave} titulo={c.titulo} ancho={anchoDe(c)} alCambiar={(a) => alCambiarAncho(c.clave, a)} />
              ))}
            </tr>
          </thead>
          <tbody>
            {n.filas.map((f) => (
              <FilaDeArbol
                key={f.clave}
                fila={f}
                nivel={0}
                ruta={[f.clave]}
                dimension={n.dimension}
                debajo={n.debajo}
                total={n.total}
                totalAntes={n.total_antes}
                ctx={ctx}
              />
            ))}
          </tbody>
          <tfoot>
            <tr>
              <th scope="row">Total</th>
              <Celdas medidas={n.total} total={n.total} antes={n.total_antes} totalAntes={n.total_antes} columnas={columnas} moneda={moneda} />
            </tr>
          </tfoot>
        </table>
      </Desplazable>
    </div>
  );
}
