import { useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';

import { dia, diaSinAno, sumarDias } from '@compartido/formato/fecha';

import { numero } from './formato';

/** Una serie: lo que se apila, con su color (un token `--serie-*`). */
export interface Serie {
  clave: string;
  texto: string;
  color: string;
}

/** Lo de un día; los días sin nada pueden faltar. */
export interface DiaDelGrafico {
  fecha: string;
  valores: Record<string, number>;
}

type Escala = 'dia' | 'semana' | 'mes';

interface Columna {
  clave: string;
  corta: string;
  larga: string;
  valores: Record<string, number>;
  total: number;
}

// Medidas (px). Las columnas no pasan de 24 de ancho, con 2 de aire entre ellas y entre sus segmentos; la
// tapa va redondeada y la base, recta.
const ALTO = 220;
const ARRIBA = 20;
const ABAJO = 26;
const DERECHA = 16;
const SEPARACION = 2;
const ANCHO_MAXIMO = 24;
const CASILLA_MINIMA = 6;
const CASILLA_CON_TOTAL = 30;
const ANCHO_DE_FECHA = 52;

const diaLargo = new Intl.DateTimeFormat('es-CO', { timeZone: 'UTC', weekday: 'long', day: 'numeric', month: 'short', year: 'numeric' });
const mesCorto = new Intl.DateTimeFormat('es-CO', { timeZone: 'UTC', month: 'short', year: '2-digit' });
const compacto = new Intl.NumberFormat('es-CO', { notation: 'compact' });

function aFecha(fecha: string): Date {
  return new Date(`${fecha}T00:00:00Z`);
}

function diasEntre(desde: string, hasta: string): number {
  return Math.round((aFecha(hasta).getTime() - aFecha(desde).getTime()) / 86_400_000) + 1;
}

function lunesDe(fecha: string): string {
  return sumarDias(fecha, -((aFecha(fecha).getUTCDay() + 6) % 7));
}

/** Todos los días del periodo (también los vacíos), en columnas por día, semana o mes según quepan. */
function armar(desde: string, hasta: string, dias: DiaDelGrafico[], series: Serie[], caben: number) {
  const porFecha = new Map(dias.map((d) => [d.fecha, d.valores]));
  const total = Math.max(0, diasEntre(desde, hasta));
  const semanas = total ? (diasEntre(lunesDe(desde), lunesDe(hasta)) - 1) / 7 + 1 : 0;
  const escala: Escala = total <= caben ? 'dia' : semanas <= caben ? 'semana' : 'mes';
  const columnas: Columna[] = [];
  const porClave = new Map<string, Columna & { inicio: string; fin: string }>();
  for (let i = 0; i < total; i++) {
    const fecha = sumarDias(desde, i);
    const clave = escala === 'dia' ? fecha : escala === 'semana' ? lunesDe(fecha) : fecha.slice(0, 7);
    let columna = porClave.get(clave);
    if (!columna) {
      columna = { clave, corta: '', larga: '', valores: {}, total: 0, inicio: fecha, fin: fecha };
      porClave.set(clave, columna);
      columnas.push(columna);
    }
    columna.fin = fecha;
    const valores = porFecha.get(fecha);
    for (const s of series) {
      const v = valores?.[s.clave] ?? 0;
      columna.valores[s.clave] = (columna.valores[s.clave] ?? 0) + v;
      columna.total += v;
    }
  }
  for (const c of porClave.values()) {
    if (escala === 'dia') {
      c.corta = diaSinAno(c.inicio);
      c.larga = diaLargo.format(aFecha(c.inicio));
    } else {
      c.corta = escala === 'semana' ? diaSinAno(c.inicio) : mesCorto.format(aFecha(c.inicio));
      c.larga = c.inicio === c.fin ? dia(c.inicio) : `Del ${diaSinAno(c.inicio)} al ${dia(c.fin)}`;
    }
  }
  return { escala, columnas };
}

/** Marcas redondas del eje (1, 2 o 5 por una potencia de 10), siempre enteras. */
function marcas(maximo: number): number[] {
  if (maximo <= 0) return [0, 1];
  const ideal = maximo / 4;
  const potencia = 10 ** Math.floor(Math.log10(ideal));
  const paso = Math.max(1, [1, 2, 5, 10].map((m) => m * potencia).find((p) => p >= ideal) ?? ideal);
  const tope = Math.ceil(maximo / paso) * paso;
  return Array.from({ length: Math.round(tope / paso) + 1 }, (_, i) => i * paso);
}

/** Una columna con la tapa redondeada y la base recta. */
function tapa(x: number, y: number, ancho: number, alto: number): string {
  const r = Math.min(4, ancho / 2, alto);
  return `M${x},${y + alto}V${y + r}Q${x},${y} ${x + r},${y}H${x + ancho - r}Q${x + ancho},${y} ${x + ancho},${y + r}V${y + alto}Z`;
}

/** El ancho del lienzo, medido antes de pintar: el gráfico nunca se dibuja con un ancho que no es el suyo (en un
 * celular se saldría de la pantalla un instante). 0 mientras no se sabe o si está oculto. */
function useAncho<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [ancho, setAncho] = useState(0);
  useLayoutEffect(() => {
    const elemento = ref.current;
    if (!elemento) return;
    setAncho(elemento.clientWidth);
    if (typeof ResizeObserver === 'undefined') return;
    const observador = new ResizeObserver(([entrada]) => setAncho(Math.round(entrada.contentRect.width)));
    observador.observe(elemento);
    return () => observador.disconnect();
  }, []);
  return { ref, ancho };
}

