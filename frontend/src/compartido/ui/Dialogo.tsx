import { useEffect, useId, useRef, type ReactNode } from 'react';

/** Ventana modal (`<dialog>`): se abre al mostrarse y avisa al cerrarse (con Esc o desde dentro). `ancho` es
 * para las tablas (la lista de pedidos de una tarjeta del tablero). */
export function Dialogo({
  titulo,
  alCerrar,
  ancho = false,
  children,
}: {
  titulo: string;
  alCerrar: () => void;
  ancho?: boolean;
  children: ReactNode;
}) {
  const dialogo = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    if (dialogo.current && !dialogo.current.open) dialogo.current.showModal();
  }, []);
  // React pasa el `close` de un diálogo abierto desde otro (la ficha desde la lista) también al de afuera:
  // solo cuenta el propio.
  return (
    <dialog
      ref={dialogo}
      className={ancho ? 'dialogo ancho' : 'dialogo'}
      aria-labelledby={id}
      onClose={(evento) => {
        if (evento.target === evento.currentTarget) alCerrar();
      }}
    >
      <h3 id={id}>{titulo}</h3>
      {children}
    </dialog>
  );
}
