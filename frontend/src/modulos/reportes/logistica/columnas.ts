import { dinero } from '@compartido/formato/dinero';

import type { ColumnaDeLogistica, MedidasDeLogistica } from '../consultas';
import { decimal, numero, porcentajeDe } from '../formato';

/** Qué es el valor de una columna: pedidos, un porcentaje, días o dinero (en la unidad menor). */
export type TipoDeColumna = 'pedidos' | 'porcentaje' | 'dias' | 'dinero';

/** Una columna de la tabla de logística (LOG-01 a LOG-03, LOG-07, LOG-11), en el orden del Excel (LOG-09). */
export interface Columna {
  clave: ColumnaDeLogistica;
  titulo: string;
  tipo: TipoDeColumna;
  /** Se ve con `ver_valores`. */
  dinero: boolean;
  /** El ancho por omisión, en píxeles. */
  ancho: number;
  /** El valor en unas medidas; `total`: las de su nivel (para el % del total). */
  valor: (m: MedidasDeLogistica, total: MedidasDeLogistica) => number | null;
  /** LOG-02 · De un tiempo: en cuántos pedidos se midió y en cuántos se podía medir. */
  medidos?: (m: MedidasDeLogistica) => [number, number];
  /** LOG-03 · Se colorea como una efectividad (verde desde 80 %, luego 70 % y 60 %, rojo por debajo). */
  semaforo?: boolean;
  /** Para la comparación: subir es bueno (`true`), malo (`false`) o ninguna de las dos (sin dato). */
  mejorSiSube?: boolean;
}

const porcentajeDelTotal = (m: MedidasDeLogistica, total: MedidasDeLogistica) =>
  total.confirmados > 0 ? (m.confirmados * 100) / total.confirmados : null;

export const COLUMNAS: Columna[] = [
  { clave: 'confirmados', titulo: 'Confirmados', tipo: 'pedidos', dinero: false, ancho: 110, valor: (m) => m.confirmados, mejorSiSube: true },
  { clave: 'porcentaje_del_total', titulo: '% del total', tipo: 'porcentaje', dinero: false, ancho: 96, valor: porcentajeDelTotal },
  { clave: 'en_curso', titulo: 'En curso', tipo: 'pedidos', dinero: false, ancho: 96, valor: (m) => m.en_curso },
  { clave: 'entregados', titulo: 'Entregados', tipo: 'pedidos', dinero: false, ancho: 104, valor: (m) => m.entregados, mejorSiSube: true },
  { clave: 'devueltos', titulo: 'Devueltos', tipo: 'pedidos', dinero: false, ancho: 100, valor: (m) => m.devueltos, mejorSiSube: false },
  { clave: 'perdidos', titulo: 'Perdidos', tipo: 'pedidos', dinero: false, ancho: 92, valor: (m) => m.perdidos, mejorSiSube: false },
  {
    clave: 'efectividad',
    titulo: 'Efectividad',
    tipo: 'porcentaje',
    dinero: false,
    ancho: 108,
    valor: (m) => m.efectividad ?? null,
    semaforo: true,
    mejorSiSube: true,
  },
  {
    clave: 'efectividad_sobre_confirmados',
    titulo: 'Entregados de los confirmados',
    tipo: 'porcentaje',
    dinero: false,
    ancho: 128,
    valor: (m) => m.efectividad_sobre_confirmados ?? null,
    semaforo: true,
    mejorSiSube: true,
  },
  { clave: 'devolucion', titulo: '% de devolución', tipo: 'porcentaje', dinero: false, ancho: 112, valor: (m) => m.devolucion ?? null, mejorSiSube: false },
  {
    clave: 'dias_hasta_confirmar',
    titulo: 'Hasta confirmar',
    tipo: 'dias',
    dinero: false,
    ancho: 108,
    valor: (m) => m.dias_hasta_confirmar ?? null,
    medidos: (m) => [m.medidos_hasta_confirmar, m.confirmados],
    mejorSiSube: false,
  },
  {
    clave: 'dias_hasta_despachar',
    titulo: 'Hasta despachar',
    tipo: 'dias',
    dinero: false,
    ancho: 108,
    valor: (m) => m.dias_hasta_despachar ?? null,
    medidos: (m) => [m.medidos_hasta_despachar, m.confirmados],
    mejorSiSube: false,
  },
  {
    clave: 'dias_hasta_entregar',
    titulo: 'Hasta entregar',
    tipo: 'dias',
    dinero: false,
    ancho: 104,
    valor: (m) => m.dias_hasta_entregar ?? null,
    medidos: (m) => [m.medidos_hasta_entregar, m.entregados],
    mejorSiSube: false,
  },
  {
    clave: 'dias_hasta_devolver',
    titulo: 'Hasta devolver',
    tipo: 'dias',
    dinero: false,
    ancho: 104,
    valor: (m) => m.dias_hasta_devolver ?? null,
    medidos: (m) => [m.medidos_hasta_devolver, m.devueltos],
  },
  {
    clave: 'dias_en_curso',
    titulo: 'Días en curso',
    tipo: 'dias',
    dinero: false,
    ancho: 104,
    valor: (m) => m.dias_en_curso ?? null,
    medidos: (m) => [m.medidos_en_curso, m.en_curso],
    mejorSiSube: false,
  },
  { clave: 'flete_promedio', titulo: 'Flete promedio', tipo: 'dinero', dinero: true, ancho: 116, valor: (m) => m.flete_promedio ?? null },
  { clave: 'con_recaudo', titulo: 'Con recaudo', tipo: 'pedidos', dinero: true, ancho: 104, valor: (m) => m.con_recaudo ?? null },
  { clave: 'sin_recaudo', titulo: 'Sin recaudo', tipo: 'pedidos', dinero: true, ancho: 104, valor: (m) => m.sin_recaudo ?? null },
  { clave: 'ganancia_neta', titulo: 'Ganancia neta', tipo: 'dinero', dinero: true, ancho: 128, valor: (m) => m.ganancia_neta ?? null, mejorSiSube: true },
];

