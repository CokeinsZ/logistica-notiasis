import { useEffect, useState } from 'react';

/** Lo escrito, cuando la persona deja de escribir un momento (no una búsqueda por tecla). */
export function useEnPausa(texto: string, ms = 300): string {
  const [valor, setValor] = useState(texto);
  useEffect(() => {
    const espera = setTimeout(() => setValor(texto), ms);
    return () => clearTimeout(espera);
  }, [texto, ms]);
  return valor;
}
