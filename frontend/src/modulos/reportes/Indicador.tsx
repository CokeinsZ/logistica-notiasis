import type { ReactNode } from 'react';

/** Bueno (verde) o malo (rojo): el color del valor. */
export type Tono = 'bien' | 'mal';

/** El tono de una cifra con signo: positiva, bien; negativa, mal; cero o sin dato, ninguno. */
export const tonoDe = (valor: number | null): Tono | undefined => (valor === null || valor === 0 ? undefined : valor > 0 ? 'bien' : 'mal');

/**
 * Una tarjeta de número de los reportes: el título (con el color de su serie, si tiene), el valor (con su parte del
 * total, si tiene), una nota y, con `ver_valores`, un monto. Con `alAbrir`, es un botón que abre la lista de esos
 * pedidos. `texto`: el valor es un nombre largo (una transportadora, un motivo) y se parte donde haga falta.
 */
export function Indicador({
  titulo,
  valor,
  detalle,
  parte,
  tono,
  color,
  monto,
  texto = false,
  alAbrir,
}: {
  titulo: string;
  valor: ReactNode;
  detalle?: ReactNode;
  parte?: string;
  tono?: Tono;
  color?: string;
  monto?: ReactNode;
  texto?: boolean;
  alAbrir?: () => void;
}) {
  const contenido = (
    <>
      <span className="indicador-titulo">
        {color && <i style={{ background: color }} aria-hidden="true" />}
        {titulo}
      </span>
      {/* El espacio antes de la parte separa los dos números al leerlos («120 78%», no «12078%»). */}
      <strong className={tono ? `texto-${tono}` : undefined}>
        {valor}
        {parte && <> <em>{parte}</em></>}
      </strong>
      {detalle && <small>{detalle}</small>}
      {monto && <small className="monto-de-tarjeta">{monto}</small>}
    </>
  );
  const clase = texto ? 'indicador de-texto' : 'indicador';
  return alAbrir ? (
    <button type="button" className={`${clase} abre`} onClick={alAbrir}>
      {contenido}
    </button>
  ) : (
    <div className={clase}>{contenido}</div>
  );
}
