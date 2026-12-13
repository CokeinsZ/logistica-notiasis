import { cuando, diaSinAno } from '@compartido/formato/fecha';

import type { ColorRuta, EstadoGestion, Filtro, Gestion, GestionSeguimiento, Proceso, SeguimientoDelPedido, Turno } from './consultas';

/** Los resultados de una gestión (las claves de la API), como los ve la persona: los de confirmación y los del
 * seguimiento de novedades y oficina. */
export const RESULTADOS: Record<string, string> = {
  aviso_1: 'Aviso 1',
  aviso_2: 'Aviso 2',
  programado: 'Programado',
  confirmado: 'Confirmado',
  cancelado: 'Cancelado',
  contactado: 'Contactado',
  sin_respuesta: 'Sin respuesta',
  solucionado: 'Solucionado',
  devolucion_pedida: 'Devolución pedida',
};

export function textoDeResultado(resultado: string): string {
  return RESULTADOS[resultado] ?? resultado;
}

/** La ruta del día, del más viejo al más nuevo (el semáforo del sistema anterior). */
export const RUTA: { color: ColorRuta; titulo: string; explicacion: string }[] = [
  { color: 'dia_3', titulo: 'Día 3 o más', explicacion: 'Creados antier o antes: hoy se define, confirmar o cancelar' },
  { color: 'dia_2', titulo: 'Día 2', explicacion: 'Creados ayer' },
  { color: 'dia_1', titulo: 'Día 1', explicacion: 'Creados hoy' },
];

export function tituloDeColor(color: string): string {
  return RUTA.find((r) => r.color === color)?.titulo ?? color;
}

export const FILTROS: { clave: Filtro; texto: string }[] = [
  { clave: 'todos', texto: 'Todos' },
  { clave: 'sin_gestion', texto: 'Sin gestión' },
  { clave: 'aviso_1', texto: 'Aviso 1' },
  { clave: 'aviso_2', texto: 'Aviso 2' },
  { clave: 'esperando_anticipo', texto: 'Esperando anticipo' },
  { clave: 'programados', texto: 'Programados' },
];

export const MEDIOS: { clave: string; texto: string }[] = [
  { clave: 'nequi', texto: 'Nequi' },
  { clave: 'daviplata', texto: 'Daviplata' },
  { clave: 'bancolombia', texto: 'Bancolombia' },
  { clave: 'transferencia', texto: 'Otra transferencia' },
  { clave: 'efectivo', texto: 'Efectivo' },
  { clave: 'otro', texto: 'Otro' },
];

export function textoDeMedio(medio: string): string {
  return MEDIOS.find((m) => m.clave === medio)?.texto ?? medio;
}

/** «Día 1», «Día 2», «Día 5»: cuántos días lleva el pedido (contando el de hoy). */
export function diasTexto(dias: number): string {
  return `Día ${dias + 1}`;
}

/** Lo que dice una gestión en una línea: «Aviso 1 · hoy, 10:42 · Dalia · “no contestó”» o «Cancelado (Ya no lo
 * quiere) · hoy, 10:42 · Dalia». */
export function resumenDeGestion(g: Gestion, hoy: string): string {
  const motivo = g.motivo ? ` (${g.motivo})` : '';
  const programado = g.programada_para ? ` para el ${diaSinAno(g.programada_para)}` : '';
  const nota = g.nota ? ` · “${g.nota}”` : '';
  return `${textoDeResultado(g.resultado)}${motivo}${programado} · ${cuando(g.fecha, g.hora, hoy)} · ${g.usuario}${nota}`;
}

/** Las insignias de un pendiente: sin gestión, el aviso en que va, el anticipo, el programado. */
export function insignias(estado: EstadoGestion, hoy: string): { texto: string; clase: string }[] {
  const lista: { texto: string; clase: string }[] = [];
  if (estado.gestiones === 0) lista.push({ texto: '⚠ Sin gestión', clase: 'insignia alerta' });
  else if (estado.aviso > 0 && !estado.marca) lista.push({ texto: `🔔 Lleva aviso ${estado.aviso}`, clase: 'insignia' });
  if (estado.esperando_anticipo && !estado.marca) lista.push({ texto: '💵 Esperando anticipo', clase: 'insignia' });
  if (estado.programada_para && !estado.marca) {
    const texto =
      estado.programada_para === hoy
        ? '📅 Programado hoy'
        : estado.programada_para > hoy
          ? `📅 Programado ${diaSinAno(estado.programada_para)}`
          : `📅 Programado era ${diaSinAno(estado.programada_para)}`;
    lista.push({ texto, clase: 'insignia alerta' });
  }
  if (estado.hecha_hoy && !estado.marca) lista.push({ texto: '✓ Trabajado hoy', clase: 'insignia bien' });
  return lista;
}