function pedidos(n: number): string {
  return `${numero(n)} ${n === 1 ? 'pedido' : 'pedidos'}`;
}

/**
 * Columnas apiladas por día (o por semana o mes, si no caben), con su leyenda. El globo de cada columna sale
 * con el puntero o con las flechas del teclado; los números completos van en la tabla de cada página, debajo
 * del gráfico. `series` va de abajo hacia arriba.
 */
export function GraficoApilado({
  titulo,
  series,
  desde,
  hasta,
  dias,
  nota,
}: {
  titulo: string;
  series: Serie[];
  desde: string;
  hasta: string;
  dias: DiaDelGrafico[];
  nota?: string;
}) {
  const { ref, ancho } = useAncho<HTMLDivElement>();
  const [activa, setActiva] = useState<number | null>(null);

  const izquierdaTentativa = 34;
  const caben = Math.max(1, Math.floor((ancho - izquierdaTentativa - DERECHA) / CASILLA_MINIMA));
  const { escala, columnas } = useMemo(() => armar(desde, hasta, dias, series, caben), [desde, hasta, dias, series, caben]);
  const ejes = marcas(Math.max(0, ...columnas.map((c) => c.total)));
  const tope = ejes[ejes.length - 1];
  const formato = tope >= 10_000 ? (n: number) => compacto.format(n) : numero;
  const izquierda = Math.max(26, 10 + 7 * formato(tope).length);
  const anchoUtil = Math.max(1, ancho - izquierda - DERECHA);
  const casilla = anchoUtil / Math.max(1, columnas.length);
  const anchoColumna = Math.max(1, Math.min(ANCHO_MAXIMO, casilla - SEPARACION));
  const base = ARRIBA + ALTO;
  const y = (v: number) => base - (v / tope) * ALTO;
  const xDe = (i: number) => izquierda + i * casilla;
  const cadaCuantas = Math.max(1, Math.ceil(ANCHO_DE_FECHA / casilla));
  const total = columnas.reduce((suma, c) => suma + c.total, 0);
  const indice = activa === null || !columnas.length ? null : Math.min(activa, columnas.length - 1);
  const columna = indice === null ? null : columnas[indice];

  const elegirPorPuntero = (evento: PointerEvent<SVGRectElement>) => {
    const caja = evento.currentTarget.getBoundingClientRect();
    const i = Math.floor((evento.clientX - caja.left) / casilla);
    setActiva(Math.max(0, Math.min(columnas.length - 1, i)));
  };

  const alTeclado = (evento: KeyboardEvent<HTMLDivElement>) => {
    if (!columnas.length) return;
    const ultima = columnas.length - 1;
    const actual = indice ?? ultima;
    const siguiente =
      evento.key === 'ArrowLeft'
        ? Math.max(0, actual - 1)
        : evento.key === 'ArrowRight'
          ? Math.min(ultima, actual + 1)
          : evento.key === 'Home'
            ? 0
            : evento.key === 'End'
              ? ultima
              : null;
    if (evento.key === 'Escape') setActiva(null);
    if (siguiente === null) return;
    evento.preventDefault();
    setActiva(siguiente);
  };

  const unidad = escala === 'dia' ? 'días' : escala === 'semana' ? 'semanas' : 'meses';
  const resumen = `${titulo}: ${columnas.length} ${unidad}, ${pedidos(total)}. Con las flechas se recorren; la tabla de abajo tiene todos los números.`;
  const anuncio = columna
    ? `${columna.larga}: ${pedidos(columna.total)}. ` +
      [...series]
        .reverse()
        .map((s) => `${s.texto} ${numero(columna.valores[s.clave] ?? 0)}`)
        .join(', ')
    : '';
  const derecha = indice !== null && xDe(indice) + casilla / 2 > ancho / 2;

  return (
    <figure className="grafico">
      <ul className="leyenda" aria-label="Leyenda">
        {series.map((s) => (
          <li key={s.clave}>
            <i style={{ background: s.color }} aria-hidden="true" />
            {s.texto}
          </li>
        ))}
      </ul>
      <div
        ref={ref}
        className="grafico-lienzo"
        role="img"
        aria-label={resumen}
        tabIndex={0}
        onKeyDown={alTeclado}
        onFocus={() => setActiva((a) => a ?? (columnas.length ? columnas.length - 1 : null))}
        onBlur={() => setActiva(null)}
      >
        {ancho > 0 && (
          <svg width={ancho} height={ARRIBA + ALTO + ABAJO} aria-hidden="true" focusable="false">
            {ejes.map((v) => (
              <g key={v}>
                {v > 0 && <line x1={izquierda} x2={ancho - DERECHA} y1={y(v)} y2={y(v)} className="grafico-rejilla" />}
                <text x={izquierda - 6} y={y(v)} dy="0.32em" textAnchor="end" className="grafico-marca">
                  {formato(v)}
                </text>
              </g>
            ))}
            {indice !== null && <rect x={xDe(indice)} y={ARRIBA - 14} width={casilla} height={ALTO + 14} className="grafico-resalte" />}
            {columnas.map((c, i) => {
              const x = xDe(i) + (casilla - anchoColumna) / 2;
              const visibles = series.filter((s) => (c.valores[s.clave] ?? 0) > 0);
              let abajo = 0;
              return (
                <g key={c.clave}>
                  {visibles.map((s, k) => {
                    const valor = c.valores[s.clave];
                    const inicio = y(abajo);
                    abajo += valor;
                    const fin = y(abajo);
                    const alto = inicio - fin - (k > 0 ? SEPARACION : 0);
                    if (alto < 0.5) return null;
                    return k === visibles.length - 1 ? (
                      <path key={s.clave} d={tapa(x, fin, anchoColumna, alto)} fill={s.color} />
                    ) : (
                      <rect key={s.clave} x={x} y={fin} width={anchoColumna} height={alto} fill={s.color} />
                    );
                  })}
                  {casilla >= CASILLA_CON_TOTAL && c.total > 0 && (
                    <text x={xDe(i) + casilla / 2} y={y(c.total) - 5} textAnchor="middle" className="grafico-marca">
                      {numero(c.total)}
                    </text>
                  )}
                  {(columnas.length - 1 - i) % cadaCuantas === 0 && (
                    <text x={xDe(i) + casilla / 2} y={base + 17} textAnchor="middle" className="grafico-marca">
                      {c.corta}
                    </text>
                  )}
                </g>
              );
            })}
            <line x1={izquierda} x2={ancho - DERECHA} y1={base} y2={base} className="grafico-eje" />
            <rect
              x={izquierda}
              y={0}
              width={anchoUtil}
              height={ARRIBA + ALTO + ABAJO}
              fill="transparent"
              onPointerMove={elegirPorPuntero}
              onPointerDown={elegirPorPuntero}
              onPointerLeave={() => setActiva(null)}
            />
          </svg>
        )}
        {columna && indice !== null && (
          <div
            className="globo"
            aria-hidden="true"
            style={
              derecha
                ? { right: ancho - xDe(indice) + 6, top: ARRIBA }
                : { left: xDe(indice) + casilla + 6, top: ARRIBA }
            }
          >
            <strong>{columna.larga}</strong>
            <div className="globo-total">{pedidos(columna.total)}</div>
            <ul>
              {[...series].reverse().map((s) => (
                <li key={s.clave}>
                  <i style={{ background: s.color }} />
                  <b>{numero(columna.valores[s.clave] ?? 0)}</b>
                  <span>{s.texto}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
      <p className="oculto" aria-live="polite">
        {anuncio}
      </p>
      {(escala !== 'dia' || nota) && (
        <figcaption className="pequeno">
          {escala === 'semana' && 'Cada columna es una semana (de lunes a domingo): en esta pantalla no caben los días. '}
          {escala === 'mes' && 'Cada columna es un mes: en esta pantalla no caben los días. '}
          {nota}
        </figcaption>
      )}
    </figure>
  );
}
