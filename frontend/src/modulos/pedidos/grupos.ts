import type { GrupoEstado } from './consultas';

/** Los grupos de estados en el orden del recorrido de un pedido, con su texto. */
export const GRUPOS: { clave: GrupoEstado; texto: string }[] = [
  { clave: 'pendiente_confirmacion', texto: 'Pendiente de confirmar' },
  { clave: 'por_despachar', texto: 'Por despachar' },
  { clave: 'en_camino', texto: 'En camino' },
  { clave: 'en_oficina', texto: 'En oficina' },
  { clave: 'novedad', texto: 'Novedad' },
  { clave: 'entregado', texto: 'Entregado' },
  { clave: 'devolucion', texto: 'Devolución' },
  { clave: 'cancelado', texto: 'Cancelado' },
  { clave: 'indemnizado_perdido', texto: 'Indemnizado o perdido' },
  { clave: 'sin_estado', texto: 'Sin clasificar' },
];

export function textoDeGrupo(grupo: GrupoEstado | null | undefined): string {
  return GRUPOS.find((g) => g.clave === grupo)?.texto ?? '—';
}

/** La insignia de un grupo: verde lo que terminó bien, roja lo que salió mal, ámbar lo que pide atención. */
export function claseDeGrupo(grupo: GrupoEstado): string {
  switch (grupo) {
    case 'entregado':
      return 'insignia bien';
    case 'cancelado':
    case 'devolucion':
    case 'indemnizado_perdido':
      return 'insignia mal';
    case 'novedad':
    case 'sin_estado':
    case 'pendiente_confirmacion':
      return 'insignia alerta';
    default:
      return 'insignia';
  }
}
