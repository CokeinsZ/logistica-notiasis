import { useEffect, useRef, useState, type ReactNode } from 'react';

/** Una tabla ancha que se desplaza de lado dentro de su caja (desde 320 px). Cuando de verdad no cabe, la caja se
 * puede enfocar para desplazarla con las flechas y se anuncia como una región con `etiqueta` (WCAG 2.1.1: con el
 * teclado se llega a todo lo que se desplaza); si cabe, no agrega una parada más al tabulador. */
export function Desplazable({ etiqueta, clase, children }: { etiqueta: string; clase?: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [seDesplaza, setSeDesplaza] = useState(false);
  useEffect(() => {
    const caja = ref.current;
    if (!caja || typeof ResizeObserver === 'undefined') return;
    const medir = () => setSeDesplaza(caja.scrollWidth > caja.clientWidth + 1);
    const observador = new ResizeObserver(medir);
    observador.observe(caja);
    // También cuando cambia lo de adentro (más filas, otra búsqueda) sin que cambie la caja.
    if (caja.firstElementChild) observador.observe(caja.firstElementChild);
    medir();
    return () => observador.disconnect();
  }, []);
  return (
    <div
      ref={ref}
      className={clase ? `desplazable ${clase}` : 'desplazable'}
      {...(seDesplaza ? { role: 'region', 'aria-label': etiqueta, tabIndex: 0 } : {})}
    >
      {children}
    </div>
  );
}
