const entero = new Intl.NumberFormat('es-CO');
const unDecimal = new Intl.NumberFormat('es-CO', { maximumFractionDigits: 1 });

/** «1.234». */
export function numero(valor: number): string {
  return entero.format(valor);
}

/** La parte del total con un decimal, como el sistema anterior: «34,5%»; «–» sin total. */
export function porcentaje(parte: number, total: number): string {
  if (total <= 0) return '–';
  return `${unDecimal.format(Math.round((parte * 1000) / total) / 10)}%`;
}

/** Días con un decimal: «2,5». */
export function dias(valor: number): string {
  return unDecimal.format(valor);
}
