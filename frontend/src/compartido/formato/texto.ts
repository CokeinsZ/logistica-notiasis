/** Minúsculas, sin tildes y con espacios simples, como `nucleo.normalizar` en la base de datos
 *  (y `nrm` en el sistema actual). Sirve para buscar sin importar cómo se escriba. */
export function normalizar(texto: string): string {
  return texto
    .normalize('NFD')
    .replace(/\p{Diacritic}/gu, '')
    .toLowerCase()
    .replace(/\s+/g, ' ')
    .trim();
}
