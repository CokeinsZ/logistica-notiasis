import type { components } from '@compartido/api/esquema';

export type MarcaDelCliente = components['schemas']['MarcaDelClienteRespuesta'];
export type TipoDeMarca = 'requiere_anticipo' | 'no_despachar' | 'fraude' | 'preferente';

/** CLI-04 · Las marcas que se le ponen a un cliente, en el orden en que se muestran. `clase`: el color (`mal` para las
 * que piden no despachar, `bien` para la de preferente). */
export const MARCAS: { tipo: TipoDeMarca; texto: string; icono: string; clase: 'alerta' | 'mal' | 'bien'; ejemplo: string }[] = [
  { tipo: 'requiere_anticipo', texto: 'Requiere anticipo', icono: '💵', clase: 'alerta', ejemplo: 'Devolvió un pedido: pedirle el anticipo antes de confirmar' },
  { tipo: 'no_despachar', texto: 'No despachar', icono: '⛔', clase: 'mal', ejemplo: 'Ya devolvió tres pedidos' },
  { tipo: 'fraude', texto: 'Fraude', icono: '🚩', clase: 'mal', ejemplo: 'Pide con otros nombres y no recibe' },
  { tipo: 'preferente', texto: 'Cliente preferente', icono: '⭐', clase: 'bien', ejemplo: 'Siempre recibe y vuelve a comprar' },
];

export function marcaDe(tipo: string) {
  return MARCAS.find((m) => m.tipo === tipo) ?? { tipo, texto: tipo, icono: '⚠', clase: 'alerta' as const, ejemplo: '' };
}