/** Las que no se ven hasta que la persona las muestra. */
export const OCULTAS_POR_OMISION: ColumnaDeLogistica[] = ['perdidos', 'dias_hasta_devolver', 'dias_en_curso', 'con_recaudo', 'sin_recaudo'];

/** Los días: «5 h» si es menos de uno, «2,5 d» si no; «—» sin dato. */
export function textoDeDias(dias: number | null): string {
  if (dias === null) return '—';
  if (dias < 1) return `${Math.round(dias * 24)} h`;
  return `${decimal(dias)} d`;
}

/** LOG-02 · En cuántos pedidos se midió un tiempo, si son menos del 90 % de los que se podían medir: «en 83 de 2.971». Con
 * casi todos no hace falta decirlo; sin ninguno, el valor ya es «—». */
export function enCuantos([medidos, de]: [number, number]): string | null {
  return medidos > 0 && medidos < de * 0.9 ? `en ${numero(medidos)} de ${numero(de)}` : null;
}

/** El valor como se lee. */
export function texto(tipo: TipoDeColumna, valor: number | null, moneda: string): string {
  if (valor === null) return '—';
  switch (tipo) {
    case 'pedidos':
      return numero(valor);
    case 'porcentaje':
      return porcentajeDe(valor);
    case 'dias':
      return textoDeDias(valor);
    case 'dinero':
      return dinero(valor + 0, moneda);
  }
}

/** LOG-03 · El color de una efectividad. */
export function semaforo(valor: number | null): string | undefined {
  if (valor === null) return undefined;
  if (valor >= 80) return 'semaforo-verde';
  if (valor >= 70) return 'semaforo-amarillo';
  if (valor >= 60) return 'semaforo-naranja';
  return 'semaforo-rojo';
}

/** LOG-05 · La diferencia con el mes comparado: en % para cantidades y dinero, en puntos para porcentajes y en días para
 * los tiempos, con su flecha y si es buena o mala. */
export interface Diferencia {
  texto: string;
  flecha: '↑' | '↓' | '=';
  tono?: 'bien' | 'mal';
}

export function diferencia(columna: Columna, ahora: number | null, antes: number | null): Diferencia | null {
  if (ahora === null || antes === null) return null;
  const cambio = ahora - antes;
  const flecha = cambio > 0 ? '↑' : cambio < 0 ? '↓' : '=';
  const tono = cambio === 0 || columna.mejorSiSube === undefined ? undefined : cambio > 0 === columna.mejorSiSube ? 'bien' : 'mal';
  const signo = cambio > 0 ? '+' : '';
  let textoDeCambio: string;
  switch (columna.tipo) {
    case 'porcentaje':
      textoDeCambio = `${signo}${decimal(Math.round(cambio * 10) / 10 + 0)} pts`;
      break;
    case 'dias':
      textoDeCambio = `${signo}${decimal(Math.round(cambio * 10) / 10 + 0)} d`;
      break;
    default:
      textoDeCambio = antes === 0 ? (ahora === 0 ? '0%' : 'nuevo') : `${signo}${decimal(Math.round((cambio * 1000) / Math.abs(antes)) / 10 + 0)}%`;
  }
  return { texto: textoDeCambio, flecha, tono };
}
