// Los números que se escriben en los campos de los reportes. Sin dependencias.

/**
 * Lo escrito como número, al estilo de Colombia: «109.900» y «109900» son lo mismo; «21,5» y «21.5», veintiuno y medio.
 * Un punto seguido de grupos de tres cifras se toma como separador de miles; si no, como decimales («229.50»). Vacío:
 * `null`. Lo que no es un número (o es negativo): `NaN`.
 */
export function leerNumero(texto: string): number | null {
  const limpio = texto.replace(/[\s$%]/g, '');
  if (limpio === '') return null;
  let normal: string;
  if (limpio.includes(',')) normal = limpio.replace(/\./g, '').replace(',', '.');
  else if (/^\d{1,3}(\.\d{3})+$/.test(limpio)) normal = limpio.replace(/\./g, '');
  else normal = limpio;
  if (!/^\d+(\.\d+)?$/.test(normal)) return Number.NaN;
  return Number(normal);
}

/** Un número para un campo, como se escribe en Colombia: 72.5 → «72,5»; 109900 → «109900». */
export function paraElCampo(valor: number, decimales: number): string {
  const redondeado = Math.round(valor * 10 ** decimales) / 10 ** decimales;
  return String(redondeado).replace('.', ',');
}

/** El error de un monto escrito, o `undefined` si está bien (vacío también está bien). */
export function errorDeMonto(texto: string): string | undefined {
  return Number.isNaN(leerNumero(texto)) ? 'Escribe solo el número, sin letras ni signos.' : undefined;
}

/** El error de un porcentaje escrito: un número de 0 a 100. */
export function errorDePorcentaje(texto: string): string | undefined {
  return errorDeMonto(texto) ?? ((leerNumero(texto) ?? 0) > 100 ? 'Va de 0 a 100.' : undefined);
}
