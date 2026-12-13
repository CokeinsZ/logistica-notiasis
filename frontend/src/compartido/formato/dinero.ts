const formato = new Intl.NumberFormat('es-CO', { style: 'currency', currency: 'COP', maximumFractionDigits: 0 });

/** Pesos sin decimales, como en Dropi: «$ 59.900». */
export function pesos(valor: number): string {
  return formato.format(valor);
}

/** Un monto en la unidad menor de su moneda, como lo guarda la plataforma (los pesos de Dropi no tienen
 * decimales; las demás monedas, los de la norma ISO). */
export function dinero(valor: number, moneda: string): string {
  if (moneda === 'COP') return pesos(valor);
  try {
    const formato = new Intl.NumberFormat('es-CO', { style: 'currency', currency: moneda });
    const decimales = formato.resolvedOptions().maximumFractionDigits ?? 0;
    return formato.format(valor / 10 ** decimales);
  } catch {
    return `${valor} ${moneda}`;
  }
}

/** Cuántos decimales tiene una moneda (0 para el peso colombiano, como en Dropi). */
function decimalesDe(moneda: string): number {
  if (moneda === 'COP') return 0;
  try {
    return new Intl.NumberFormat('es-CO', { style: 'currency', currency: moneda }).resolvedOptions().maximumFractionDigits ?? 0;
  } catch {
    return 0;
  }
}

/** Lo que la persona escribe (en pesos, quetzales…) a la unidad menor que guarda la plataforma. */
export function aUnidadMenor(valor: number, moneda: string): number {
  return Math.round(valor * 10 ** decimalesDe(moneda));
}

/** La unidad menor a lo que la persona ve y escribe. */
export function deUnidadMenor(valor: number, moneda: string): number {
  return valor / 10 ** decimalesDe(moneda);
}

/** La unidad menor como se escribe en un campo, con los decimales de la moneda: 22950 GTQ → «229.50». */
export function paraEscribir(valor: number, moneda: string): string {
  const decimales = decimalesDe(moneda);
  return (valor / 10 ** decimales).toFixed(decimales);
}
