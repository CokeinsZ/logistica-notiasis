import { useState } from 'react';

/** Botón que copia un texto (la dirección de una oficina para pegarla en Dropi, un enlace…). */
export function Copiar({ texto, etiqueta }: { texto: string; etiqueta?: string }) {
  const [copiado, setCopiado] = useState(false);
  const copiar = async () => {
    try {
      await navigator.clipboard.writeText(texto);
      setCopiado(true);
      setTimeout(() => setCopiado(false), 1400);
    } catch {
      // Sin permiso para el portapapeles: la persona puede seleccionarlo y copiarlo a mano.
    }
  };
  return (
    <button type="button" className="boton" aria-label={etiqueta} onClick={() => void copiar()}>
      {copiado ? '¡Copiado!' : 'Copiar'}
    </button>
  );
}
