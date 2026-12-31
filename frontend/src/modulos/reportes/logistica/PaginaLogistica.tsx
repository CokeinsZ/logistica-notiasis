import { useMutation } from '@tanstack/react-query';
import { useEffect, useMemo, useState } from 'react';

import { Mensaje } from '@compartido/ui';
import { aUnidadMenor } from '@compartido/formato/dinero';
import { useEmpresa, useTienda } from '@modulos/cascaron';

import {
  descargarLogistica,
  useNivelDeLogistica,
  useOpcionesDeLogistica,
  type CifraDeLogistica,
  type ConsultaDeLogistica,
  type DimensionDeLogistica,
} from '../consultas';
import { leerNumero } from '../numeros';
import { ATAJOS_CALCULADORA, enOrden, meses, resolver, type Eleccion } from '../rangos';
import { SelectorDeRango } from '../SelectorDeRango';
import { COLUMNAS } from './columnas';
import { DetalleDeProducto } from './DetalleDeProducto';
import { FiltroMultiple } from './FiltroMultiple';
import { usePreferencias } from './preferencias';
import { NOMBRE_DE_DIMENSION, TablaDeLogistica } from './TablaDeLogistica';

const VISTAS: DimensionDeLogistica[] = ['producto', 'transportadora', 'departamento', 'ciudad'];

/** LOG-10 · Las cifras por las que se filtran las filas, con su unidad. */
const CIFRAS: { clave: CifraDeLogistica; texto: string; unidad: 'porcentaje' | 'pedidos' | 'dinero' }[] = [
  { clave: 'efectividad', texto: 'Efectividad (%)', unidad: 'porcentaje' },
  { clave: 'devolucion', texto: '% de devolución', unidad: 'porcentaje' },
  { clave: 'confirmados', texto: 'Confirmados', unidad: 'pedidos' },
  { clave: 'flete_promedio', texto: 'Flete promedio', unidad: 'dinero' },
  { clave: 'ganancia_neta', texto: 'Ganancia neta', unidad: 'dinero' },
];

interface Filtros {
  productos: string[];
  transportadoras: string[];
  departamentos: string[];
  ciudades: string[];
}

const SIN_FILTROS: Filtros = { productos: [], transportadoras: [], departamentos: [], ciudades: [] };

/** Un número escrito («12,5», «20.000»; la ganancia puede ser negativa): `undefined` si está vacío o no es un número. */
function numeroEscrito(texto: string): number | undefined {
  const [, signo, resto] = /^\s*(-?)(.*)$/.exec(texto) ?? [];
  const n = leerNumero(resto ?? '');
  if (n === null || Number.isNaN(n)) return undefined;
  return signo ? -n : n;
}

/** LOG-01 a LOG-11 · La logística (fase 13, lo que se toma de Optimux): los pedidos confirmados del periodo en un árbol
 * por producto, transportadora, departamento y ciudad, con cómo terminaron, sus tiempos, sus efectividades y su dinero;
 * filtros, el rango de una cifra, la comparación con un mes anterior, columnas que se ensanchan y se ocultan, el
 * detalle de un producto y el Excel. En la tienda de trabajo. */