/** GES-18 y GES-19 · Los procesos del seguimiento, en el orden de las pestañas. */
export const PROCESOS: { clave: Proceso; titulo: string; en: string }[] = [
  { clave: 'novedad', titulo: 'Novedades', en: 'en novedad' },
  { clave: 'oficina', titulo: 'En oficina', en: 'en oficina' },
];

/** Los textos de un proceso. */
export function deProceso(clave: Proceso): { clave: Proceso; titulo: string; en: string } {
  return PROCESOS.find((p) => p.clave === clave) ?? { clave, titulo: clave, en: clave };
}

export function tituloDeProceso(proceso: string): string {
  return PROCESOS.find((p) => p.clave === proceso)?.titulo ?? proceso;
}

/** Lo que se puede registrar en cada proceso, en el orden de las opciones. */
export const RESULTADOS_DEL_PROCESO: Record<Proceso, string[]> = {
  novedad: ['contactado', 'sin_respuesta', 'programado', 'solucionado', 'devolucion_pedida'],
  oficina: ['aviso_1', 'aviso_2', 'contactado', 'sin_respuesta', 'devolucion_pedida'],
};

/** Los resultados que se hacen además a mano en dropi.co (el token es de solo lectura). */
export const SE_HACEN_EN_DROPI = new Set(['solucionado', 'devolucion_pedida']);

/** Los turnos del seguimiento, en el orden de la lista. */
export const TURNOS: { clave: Turno; titulo: string; explicacion: string }[] = [
  { clave: 'por_seguir', titulo: 'Por seguir hoy', explicacion: 'Nadie los ha seguido hoy: primero los que llevan más días' },
  { clave: 'seguido_hoy', titulo: 'Seguidos hoy', explicacion: 'Ya tienen una gestión de hoy' },
  { clave: 'programado', titulo: 'Programados', explicacion: 'El cliente pidió otro día' },
  { clave: 'cerrado', titulo: 'Esperando a Dropi', explicacion: 'Solucionados o con devolución pedida: salen cuando Dropi los cambie' },
];

/** Una gestión de seguimiento en una línea: «Contactado · hoy, 10:42 · Dalia · “dio otra dirección”». */
export function resumenDeSeguimiento(g: GestionSeguimiento, hoy: string): string {
  const programado = g.programada_para ? ` para el ${diaSinAno(g.programada_para)}` : '';
  const nota = g.nota ? ` · “${g.nota}”` : '';
  return `${textoDeResultado(g.resultado)}${programado} · ${cuando(g.fecha, g.hora, hoy)} · ${g.usuario}${nota}`;
}

/** Las insignias de un pedido en seguimiento: sin gestión desde que entró, el aviso de oficina, el programado, si se
 * siguió hoy o si espera a Dropi. */
export function insigniasDeSeguimiento(s: SeguimientoDelPedido, hoy: string): { texto: string; clase: string }[] {
  const e = s.estado;
  const lista: { texto: string; clase: string }[] = [];
  if (e.cerrado) {
    lista.push({ texto: `⏳ ${textoDeResultado(e.ultima?.resultado ?? '')}: espera a Dropi`, clase: 'insignia' });
    return lista;
  }
  if (e.gestiones === 0) lista.push({ texto: '⚠ Sin gestión', clase: 'insignia alerta' });
  if (e.aviso > 0) lista.push({ texto: `🔔 Lleva aviso ${e.aviso}`, clase: 'insignia' });
  if (e.programada_para) {
    const texto =
      e.programada_para === hoy
        ? '📅 Programado hoy'
        : e.programada_para > hoy
          ? `📅 Programado ${diaSinAno(e.programada_para)}`
          : `📅 Programado era ${diaSinAno(e.programada_para)}`;
    lista.push({ texto, clase: e.programada_para > hoy ? 'insignia' : 'insignia alerta' });
  }
  if (e.hecha_hoy) lista.push({ texto: '✓ Seguido hoy', clase: 'insignia bien' });
  return lista;
}
