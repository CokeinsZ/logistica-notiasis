import { dinero } from '@compartido/formato/dinero';

import type { DineroDelReporte } from '../consultas';
import { numero, porcentaje, porcentajeDe } from '../formato';
import { Indicador, tonoDe } from '../Indicador';
import { meses } from '../rangos';

const pedidos = (n: number) => `${numero(n)} ${n === 1 ? 'pedido' : 'pedidos'}`;

/** «diciembre de 2026»: el mes de los costos que faltan. */
const nombreDelMes = (mes: string) => (meses(`${mes}-01`)[0]?.texto ?? mes).toLowerCase();

/** CAJ-02 y CAJ-03 · En una moneda: lo que se espera de lo que no ha terminado y el resumen de caja. */
export function ProyeccionYCaja({ d, varias }: { d: DineroDelReporte; varias: boolean }) {
  const { caja, proyeccion: p, moneda } = d;
  const m = (valor: number) => dinero(valor + 0, moneda);
  const en = varias ? ` en ${moneda}` : '';
  const delCreado = (costo: number) => `${porcentaje(costo, d.periodo.valor.total)} del valor creado`;
  const sobre = (valor: number | null | undefined) => (valor == null ? 'sin costos escritos' : `${porcentajeDe(valor)} sobre la inversión`);
  return (
    <>
      <h3 className="parte">Proyección{en}</h3>
      <p className="pequeno">
        Con el {porcentajeDe(d.esperado.confirmacion ?? null)} de los pendientes confirmado y el {porcentajeDe(d.esperado.devolucion ?? null)} de los
        confirmados devuelto. Hasta ahora van {porcentajeDe(d.real.confirmacion ?? null)} y {porcentajeDe(d.real.devolucion ?? null)}.
      </p>
      {p ? (
        <div className="indicadores" role="group" aria-label={`Proyección${en}`}>
          <Indicador titulo="Se confirmarían" valor={numero(p.confirmaciones.pedidos)} detalle={`${m(p.confirmaciones.valor)} de los pendientes`} />
          <Indicador titulo="Se entregarían" valor={numero(p.entregas.pedidos)} detalle={`${m(p.entregas.valor)}, además de los entregados`} />
          <Indicador titulo="Se devolverían" valor={numero(p.devoluciones.pedidos)} detalle={`${m(p.devoluciones.valor)}, además de los devueltos`} />
          <Indicador titulo="Ganancia de esas entregas" valor={m(p.ganancia)} />
          <Indicador titulo="Fletes de esas devoluciones" valor={m(p.fletes)} />
          <Indicador
            titulo="Utilidad por recibir"
            valor={m(p.utilidad)}
            tono={tonoDe(p.utilidad)}
            detalle={p.sin_ganancia > 0 ? `sin ${pedidos(p.sin_ganancia)} que no tienen costo` : 'ganancia − fletes'}
          />
        </div>
      ) : (
        <p className="vacio">Todavía no hay de dónde sacar los dos porcentajes: escríbelos arriba.</p>
      )}

      <h3 className="parte">Resumen de caja{en}</h3>
      {d.meses_sin_costos.length > 0 && (
        <p className="aviso">Faltan los costos de alguna tienda en {d.meses_sin_costos.map(nombreDelMes).join(', ')}: la utilidad sale más alta de lo que es.</p>
      )}
      <div className="indicadores" role="group" aria-label={`Resumen de caja${en}`}>
        <Indicador
          titulo="Ingreso"
          valor={m(caja.ingreso)}
          detalle={caja.entregados_sin_ganancia > 0 ? `sin ${pedidos(caja.entregados_sin_ganancia)} que no tienen costo` : 'la ganancia de lo entregado'}
        />
        <Indicador titulo="Devoluciones cobradas" valor={m(caja.devoluciones_cobradas)} detalle="los fletes de lo devuelto" />
        <Indicador titulo="Costos administrativos" valor={m(caja.administrativos)} detalle={delCreado(caja.administrativos)} />
        <Indicador titulo="Costos de publicidad" valor={m(caja.publicidad)} detalle={delCreado(caja.publicidad)} />
        <Indicador
          titulo="Utilidad recibida"
          valor={m(caja.utilidad_recibida)}
          tono={tonoDe(caja.utilidad_recibida)}
          detalle={sobre(caja.recibida_sobre_la_inversion)}
        />
        <Indicador
          titulo="Utilidad proyectada"
          valor={caja.utilidad_proyectada == null ? '—' : m(caja.utilidad_proyectada)}
          tono={tonoDe(caja.utilidad_proyectada ?? null)}
          detalle={caja.utilidad_proyectada == null ? 'sin proyección' : sobre(caja.proyectada_sobre_la_inversion)}
        />
      </div>
    </>
  );
}
