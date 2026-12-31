import { Link } from 'react-router';

import { dia } from '@compartido/formato/fecha';
import { useEmpresa } from '@modulos/cascaron';

import type { NivelDeLogistica } from '../consultas';

const lista = new Intl.ListFormat('es', { type: 'conjunction' });

/** Desde cuándo están completos los pedidos de esas tiendas: «los de Tienda están completos desde el 1 nov 2026». */
function desdeCuando(tiendas: NivelDeLogistica['incompletas']): string {
  return lista.format(tiendas.map((t) => `los de ${t.nombre} están completos desde el ${dia(t.completa_desde)}`));
}

/** LOG-05 · El aviso de que al periodo o al mes comparado le faltan pedidos (no se trajeron de Dropi): sin él, la
 * comparación parece un crecimiento que no hubo. No sale si están todos. */
export function PedidosQueFaltan({ nivel }: { nivel: NivelDeLogistica }) {
  const { esAdministrador } = useEmpresa();
  const { incompletas, incompletas_antes: antes } = nivel;
  if (incompletas.length === 0 && antes.length === 0) return null;
  return (
    <div className="aviso" role="status">
      {antes.length > 0 && (
        <p>
          <strong>La comparación no es confiable:</strong> faltan pedidos del {dia(nivel.comparado_desde)} al {dia(nivel.comparado_hasta)};{' '}
          {desdeCuando(antes)}.
        </p>
      )}
      {incompletas.length > 0 && (
        <p>
          Faltan pedidos del periodo elegido ({dia(nivel.desde)} al {dia(nivel.hasta)}); {desdeCuando(incompletas)}.
        </p>
      )}
      {esAdministrador && (
        <p>
          Para traer los de antes (hasta 3 meses atrás), edita la cuenta en <Link to="/app/dropi">Dropi</Link> y cambia «Traer el historial desde».
        </p>
      )}
    </div>
  );
}