export function PaginaLogistica() {
  const { empresa, puede } = useEmpresa();
  const { tienda } = useTienda();
  const [preferencias, cambiar] = usePreferencias(empresa?.id);
  const [eleccion, setEleccion] = useState<Eleccion>({ clave: '30' });
  const [hoy, setHoy] = useState<string | undefined>(undefined);
  const [moneda, setMoneda] = useState<string | undefined>(undefined);
  const [filtros, setFiltros] = useState<Filtros>(SIN_FILTROS);
  const [cifra, setCifra] = useState<CifraDeLogistica | ''>('');
  const [minimo, setMinimo] = useState('');
  const [maximo, setMaximo] = useState('');
  const [comparar, setComparar] = useState('');
  const [producto, setProducto] = useState<{ clave: string; nombre: string } | null>(null);
  const rango = hoy ? resolver(eleccion, hoy) : {};
  const enOrdenRango = enOrden(rango);
  const vista = preferencias.vista;

  const opciones = useOpcionesDeLogistica(rango, moneda, enOrdenRango);
  useEffect(() => {
    if (opciones.data?.hoy) setHoy(opciones.data.hoy);
  }, [opciones.data?.hoy]);
  const monedaDeTrabajo = moneda ?? opciones.data?.moneda ?? undefined;

  const unidad = CIFRAS.find((c) => c.clave === cifra)?.unidad;
  const enUnidad = (texto: string) => {
    const n = numeroEscrito(texto);
    return n === undefined ? undefined : unidad === 'dinero' && monedaDeTrabajo ? aUnidadMenor(n, monedaDeTrabajo) : n;
  };
  const consulta: ConsultaDeLogistica = useMemo(
    () => ({
      ...rango,
      moneda: monedaDeTrabajo,
      filtros,
      rango: cifra ? { cifra, minimo: enUnidad(minimo), maximo: enUnidad(maximo) } : undefined,
      comparar: comparar || undefined,
    }),
    [rango.desde, rango.hasta, monedaDeTrabajo, filtros, cifra, minimo, maximo, comparar],
  );
  // Para saber si hay datos y qué monedas: el primer nivel (la tabla lo comparte: misma consulta).
  const raiz = useNivelDeLogistica(consulta, vista, [], enOrdenRango && hoy !== undefined);
  const valores = raiz.data?.valores ?? false;
  const columnas = COLUMNAS.filter((c) => (valores || !c.dinero) && !preferencias.ocultas.includes(c.clave));
  const disponibles = COLUMNAS.filter((c) => valores || !c.dinero);
  const mesesAnteriores = hoy && rango.desde ? meses(hoy).filter((m) => m.valor < rango.desde!.slice(0, 7)) : [];

  const excel = useMutation({
    mutationFn: () =>
      descargarLogistica(
        consulta,
        vista,
        columnas.map((c) => c.clave),
      ),
  });
  const cambiarFiltro = (campo: keyof Filtros) => (elegidos: string[]) => setFiltros((f) => ({ ...f, [campo]: elegidos }));
  const o = opciones.data;

  return (
    <section aria-labelledby="titulo-logistica" className="reportes logistica">
      <h2 id="titulo-logistica">Logística</h2>
      <p className="pequeno">
        Los pedidos confirmados creados en el periodo{tienda ? ` en ${tienda.nombre}` : ''}, por producto, transportadora, departamento y ciudad:
        cómo terminaron, cuánto tardaron y su efectividad. Un pedido con varios productos va con el principal (el de más unidades).
      </p>
      <SelectorDeRango etiqueta="Periodo" atajos={ATAJOS_CALCULADORA} eleccion={eleccion} hoy={hoy} conMes porOmision="30" alCambiar={setEleccion} />
      {!enOrdenRango && <p className="aviso">La fecha «Desde» tiene que ir antes de «Hasta».</p>}

      <div className="chips" role="group" aria-label="Vista">
        {VISTAS.map((v) => (
          <button key={v} type="button" className="chip" aria-pressed={vista === v} onClick={() => cambiar({ vista: v })}>
            Por {NOMBRE_DE_DIMENSION[v].toLowerCase()}
          </button>
        ))}
      </div>

      <div className="controles-de-logistica">
        {o && o.monedas.length > 1 && (
          <label>
            Moneda
            <select value={monedaDeTrabajo ?? ''} onChange={(e) => setMoneda(e.target.value)}>
              {o.monedas.map((m) => (
                <option key={m} value={m}>
                  {m}
                </option>
              ))}
            </select>
          </label>
        )}
        <label>
          Comparar con
          <select value={comparar} onChange={(e) => setComparar(e.target.value)}>
            <option value="">Sin comparar</option>
            {mesesAnteriores.map((m) => (
              <option key={m.valor} value={m.valor}>
                {m.texto}
              </option>
            ))}
          </select>
        </label>
        <label>
          Filtrar por
          <select
            value={cifra}
            onChange={(e) => {
              setCifra(e.target.value as CifraDeLogistica | '');
              setMinimo('');
              setMaximo('');
            }}
          >
            <option value="">Sin rango</option>
            {CIFRAS.filter((c) => valores || c.unidad !== 'dinero').map((c) => (
              <option key={c.clave} value={c.clave}>
                {c.texto}
              </option>
            ))}
          </select>
        </label>
        {cifra && (
          <>
            <label>
              Mínimo
              <input inputMode="decimal" value={minimo} onChange={(e) => setMinimo(e.target.value)} />
            </label>
            <label>
              Máximo
              <input inputMode="decimal" value={maximo} onChange={(e) => setMaximo(e.target.value)} />
            </label>
          </>
        )}
      </div>

      {o && (
        <div className="filtros-de-logistica">
          <FiltroMultiple etiqueta="Productos" opciones={o.productos} elegidos={filtros.productos} alCambiar={cambiarFiltro('productos')} />
          <FiltroMultiple
            etiqueta="Transportadoras"
            opciones={o.transportadoras}
            elegidos={filtros.transportadoras}
            alCambiar={cambiarFiltro('transportadoras')}
          />
          <FiltroMultiple
            etiqueta="Departamentos"
            opciones={o.departamentos}
            elegidos={filtros.departamentos}
            alCambiar={cambiarFiltro('departamentos')}
          />
          <FiltroMultiple etiqueta="Ciudades" opciones={o.ciudades} elegidos={filtros.ciudades} alCambiar={cambiarFiltro('ciudades')} />
          <details className="filtro-multiple">
            <summary>
              Columnas: <strong>{columnas.length} de {disponibles.length}</strong>
            </summary>
            <div className="filtro-multiple-panel" role="group" aria-label="Columnas que se ven">
              <ul className="filtro-multiple-lista">
                {disponibles.map((c) => (
                  <li key={c.clave}>
                    <label>
                      <input
                        type="checkbox"
                        checked={!preferencias.ocultas.includes(c.clave)}
                        onChange={(e) =>
                          cambiar({
                            ocultas: e.target.checked ? preferencias.ocultas.filter((x) => x !== c.clave) : [...preferencias.ocultas, c.clave],
                          })
                        }
                      />
                      {c.titulo}
                    </label>
                  </li>
                ))}
              </ul>
            </div>
          </details>
          {puede('exportar') && (
            <button type="button" className="boton" disabled={excel.isPending || columnas.length === 0} onClick={() => excel.mutate()}>
              Descargar Excel
            </button>
          )}
        </div>
      )}
      <Mensaje error={excel.error ?? opciones.error} />

      {hoy && enOrdenRango && (
        <TablaDeLogistica
          consulta={consulta}
          vista={vista}
          columnas={columnas}
          moneda={monedaDeTrabajo ?? 'COP'}
          anchos={preferencias.anchos}
          alCambiarAncho={(clave, ancho) => cambiar({ anchos: { ...preferencias.anchos, [clave]: ancho } })}
          alAbrirProducto={(clave, nombre) => setProducto({ clave, nombre })}
        />
      )}
      <p className="pequeno">
        <b>Efectividad</b>: entregados de los que terminaron (entregados, devueltos y perdidos): verde desde 80 %, amarillo desde 70 %, naranja desde
        60 %, rojo por debajo. <b>% de devolución</b> y <b>Entregados de los confirmados</b>, de los confirmados. Los tiempos salen del
        historial de cada pedido en Dropi y son promedios de los que se pudieron medir: si son menos del 90 %, debajo dice en cuántos. <b>Ganancia neta</b>: la de los entregados menos los fletes de los devueltos. Las columnas se ensanchan
        arrastrando su borde o con las flechas del teclado, y se recuerdan en este navegador.
      </p>
      {producto && (
        <DetalleDeProducto rango={rango} moneda={monedaDeTrabajo} clave={producto.clave} nombre={producto.nombre} alCerrar={() => setProducto(null)} />
      )}
    </section>
  );
}
