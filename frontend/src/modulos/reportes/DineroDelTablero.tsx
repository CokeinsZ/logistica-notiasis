import { type ReactNode } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { dia } from '@compartido/formato/fecha';
import { Desplazable } from '@compartido/ui';

import { useRentabilidad, type ConteoPorGrupo, type DineroAhora, type DineroDelPeriodo, type ProductoRentable } from './consultas';
import { numero, porcentaje } from './formato';
import { Montos, type Monto } from './Montos';
import type { Rango } from './rangos';

/** Una tarjeta de dinero (no abre nada): el título, los montos por moneda y una nota. */
function TarjetaDeDinero({ titulo, montos, detalle }: { titulo: string; montos: Monto[]; detalle?: ReactNode }) {
  const vacia = montos.length === 0;
  return (
    <div className="indicador">
      <span className="indicador-titulo">{titulo}</span>
      <strong>
        {vacia ? (
          '—'
        ) : (
          montos.map((m) => (
            <span key={m.moneda} className="monto">
              <Montos valores={[m]} />
              {montos.length > 1 && <em> {m.moneda}</em>}
            </span>
          ))
        )}
      </strong>
      {detalle && <small>{detalle}</small>}
    </div>
  );
}

/** Los montos de una lista por moneda que existen (`null`: no se sabe, no se muestra). */
function montosDe<T extends { moneda: string }>(lista: T[], valor: (x: T) => number | null | undefined): Monto[] {
  return lista.flatMap((x) => {
    const v = valor(x);
    return v == null ? [] : [{ moneda: x.moneda, total: v }];
  });
}

/** «exacta en 3 de 5; las demás, estimadas» o lo que corresponda. */
function deDondeLaGanancia(conGanancia: number, exactas: number, pedidos: number): string {
  const partes: string[] = [];
  if (conGanancia === 0) return pedidos > 0 ? 'sin costo todavía' : 'sin pedidos';
  if (exactas === conGanancia) partes.push(exactas === 1 ? 'la exacta de Dropi' : 'todas exactas de Dropi');
  else if (exactas === 0) partes.push('estimada (total − costo − flete)');
  else partes.push(`exacta en ${numero(exactas)} de ${numero(conGanancia)}; las demás, estimadas`);
  if (conGanancia < pedidos) partes.push(`${numero(pedidos - conGanancia)} sin costo`);
  return partes.join(' · ');
}

/** DIN-05 · El dinero de «Ahora mismo»: lo que está pendiente de confirmar y lo que sigue en curso. */
export function DineroAhoraMismo({ dinero }: { dinero: DineroAhora[] }) {
  const pendientes = dinero.reduce((n, d) => n + d.pendientes.pedidos, 0);
  const enCurso = dinero.reduce((n, d) => n + d.en_curso.pedidos, 0);
  const conGanancia = dinero.reduce((n, d) => n + d.en_curso.con_ganancia, 0);
  const exactas = dinero.reduce((n, d) => n + d.en_curso.exactas, 0);
  const pendientesConGanancia = dinero.reduce((n, d) => n + d.pendientes.con_ganancia, 0);
  return (
    <div className="indicadores" role="group" aria-label="Dinero de ahora mismo">
      <TarjetaDeDinero
        titulo="Valor pendiente de confirmar"
        montos={montosDe(dinero, (d) => d.pendientes.valor)}
        detalle={`${numero(pendientes)} ${pendientes === 1 ? 'pedido' : 'pedidos'}`}
      />
      <TarjetaDeDinero
        titulo="Dejarían si se confirman y entregan"
        montos={montosDe(dinero, (d) => d.pendientes.ganancia)}
        detalle={deDondeLaGanancia(pendientesConGanancia, 0, pendientes)}
      />
      <TarjetaDeDinero
        titulo="Valor en curso"
        montos={montosDe(dinero, (d) => d.en_curso.valor)}
        detalle={`${numero(enCurso)} por despachar, en camino, en oficina o en novedad`}
      />
      <TarjetaDeDinero titulo="Fletes si se devuelven" montos={montosDe(dinero, (d) => d.en_curso.fletes)} detalle="lo que cobraría Dropi" />
      <TarjetaDeDinero
        titulo="Ganancia si se entregan"
        montos={montosDe(dinero, (d) => d.en_curso.ganancia)}
        detalle={deDondeLaGanancia(conGanancia, exactas, enCurso)}
      />
    </div>
  );
}

