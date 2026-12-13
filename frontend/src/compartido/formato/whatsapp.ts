/** NOT-10 · El armado de los mensajes de WhatsApp: los datos marcados van uno por línea donde la plantilla dice
 * `{datos}` o, si no lo dice, al final. Igual que `componer` en el backend
 * (backend/modulos/notificaciones/src/dominio/plantilla.rs): la vista previa de las plantillas y el WhatsApp de
 * Mi día deben dar el mismo texto. */

/** La variable con el lugar de los datos marcados. */
export const DATOS = 'datos';
const MARCA = `{${DATOS}}`;

/** Una línea de `{datos}`: el título en negrilla de WhatsApp y el valor. */
export function lineaDeDato(etiqueta: string, valor: string): string {
  return `*${etiqueta}:* ${valor}`;
}

/** Sin espacios al final de cada línea, nunca más de una línea en blanco seguida y sin blancos alrededor. */
function limpiar(texto: string): string {
  const salida: string[] = [];
  let enBlanco = 0;
  for (const cruda of texto.split('\n')) {
    const linea = cruda.trimEnd();
    enBlanco = linea === '' ? enBlanco + 1 : 0;
    if (enBlanco <= 1) salida.push(linea);
  }
  return salida.join('\n').trim();
}

/** El mensaje final con las líneas de los datos marcados. */
export function componer(texto: string, lineas: string[]): string {
  const bloque = lineas.join('\n');
  let compuesto: string;
  // Con una función: `replace` no interpreta los `$` del valor («$99.000»).
  if (texto.includes(MARCA)) compuesto = texto.replace(MARCA, () => bloque);
  else if (!bloque) compuesto = texto;
  else if (!texto.trim()) compuesto = bloque;
  else compuesto = `${texto.trimEnd()}\n\n${bloque}`;
  return limpiar(compuesto);
}

/** Marca un dato en un texto que la persona ya cambió a mano: su línea va después de la del dato marcado más
 * cercano que viene antes (en el orden de los datos), o antes de la del más cercano que viene después; si no
 * está ninguna, al final. `antes` y `despues`: las líneas de los otros datos marcados, de la más cercana a la más
 * lejana. */
export function agregarLinea(texto: string, linea: string, antes: string[], despues: string[]): string {
  const lineas = texto.split('\n');
  const donde = (buscada: string) => lineas.findIndex((l) => l.trimEnd() === buscada);
  for (const vecina of antes) {
    const i = donde(vecina);
    if (i >= 0) return [...lineas.slice(0, i + 1), linea, ...lineas.slice(i + 1)].join('\n');
  }
  for (const vecina of despues) {
    const i = donde(vecina);
    if (i >= 0) return [...lineas.slice(0, i), linea, ...lineas.slice(i)].join('\n');
  }
  return texto.trim() ? `${texto.trimEnd()}\n\n${linea}` : linea;
}

/** Desmarca un dato en un texto que la persona ya cambió: quita su línea si sigue igual. `null` si ya no está
 * (la cambió o la borró): la persona decide. */
export function quitarLinea(texto: string, linea: string): string | null {
  const lineas = texto.split('\n');
  const i = lineas.findIndex((l) => l.trimEnd() === linea);
  if (i < 0) return null;
  lineas.splice(i, 1);
  // Si quedó entre dos líneas en blanco, sobra una.
  if (i > 0 && i < lineas.length && lineas[i - 1]?.trim() === '' && lineas[i]?.trim() === '') lineas.splice(i, 1);
  return lineas.join('\n').trimEnd();
}
