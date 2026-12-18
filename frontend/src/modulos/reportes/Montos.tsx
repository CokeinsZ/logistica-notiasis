import { dinero } from '@compartido/formato/dinero';

/** Una suma de dinero en una moneda, en su unidad menor (como la manda la API). */
export interface Monto {
  moneda: string;
  total: number;
}

/** Unos montos, uno por moneda (nunca se suman monedas distintas): con más de una, cada uno dice la suya. «–» sin
 * ninguno. `+ 0`: un cero negativo se ve como cero. */
export function Montos({ valores }: { valores: Monto[] }) {
  if (valores.length === 0) return <>–</>;
  return (
    <>
      {valores.map((v, i) => (
        <span key={v.moneda} className="sin-salto">
          {i > 0 && ' · '}
          {dinero(v.total + 0, v.moneda)}
          {valores.length > 1 && ` ${v.moneda}`}
        </span>
      ))}
    </>
  );
}