/** DIN-04 · El valor de los pedidos de un grupo del periodo, por moneda (para su tarjeta). */
export function valorDelGrupo(dinero: DineroDelPeriodo[] | null | undefined, grupo: keyof DineroDelPeriodo['valor']): ReactNode {
  if (!dinero || dinero.length === 0) return undefined;
  return <Montos valores={dinero.map((d) => ({ moneda: d.moneda, total: d.valor[grupo] }))} />;
}

/** DIN-04 · Los promedios del periodo, de los confirmados. */
export function DineroDelPeriodoTarjetas({ dinero }: { dinero: DineroDelPeriodo[] }) {
  const confirmados = dinero.reduce((n, d) => n + d.confirmados, 0);
  const conGanancia = dinero.reduce((n, d) => n + d.con_ganancia, 0);
  const exactas = dinero.reduce((n, d) => n + d.exactas, 0);
  return (
    <div className="indicadores" role="group" aria-label="Dinero del periodo">
      <TarjetaDeDinero titulo="Valor de los creados" montos={montosDe(dinero, (d) => d.valor.total)} detalle="todos, se confirmen o no" />
      <TarjetaDeDinero titulo="Valor confirmado" montos={montosDe(dinero, (d) => d.valor.confirmados)} detalle={`${numero(confirmados)} confirmados`} />
      <TarjetaDeDinero titulo="Ticket promedio" montos={montosDe(dinero, (d) => d.ticket_promedio)} detalle="total de un pedido confirmado" />
      <TarjetaDeDinero titulo="Flete promedio" montos={montosDe(dinero, (d) => d.flete_promedio)} detalle="de los confirmados" />
      <TarjetaDeDinero titulo="Costo del producto promedio" montos={montosDe(dinero, (d) => d.costo_promedio)} detalle="lo que cobra el proveedor por pedido" />
      <TarjetaDeDinero
        titulo="Ganancia promedio por pedido"
        montos={montosDe(dinero, (d) => d.ganancia_promedio)}
        detalle={deDondeLaGanancia(conGanancia, exactas, confirmados)}
      />
    </div>
  );
}

/** Los días de un rango, los dos incluidos. */
function diasDelRango(desde: string, hasta: string): number {
  const ms = Date.parse(`${hasta}T00:00:00Z`) - Date.parse(`${desde}T00:00:00Z`);
  return Math.round(ms / 86_400_000) + 1;
}

/** REP-09 · El resumen del comportamiento diario del periodo: el día con más pedidos, el de más entregados, el
 * promedio por día y cuántos días tuvieron pedidos. Por día de creación, como el gráfico. */
export function ComportamientoDiario({ desde, hasta, dias }: { desde: string; hasta: string; dias: { fecha: string; grupos: ConteoPorGrupo }[] }) {
  const total = dias.reduce((n, d) => n + d.grupos.total, 0);
  const enElRango = diasDelRango(desde, hasta);
  // Entre iguales, el más reciente.
  const mayor = (valor: (g: ConteoPorGrupo) => number) =>
    dias.reduce<{ fecha: string; n: number } | null>((m, d) => (valor(d.grupos) > 0 && (!m || valor(d.grupos) >= m.n) ? { fecha: d.fecha, n: valor(d.grupos) } : m), null);
  const pico = mayor((g) => g.total);
  const entregados = mayor((g) => g.entregado);
  const promedio = enElRango > 0 ? total / enElRango : 0;
  return (
    <div className="indicadores" role="group" aria-label="Comportamiento diario">
      <div className="indicador">
        <span className="indicador-titulo">Día con más pedidos</span>
        <strong>{pico ? numero(pico.n) : '—'}</strong>
        <small>{pico ? dia(pico.fecha) : 'sin pedidos'}</small>
      </div>
      <div className="indicador">
        <span className="indicador-titulo">Día con más entregados</span>
        <strong>{entregados ? numero(entregados.n) : '—'}</strong>
        <small>{entregados ? `de los creados el ${dia(entregados.fecha)}` : 'ninguno todavía'}</small>
      </div>
      <div className="indicador">
        <span className="indicador-titulo">Promedio por día</span>
        <strong>{new Intl.NumberFormat('es-CO', { maximumFractionDigits: 1 }).format(promedio)}</strong>
        <small>pedidos creados</small>
      </div>
      <div className="indicador">
        <span className="indicador-titulo">Días del periodo</span>
        <strong>{numero(enElRango)}</strong>
        <small>
          {numero(dias.length)} con pedidos
        </small>
      </div>
    </div>
  );
}

/** El margen neto: la ganancia neta sobre las ventas. */
function margen(p: ProductoRentable): string {
  return p.ganancia_neta == null || p.ventas <= 0 ? '–' : porcentaje(p.ganancia_neta, p.ventas);
}

