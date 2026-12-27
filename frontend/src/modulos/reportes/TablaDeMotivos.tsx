import { Desplazable } from '@compartido/ui';

import type { MotivoContado } from './consultas';
import { numero, porcentaje } from './formato';
import { Montos } from './Montos';

/** REP-07 y CAJ-05 · Los cancelados por motivo, con su parte del total y, si se ve (`conValor`), su valor. */
export function TablaDeMotivos({ titulo, motivos, total, conValor }: { titulo: string; motivos: MotivoContado[]; total: number; conValor: boolean }) {
  return (
    <Desplazable etiqueta="Motivos de cancelación" clase="tarjeta">
      <table className="tabla">
        <caption className="oculto">{titulo}</caption>
        <thead>
          <tr>
            <th scope="col">Motivo</th>
            <th scope="col" className="numero">
              Pedidos
            </th>
            <th scope="col" className="numero">
              % de los cancelados
            </th>
            {conValor && (
              <th scope="col" className="numero">
                Valor
              </th>
            )}
          </tr>
        </thead>
        <tbody>
          {motivos.map((x) => (
            <tr key={x.motivo ?? ''}>
              <th scope="row">{x.motivo ?? 'Sin motivo'}</th>
              <td className="numero">{numero(x.pedidos)}</td>
              <td className="numero">{porcentaje(x.pedidos, total)}</td>
              {conValor && (
                <td className="numero sin-salto">
                  <Montos valores={x.valores ?? []} />
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </Desplazable>
  );
}
