import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { Desplazable, Dialogo } from '@compartido/ui';

import { useProductoDeLogistica } from '../consultas';
import { numero, porcentaje, porcentajeDe } from '../formato';
import { Indicador } from '../Indicador';
import type { Rango } from '../rangos';
import { enCuantos, semaforo, textoDeDias } from './columnas';
import { SimuladorDeProducto } from './SimuladorDeProducto';

/** LOG-08 · El detalle de un producto: su proveedor, cómo terminaron sus pedidos confirmados, su dinero (con
 * `ver_valores`), el recaudo, los días hasta entregar, cómo le fue con cada transportadora y el simulador de utilidad (CAJ-04). */
export function DetalleDeProducto({
  rango,
  moneda,
  clave,
  nombre,
  alCerrar,
}: {
  rango: Rango;
  moneda: string | undefined;
  clave: string;
  nombre: string;
  alCerrar: () => void;
}) {
  const consulta = useProductoDeLogistica(rango, moneda, clave);
  const d = consulta.data;
  const t = d?.total;
  const medidos = t && enCuantos([t.medidos_hasta_entregar, t.entregados]);
  const monto = (v: number | null | undefined) => (v == null || !moneda ? '—' : dinero(v + 0, moneda));
  return (
    <Dialogo titulo={nombre} alCerrar={alCerrar} ancho>
      {consulta.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(consulta.error)}
        </div>
      )}
      {!d && !consulta.error && <p className="cargando">Cargando…</p>}
      {d && t && (
        <>
          <p className="pequeno">{d.proveedor ? `Proveedor: ${d.proveedor}` : 'Sin proveedor en el catálogo.'}</p>
          <div className="indicadores" role="group" aria-label={`Resultados de ${nombre}`}>
            <Indicador titulo="Confirmados" valor={numero(t.confirmados)} />
            <Indicador titulo="Entregados" valor={numero(t.entregados)} parte={porcentaje(t.entregados, t.confirmados)} tono="bien" />
            <Indicador titulo="En curso" valor={numero(t.en_curso)} parte={porcentaje(t.en_curso, t.confirmados)} />
            <Indicador titulo="Devueltos" valor={numero(t.devueltos)} parte={porcentaje(t.devueltos, t.confirmados)} tono={t.devueltos ? 'mal' : undefined} />
            <Indicador titulo="Efectividad" valor={porcentajeDe(t.efectividad ?? null)} detalle="entregados de los que terminaron" />
            <Indicador titulo="Días hasta entregar" valor={textoDeDias(t.dias_hasta_entregar ?? null)} detalle={`desde que salió${medidos ? `, ${medidos}` : ''}`} />
            {d.valores && (
              <>
                <Indicador titulo="Ganancias" valor={monto(t.ganancia_de_entregados)} detalle="de los entregados" />
                <Indicador titulo="Devoluciones cobradas" valor={monto(t.devoluciones_cobradas)} detalle="los fletes de los devueltos" />
                <Indicador titulo="Ganancia neta" valor={monto(t.ganancia_neta)} />
                <Indicador
                  titulo="Con recaudo"
                  valor={numero(t.con_recaudo ?? 0)}
                  detalle={`${numero(t.sin_recaudo ?? 0)} sin recaudo`}
                />
              </>
            )}
          </div>
          <Desplazable etiqueta={`${nombre} por transportadora`} clase="tarjeta">
            <table className="tabla">
              <caption className="oculto">{nombre} por transportadora</caption>
              <thead>
                <tr>
                  <th scope="col">Transportadora</th>
                  <th scope="col" className="numero">
                    Confirmados
                  </th>
                  <th scope="col" className="numero">
                    Entregados
                  </th>
                  <th scope="col" className="numero">
                    Devueltos
                  </th>
                  <th scope="col" className="numero">
                    Efectividad
                  </th>
                  <th scope="col" className="numero">
                    Hasta entregar
                  </th>
                </tr>
              </thead>
              <tbody>
                {d.por_transportadora.map((f) => (
                  <tr key={f.clave}>
                    <th scope="row">{f.nombre}</th>
                    <td className="numero">{numero(f.medidas.confirmados)}</td>
                    <td className="numero">{numero(f.medidas.entregados)}</td>
                    <td className="numero">{numero(f.medidas.devueltos)}</td>
                    <td className={`numero ${semaforo(f.medidas.efectividad ?? null) ?? ''}`}>{porcentajeDe(f.medidas.efectividad ?? null)}</td>
                    <td className="numero">{textoDeDias(f.medidas.dias_hasta_entregar ?? null)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Desplazable>
          {d.valores && moneda && <SimuladorDeProducto total={t} moneda={moneda} />}
          <div className="acciones">
            <button type="button" className="boton" onClick={alCerrar}>
              Cerrar
            </button>
          </div>
        </>
      )}
    </Dialogo>
  );
}
