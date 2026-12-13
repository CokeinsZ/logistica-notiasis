import { marcaDe } from '@modulos/clientes';
import { textoDeGrupo, type GrupoEstado } from '@modulos/pedidos';

import type { AlertasDelPedido } from './consultas';

/** Cuántos de los otros pedidos activos se nombran. */
const OTROS_A_LA_VISTA = 3;

const cuantos = (n: number, uno: string, varios: string) => `${n} ${n === 1 ? uno : varios}`;

/** GES-14 · Las alertas de un pedido: las marcas de su cliente (CLI-04, salen siempre) y las que el administrador
 * encendió en Ajustes (dirección incompleta, otro pedido activo, historial del cliente y cantidad inusual). */
export function Alertas({ alertas }: { alertas: AlertasDelPedido }) {
  const lineas: { clave: string; texto: string; clase: string }[] = alertas.marcas.map((m) => {
    const marca = marcaDe(m.tipo);
    return { clave: `marca-${m.tipo}`, texto: `${marca.icono} ${marca.texto}: ${m.motivo}`, clase: marca.clase };
  });
  const otros = alertas.otros_pedidos;
  if (otros.length > 0) {
    const nombrados = otros
      .slice(0, OTROS_A_LA_VISTA)
      .map((p) => `#${p.id_externo} (${textoDeGrupo(p.grupo as GrupoEstado)})`)
      .join(', ');
    const resto = otros.length > OTROS_A_LA_VISTA ? ` y ${otros.length - OTROS_A_LA_VISTA} más` : '';
    const encabezado = otros.length === 1 ? 'El cliente tiene otro pedido activo' : `El cliente tiene ${otros.length} pedidos activos más`;
    lineas.push({ clave: 'otros', texto: `⚠ ${encabezado}: ${nombrados}${resto}`, clase: 'alerta' });
  }
  if (alertas.historial) {
    const h = alertas.historial;
    const partes = [
      h.devoluciones > 0 && cuantos(h.devoluciones, 'devolución', 'devoluciones'),
      h.cancelados > 0 && cuantos(h.cancelados, 'cancelado', 'cancelados'),
    ]
      .filter(Boolean)
      .join(' y ');
    const donde = h.pedidos === 1 ? 'en otro pedido' : `en otros ${h.pedidos} pedidos`;
    lineas.push({ clave: 'historial', texto: `⚠ El cliente tiene ${partes} ${donde}`, clase: 'alerta' });
  }
  if (alertas.direccion_incompleta) {
    lineas.push({ clave: 'direccion', texto: '⚠ La dirección parece incompleta: confírmala con el cliente', clase: 'alerta' });
  }
  if (alertas.unidades != null) {
    lineas.push({ clave: 'unidades', texto: `⚠ Pide ${alertas.unidades} unidades: más de lo usual`, clase: 'alerta' });
  }
  if (lineas.length === 0) return null;
  return (
    <ul className="alertas" aria-label="Alertas del pedido">
      {lineas.map((l) => (
        <li key={l.clave} className={`aviso ${l.clase}`}>
          {l.texto}
        </li>
      ))}
    </ul>
  );
}
