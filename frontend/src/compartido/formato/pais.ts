const REGIONES = new Intl.DisplayNames(['es'], { type: 'region' });

/** El nombre de un país por su código ISO 3166-1 (CO → Colombia, GT → Guatemala); el código si no se conoce. */
export function nombreDelPais(codigo: string): string {
  try {
    return REGIONES.of(codigo) ?? codigo;
  } catch {
    return codigo;
  }
}

/** Los países donde opera Dropi, con su moneda: los mismos de la tabla `dropi.pais` del servidor (ADR 0014). */
export const PAISES_DE_DROPI: readonly { codigo: string; moneda: string }[] = [
  { codigo: 'CO', moneda: 'COP' },
  { codigo: 'GT', moneda: 'GTQ' },
];

/** La moneda de un país de Dropi (pesos si no se conoce). */
export function monedaDelPais(codigo: string): string {
  return PAISES_DE_DROPI.find((p) => p.codigo === codigo)?.moneda ?? 'COP';
}
