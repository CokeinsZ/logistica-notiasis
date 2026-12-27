import { dia } from '@compartido/formato/fecha';
import { Desplazable } from '@compartido/ui';

import type { ConteoPorGrupo, DineroDelPeriodo, Reporte } from '../consultas';
import { valorDelGrupo } from '../DineroDelTablero';
import { numero, porcentaje } from '../formato';
import { Indicador } from '../Indicador';

type Grupo = Exclude<keyof ConteoPorGrupo, 'sin_estado'>;

/** Los grupos del reporte: los tres primeros, de los creados; los demás, de los confirmados (como el Excel). */
const GRUPOS: { grupo: Grupo; titulo: string; columna: string; base: 'total' | 'confirmados' }[] = [
  { grupo: 'total', titulo: 'Pedidos creados', columna: 'Creados', base: 'total' },
  { grupo: 'pendiente_confirmacion', titulo: 'Pendientes de confirmar', columna: 'Pendientes', base: 'total' },
  { grupo: 'cancelado', titulo: 'Cancelados', columna: 'Cancelados', base: 'total' },
  { grupo: 'confirmados', titulo: 'Confirmados', columna: 'Confirmados', base: 'total' },
  { grupo: 'por_despachar', titulo: 'Por despachar', columna: 'Por despachar', base: 'confirmados' },
  { grupo: 'en_camino', titulo: 'En camino', columna: 'En camino', base: 'confirmados' },
  { grupo: 'en_oficina', titulo: 'En oficina', columna: 'En oficina', base: 'confirmados' },
  { grupo: 'novedad', titulo: 'Con novedad', columna: 'Con novedad', base: 'confirmados' },
  { grupo: 'entregado', titulo: 'Entregados', columna: 'Entregados', base: 'confirmados' },
  { grupo: 'devolucion', titulo: 'Devoluciones', columna: 'Devueltos', base: 'confirmados' },
  { grupo: 'indemnizado_perdido', titulo: 'Indemnizado o perdido', columna: 'Perdidos', base: 'confirmados' },
];

/** Cuántos hay en cada grupo, su parte y, con `ver_valores`, su valor. */
export function PedidosPorGrupo({ total, dinero }: { total: ConteoPorGrupo; dinero: DineroDelPeriodo[] | undefined }) {
  return (
    <div className="indicadores" role="group" aria-label="Pedidos del periodo">
      {GRUPOS.map(({ grupo, titulo, base }) => (
        <Indicador
          key={grupo}
          titulo={titulo}
          valor={numero(total[grupo])}
          parte={grupo === 'total' ? undefined : porcentaje(total[grupo], total[base])}
          detalle={grupo === 'total' ? undefined : base === 'total' ? 'de los creados' : 'de los confirmados'}
          monto={valorDelGrupo(dinero, grupo)}
        />
      ))}
    </div>
  );
}

/** Los pedidos de cada día con pedidos, por grupo, y el total. */
export function PedidosPorDia({ dias, total }: { dias: Reporte['dias']; total: ConteoPorGrupo }) {
  const celdas = (g: ConteoPorGrupo) =>
    GRUPOS.map(({ grupo }) => (
      <td key={grupo} className="numero">
        {numero(g[grupo])}
      </td>
    ));
  return (
    <Desplazable etiqueta="Pedidos por día" clase="tarjeta">
      <table className="tabla">
        <caption className="oculto">Pedidos por día</caption>
        <thead>
          <tr>
            <th scope="col">Día</th>
            {GRUPOS.map(({ grupo, columna }) => (
              <th key={grupo} scope="col" className="numero">
                {columna}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {dias.map((d) => (
            <tr key={d.fecha}>
              <th scope="row" className="sin-salto">
                {dia(d.fecha)}
              </th>
              {celdas(d.grupos)}
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr className="total">
            <th scope="row">Total</th>
            {celdas(total)}
          </tr>
        </tfoot>
      </table>
    </Desplazable>
  );
}
