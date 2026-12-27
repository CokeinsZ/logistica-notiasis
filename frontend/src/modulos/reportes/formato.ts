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

/** Un número con un decimal: «12,5». */
export function decimal(valor: number): string {
  return unDecimal.format(valor);
}

/** Un valor que ya es un porcentaje, con un decimal: «72,5%»; «—» sin dato. `+ 0` vuelve positivo el cero negativo. */
export function porcentajeDe(valor: number | null): string {
  return valor === null ? '—' : `${unDecimal.format(Math.round(valor * 10) / 10 + 0)}%`;
}