/** DIN-07 · La rentabilidad por producto de los pedidos creados en el periodo (con `ver_valores`). */
export function RentabilidadPorProducto({ rango }: { rango: Rango }) {
  const r = useRentabilidad(rango, Boolean(rango.desde && rango.hasta));
  const d = r.data;
  const monedas = new Set(d?.productos.map((p) => p.moneda));
  const varias = monedas.size > 1;
  const sinGanancia = d?.productos.reduce((n, p) => n + p.entregados_sin_ganancia, 0) ?? 0;
  const entregados = d?.productos.reduce((n, p) => n + p.entregados, 0) ?? 0;
  const exactas = d?.productos.reduce((n, p) => n + p.exactas, 0) ?? 0;
  const m = (p: ProductoRentable, valor: number | null | undefined) => (valor == null ? '–' : <Montos valores={[{ moneda: p.moneda, total: valor }]} />);
  return (
    <>
      {r.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(r.error)}
        </div>
      )}
      {r.isPending && <p className="cargando">Cargando…</p>}
      {d && d.productos.length === 0 && <p className="vacio">No hay pedidos en estas fechas.</p>}
      {d && d.productos.length > 0 && (
        <div className={r.isPlaceholderData ? 'recargando' : undefined}>
          <p className="pequeno">
            De los pedidos creados en el periodo. Ventas, costo y fletes son de los entregados; las devoluciones cobradas, los fletes de los
            devueltos; la ganancia neta, la de los entregados menos esas devoluciones (lo que sigue en curso todavía no deja nada). Un pedido
            con varios productos se reparte entre ellos según su costo. La ganancia es la exacta de Dropi en {numero(exactas)} de{' '}
            {numero(entregados)} entregados; en los demás, la estimada.
            {sinGanancia > 0 && ` ${numero(sinGanancia)} ${sinGanancia === 1 ? 'entregado no tiene' : 'entregados no tienen'} costo y no cuentan en la ganancia.`}
          </p>
          <Desplazable etiqueta="Rentabilidad por producto" clase="tarjeta">
            <table className="tabla">
              <caption className="oculto">Rentabilidad por producto</caption>
              <thead>
                <tr>
                  <th scope="col">Producto</th>
                  <th scope="col" className="numero">
                    Pedidos
                  </th>
                  <th scope="col" className="numero">
                    Entregados
                  </th>
                  <th scope="col" className="numero">
                    Devueltos
                  </th>
                  <th scope="col" className="numero">
                    En curso
                  </th>
                  <th scope="col" className="numero">
                    Ventas
                  </th>
                  <th scope="col" className="numero">
                    Costo
                  </th>
                  <th scope="col" className="numero">
                    Fletes
                  </th>
                  <th scope="col" className="numero">
                    Devoluciones cobradas
                  </th>
                  <th scope="col" className="numero">
                    Ganancia neta
                  </th>
                  <th scope="col" className="numero">
                    Margen
                  </th>
                </tr>
              </thead>
              <tbody>
                {d.productos.map((p) => (
                  <tr key={`${p.moneda}|${p.producto_id_externo ?? p.nombre}`}>
                    <th scope="row">
                      {p.nombre}
                      {varias && <div className="pequeno">{p.moneda}</div>}
                    </th>
                    <td className="numero">{numero(p.pedidos)}</td>
                    <td className="numero">
                      {numero(p.entregados)}
                      <div className="pequeno">{porcentaje(p.entregados, p.confirmados)}</div>
                    </td>
                    <td className="numero">
                      {numero(p.devueltos)}
                      <div className="pequeno">{porcentaje(p.devueltos, p.confirmados)}</div>
                    </td>
                    <td className="numero">{numero(p.en_curso)}</td>
                    <td className="numero sin-salto">{m(p, p.ventas)}</td>
                    <td className="numero sin-salto">{m(p, p.costo)}</td>
                    <td className="numero sin-salto">{m(p, p.fletes)}</td>
                    <td className="numero sin-salto">{m(p, p.devoluciones_cobradas)}</td>
                    <td className={`numero sin-salto${p.ganancia_neta != null && p.ganancia_neta < 0 ? ' texto-mal' : ''}`}>
                      {m(p, p.ganancia_neta)}
                    </td>
                    <td className="numero">{margen(p)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Desplazable>
          {d.otros_productos > 0 && (
            <p className="pequeno">
              Los 100 productos con más pedidos; {numero(d.otros_productos)} más tienen menos.
            </p>
          )}
        </div>
      )}
    </>
  );
}
