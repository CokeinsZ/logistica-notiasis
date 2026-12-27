/**
 * CAJ-04 · El simulador de utilidad de un producto (fase 14): con lo que se facturó, lo que se gastó y el % de
 * devolución que se espera, cuánto dejarían sus pedidos confirmados. La misma cuenta de la proyección del reporte
 * (`dominio/proyeccion.rs`): de lo que sigue en curso se devuelve lo que falta para llegar al % esperado.
 *
 * Sin dependencias. Los montos van en la unidad menor de la moneda.
 */

/** Lo que se sabe de los pedidos confirmados del producto. */
export interface PedidosDelProducto {
  confirmados: number;
  devueltos: number;
  en_curso: number;
  valor: number;
  ganancia_de_entregados: number;
  devoluciones_cobradas: number;
  ganancia_en_curso: number;
  fletes_en_curso: number;
}

/** Lo que escribe la persona. `devolucion`, en % de los confirmados. */
export interface Supuestos {
  facturacion: number;
  administrativos: number;
  publicidad: number;
  devolucion: number;
}

export interface Simulacion {
  /** El valor confirmado sobre lo facturado, en %. `null` sin facturación. */
  confirmacion: number | null;
  /** Cuántos de los que siguen en curso se devolverían. */
  porDevolver: number;
  ganancia: number;
  devoluciones: number;
  costos: number;
  utilidad: number;
  /** La utilidad sobre los costos, en %. `null` sin costos. */
  sobreLaInversion: number | null;
}

export function simular(p: PedidosDelProducto, s: Supuestos): Simulacion {
  const faltan = (s.devolucion / 100) * p.confirmados - p.devueltos;
  const parte = p.en_curso > 0 ? Math.min(Math.max(faltan / p.en_curso, 0), 1) : 0;
  const ganancia = p.ganancia_de_entregados + p.ganancia_en_curso * (1 - parte);
  const devoluciones = p.devoluciones_cobradas + p.fletes_en_curso * parte;
  const costos = s.administrativos + s.publicidad;
  const utilidad = ganancia - devoluciones - costos;
  return {
    confirmacion: s.facturacion > 0 ? (p.valor * 100) / s.facturacion : null,
    porDevolver: p.en_curso * parte,
    ganancia,
    devoluciones,
    costos,
    utilidad,
    sobreLaInversion: costos > 0 ? (utilidad * 100) / costos : null,
  };
}
