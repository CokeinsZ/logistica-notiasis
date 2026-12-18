import { useMemo, useState, type ReactNode } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { dia } from '@compartido/formato/fecha';
import { normalizar } from '@compartido/formato/texto';
import { Desplazable } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';
import { TraerDeDropi } from '@modulos/dropi';
import { useTransportadoraDeLaLista } from '@modulos/envios';
import { claseDeGrupo, FichaPedido, GRUPOS, ListaDePedidos, type FiltroDeLista, type GrupoEstado } from '@modulos/pedidos';

import { useTableroAhora, useTableroPeriodo, type ConteoPorGrupo, type TableroPeriodo } from './consultas';
import { ComportamientoDiario, DineroAhoraMismo, DineroDelPeriodoTarjetas, RentabilidadPorProducto, valorDelGrupo } from './DineroDelTablero';
import { numero, porcentaje } from './formato';
import { GraficoApilado, type Serie } from './GraficoApilado';
import { ATAJOS_AHORA, ATAJOS_PERIODO, enOrden, resolver, textoDeRango, type Eleccion, type Rango } from './rangos';
import { RendimientoPorCiudad } from './RendimientoPorCiudad';
import { SelectorDeRango } from './SelectorDeRango';

/** El color de cada grupo en el gráfico (y en la muestra de su tarjeta). Indemnizado y sin clasificar van juntos
 * en «Otros»: son pocos y la paleta tiene ocho tonos. */
const COLOR: Record<GrupoEstado, string> = {
  entregado: 'var(--serie-entregado)',
  novedad: 'var(--serie-novedad)',
  en_camino: 'var(--serie-en-camino)',
  devolucion: 'var(--serie-devolucion)',
  por_despachar: 'var(--serie-por-despachar)',
  cancelado: 'var(--serie-cancelado)',
  en_oficina: 'var(--serie-en-oficina)',
  pendiente_confirmacion: 'var(--serie-pendiente)',
  indemnizado_perdido: 'var(--serie-otros)',
  sin_estado: 'var(--serie-otros)',
};

/** De abajo hacia arriba, en el orden que pasó el validador de la paleta (entregado sobre la base). */
const SERIES: Serie[] = [
  { clave: 'entregado', texto: 'Entregado', color: COLOR.entregado },
  { clave: 'novedad', texto: 'Novedad', color: COLOR.novedad },
  { clave: 'en_camino', texto: 'En camino', color: COLOR.en_camino },
  { clave: 'devolucion', texto: 'Devolución', color: COLOR.devolucion },
  { clave: 'por_despachar', texto: 'Por despachar', color: COLOR.por_despachar },
  { clave: 'cancelado', texto: 'Cancelado', color: COLOR.cancelado },
  { clave: 'en_oficina', texto: 'En oficina', color: COLOR.en_oficina },
  { clave: 'pendiente_confirmacion', texto: 'Pendiente de confirmar', color: COLOR.pendiente_confirmacion },
  { clave: 'otros', texto: 'Otros', color: 'var(--serie-otros)' },
];

const TODOS_LOS_GRUPOS = GRUPOS.map((g) => g.clave);
/** «Confirmados»: todo lo que avanzó (ni pendiente ni cancelado), como el sistema anterior. */
const CONFIRMADOS = TODOS_LOS_GRUPOS.filter((g) => g !== 'pendiente_confirmacion' && g !== 'cancelado');

function valoresDelDia(g: ConteoPorGrupo): Record<string, number> {
  return {
    entregado: g.entregado,
    novedad: g.novedad,
    en_camino: g.en_camino,
    devolucion: g.devolucion,
    por_despachar: g.por_despachar,
    cancelado: g.cancelado,
    en_oficina: g.en_oficina,
    pendiente_confirmacion: g.pendiente_confirmacion,
    otros: g.indemnizado_perdido + g.sin_estado,
  };
}

interface Abierta {
  titulo: string;
  filtro: FiltroDeLista;
}

/** Una tarjeta del tablero: un número con su parte del total. Con `alAbrir`, abre la lista de esos pedidos. */
function Indicador({
  titulo,
  valor,
  detalle,
  parte,
  clase,
  color,
  monto,
  alAbrir,
}: {
  titulo: string;
  valor: ReactNode;
  detalle: string;
  parte?: string;
  clase?: string;
  color?: string;
  /** DIN-04 · El valor de esos pedidos, con `ver_valores`. */
  monto?: ReactNode;
  alAbrir?: () => void;
}) {
  const contenido = (
    <>
      <span className="indicador-titulo">
        {color && <i style={{ background: color }} aria-hidden="true" />}
        {titulo}
      </span>
      {/* El espacio antes de la parte separa los dos números al leerlos («120 78%», no «12078%»). */}
      <strong className={clase}>
        {valor}
        {parte && <> <em>{parte}</em></>}
      </strong>
      <small>{detalle}</small>
      {monto && <small className="monto-de-tarjeta">{monto}</small>}
    </>
  );
  return alAbrir ? (
    <button type="button" className="indicador abre" onClick={alAbrir}>
      {contenido}
    </button>
  ) : (
    <div className="indicador">{contenido}</div>
  );
}

const COLUMNAS_DE_GRUPOS: { titulo: string; valor: (g: ConteoPorGrupo) => number }[] = [
  { titulo: 'Entregados', valor: (g) => g.entregado },
  { titulo: 'Devueltos', valor: (g) => g.devolucion },
  { titulo: 'Por despachar', valor: (g) => g.por_despachar },
  { titulo: 'En camino', valor: (g) => g.en_camino },
  { titulo: 'En oficina', valor: (g) => g.en_oficina },
  { titulo: 'Novedad', valor: (g) => g.novedad },
  { titulo: 'Cancelados', valor: (g) => g.cancelado },
  { titulo: 'Pendientes', valor: (g) => g.pendiente_confirmacion },
];

function EncabezadosDeGrupos() {
  return (
    <>
      <th scope="col" className="numero">
        Pedidos
      </th>
      {COLUMNAS_DE_GRUPOS.map((c) => (
        <th key={c.titulo} scope="col" className="numero">
          {c.titulo}
        </th>
      ))}
    </>
  );
}

/** Pedidos y, por grupo, cuántos con su parte (como las tablas del sistema anterior). */
function CeldasDeGrupos({ g }: { g: ConteoPorGrupo }) {
  return (
    <>
      <td className="numero">{numero(g.total)}</td>
      {COLUMNAS_DE_GRUPOS.map((c) => (
        <td key={c.titulo} className="numero">
          {numero(c.valor(g))}
          <div className="pequeno">{porcentaje(c.valor(g), g.total)}</div>
        </td>
      ))}
    </>
  );
}

function Ciudades({ periodo }: { periodo: TableroPeriodo }) {
  const [texto, setTexto] = useState('');
  const deLaLista = useTransportadoraDeLaLista();
  const buscado = normalizar(texto);
  const ciudades = periodo.ciudades.filter((c) => !buscado || normalizar(`${c.ciudad} ${c.departamento}`).includes(buscado));
  return (
    <>
      <div className="buscador pequeno-buscador">
        <input type="search" value={texto} onChange={(e) => setTexto(e.target.value)} placeholder="Buscar ciudad…" aria-label="Buscar ciudad" />
      </div>
      {ciudades.length === 0 ? (
        <p className="vacio">No hay ciudades para mostrar.</p>
      ) : (
        <Desplazable etiqueta="Pedidos por ciudad" clase="tarjeta">
          <table className="tabla">
            <caption className="oculto">Pedidos por ciudad</caption>
            <thead>
              <tr>
                <th scope="col">Ciudad</th>
                <th scope="col">Departamento</th>
                <EncabezadosDeGrupos />
                <th scope="col">En tu lista</th>
              </tr>
            </thead>
            <tbody>
              {ciudades.map((c) => (
                <tr key={`${c.ciudad}|${c.departamento}`}>
                  <th scope="row">{c.ciudad}</th>
                  <td>{c.departamento}</td>
                  <CeldasDeGrupos g={c.grupos} />
                  <td className="sin-salto">{deLaLista(c.ciudad, c.municipio_id) ?? <span className="pequeno">–</span>}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Desplazable>
      )}
      {periodo.ciudades.length >= 60 && <p className="pequeno">Las 60 ciudades con más pedidos del periodo.</p>}
    </>
  );
}

/** REP-01 a REP-04, CLI-03 · El tablero de pedidos: «Ahora mismo» (por grupo, de lo creado en un rango o de
 * todo), los pedidos creados en el periodo con su parte de cada grupo, por día, transportadora y ciudad, el valor
 * entregado por moneda y los clientes con más de un pedido. El conteo por estado de Dropi sigue en la API (lo usan
 * las pruebas de paridad) pero no se muestra: el dueño pidió quitarlo del tablero. Cada tarjeta abre su lista (PED-10) con la
 * descarga (PED-11). Reemplaza la pestaña Dropi del sistema anterior; los mismos atajos y textos. */
export function PaginaTablero() {
  const { puede } = useEmpresa();
  const [eleccionAhora, setEleccionAhora] = useState<Eleccion>({ clave: 'total' });
  const [eleccionPeriodo, setEleccionPeriodo] = useState<Eleccion>({ clave: '7' });
  const [abierta, setAbierta] = useState<Abierta | null>(null);
  const [hoyConocido, setHoyConocido] = useState<string>();

  // Las fechas de los atajos salen del día de la empresa: llega con la primera respuesta («Ahora mismo» sin
  // fechas no lo necesita).
  const rangoAhora: Rango = hoyConocido ? resolver(eleccionAhora, hoyConocido) : {};
  const ahoraListo = eleccionAhora.clave === 'total' || hoyConocido !== undefined;
  const ahora = useTableroAhora(rangoAhora, ahoraListo && enOrden(rangoAhora));
  const hoy = ahora.data?.hoy ?? hoyConocido;
  if (hoy && hoy !== hoyConocido) setHoyConocido(hoy);
  const rangoPeriodo: Rango = hoy ? resolver(eleccionPeriodo, hoy) : {};
  const periodo = useTableroPeriodo(rangoPeriodo, hoy !== undefined && enOrden(rangoPeriodo));

  const p = periodo.data;
  const dias = useMemo(() => (p ? p.dias.map((d) => ({ fecha: d.fecha, valores: valoresDelDia(d.grupos) })) : []), [p]);

  const abrir = (titulo: string, grupos: GrupoEstado[], rango: Rango) =>
    setAbierta({
      titulo: `${titulo} · ${textoDeRango(rango)}`,
      filtro: { grupos: grupos.length === TODOS_LOS_GRUPOS.length ? [] : grupos, ...rango },
    });

  const a = ahora.data?.grupos;
  const t = p?.total;
  const parte = (n: number) => porcentaje(n, t?.total ?? 0);
  const enPeriodo = (titulo: string, grupos: GrupoEstado[]) => () => abrir(titulo, grupos, rangoPeriodo);

  return (
    <section aria-labelledby="titulo-tablero" className="reportes">
      <div className="encabezado-seccion">
        <h2 id="titulo-tablero">Tablero</h2>
        <TraerDeDropi />
      </div>

      <h3 className="parte" id="parte-ahora">
        Ahora mismo
      </h3>
      <SelectorDeRango
        etiqueta="Pedidos de «Ahora mismo»"
        atajos={ATAJOS_AHORA}
        eleccion={eleccionAhora}
        hoy={hoy}
        conMes
        porOmision="total"
        alCambiar={setEleccionAhora}
      />
      <p className="pequeno">
        {eleccionAhora.clave === 'total'
          ? 'Mostrando todos los pedidos guardados, sin importar cuándo se crearon.'
          : `Pedidos creados ${textoDeRango(rangoAhora)}.`}
      </p>
      {!enOrden(rangoAhora) && <p className="aviso">La fecha «Desde» tiene que ir antes de «Hasta».</p>}
      {ahora.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(ahora.error)}
        </div>
      )}
      {ahora.isPending && ahoraListo && <p className="cargando">Cargando…</p>}
      {a && (
        <div className={ahora.isPlaceholderData ? 'indicadores recargando' : 'indicadores'} role="group" aria-labelledby="parte-ahora">
          <Indicador
            titulo="Pendientes de confirmar"
            valor={numero(a.pendiente_confirmacion)}
            detalle="esperando confirmación"
            clase={a.pendiente_confirmacion ? 'texto-mal' : 'texto-bien'}
            color={COLOR.pendiente_confirmacion}
            alAbrir={() => abrir('Pendientes de confirmar', ['pendiente_confirmacion'], rangoAhora)}
          />
          <Indicador
            titulo="Por despachar"
            valor={numero(a.por_despachar)}
            detalle="confirmados, sin salir"
            color={COLOR.por_despachar}
            alAbrir={() => abrir('Por despachar', ['por_despachar'], rangoAhora)}
          />
          <Indicador
            titulo="En camino"
            valor={numero(a.en_camino)}
            detalle="con la transportadora"
            color={COLOR.en_camino}
            alAbrir={() => abrir('En camino', ['en_camino'], rangoAhora)}
          />
          <Indicador
            titulo="En oficina"
            valor={numero(a.en_oficina)}
            detalle="para reclamar"
            color={COLOR.en_oficina}
            alAbrir={() => abrir('En oficina para reclamar', ['en_oficina'], rangoAhora)}
          />
          <Indicador
            titulo="Con novedad"
            valor={numero(a.novedad)}
            detalle="requieren gestión"
            clase={a.novedad ? 'texto-mal' : undefined}
            color={COLOR.novedad}
            alAbrir={() => abrir('Con novedad', ['novedad'], rangoAhora)}
          />
        </div>
      )}
      {ahora.data?.dinero && ahora.data.dinero.length > 0 && (
        <div className={ahora.isPlaceholderData ? 'recargando' : undefined}>
          <DineroAhoraMismo dinero={ahora.data.dinero} />
        </div>
      )}

      <h3 className="parte" id="parte-periodo">
        Pedidos creados en el periodo
      </h3>
      <SelectorDeRango
        etiqueta="Periodo del tablero"
        atajos={ATAJOS_PERIODO}
        eleccion={eleccionPeriodo}
        hoy={hoy}
        conMes
        porOmision="7"
        alCambiar={setEleccionPeriodo}
      />
      {!enOrden(rangoPeriodo) && <p className="aviso">La fecha «Desde» tiene que ir antes de «Hasta».</p>}
      {periodo.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(periodo.error)}
        </div>
      )}
      {periodo.isPending && hoy && enOrden(rangoPeriodo) && <p className="cargando">Cargando…</p>}
      {p && t && (
        <div className={periodo.isPlaceholderData ? 'recargando' : undefined}>
          <p className="pequeno">Pedidos creados {textoDeRango({ desde: p.desde, hasta: p.hasta })}.</p>
          <div className="indicadores" role="group" aria-labelledby="parte-periodo">
            <Indicador
              titulo="Pedidos creados"
              valor={numero(t.total)}
              parte="100%"
              detalle="total del periodo"
              monto={valorDelGrupo(p.dinero, 'total')}
              alAbrir={enPeriodo('Pedidos creados', TODOS_LOS_GRUPOS)}
            />
            <Indicador
              titulo="Confirmados"
              valor={numero(t.confirmados)}
              parte={parte(t.confirmados)}
              detalle="del total de pedidos"
              clase="texto-bien"
              monto={valorDelGrupo(p.dinero, 'confirmados')}
              alAbrir={enPeriodo('Confirmados', CONFIRMADOS)}
            />
            <Indicador
              titulo="Pendientes de confirmar"
              valor={numero(t.pendiente_confirmacion)}
              parte={parte(t.pendiente_confirmacion)}
              detalle="del total de pedidos"
              clase={t.pendiente_confirmacion ? 'texto-mal' : undefined}
              color={COLOR.pendiente_confirmacion}
              monto={valorDelGrupo(p.dinero, 'pendiente_confirmacion')}
              alAbrir={enPeriodo('Pendientes de confirmar', ['pendiente_confirmacion'])}
            />
            <Indicador
              titulo="Cancelados"
              valor={numero(t.cancelado)}
              parte={parte(t.cancelado)}
              detalle="del total de pedidos"
              color={COLOR.cancelado}
              monto={valorDelGrupo(p.dinero, 'cancelado')}
              alAbrir={enPeriodo('Cancelados', ['cancelado'])}
            />
            <Indicador
              titulo="Por despachar"
              valor={numero(t.por_despachar)}
              parte={parte(t.por_despachar)}
              detalle="confirmados, aún no salen"
              color={COLOR.por_despachar}
              monto={valorDelGrupo(p.dinero, 'por_despachar')}
              alAbrir={enPeriodo('Por despachar', ['por_despachar'])}
            />
            <Indicador
              titulo="En camino"
              valor={numero(t.en_camino)}
              parte={parte(t.en_camino)}
              detalle="en tránsito con la transportadora"
              color={COLOR.en_camino}
              monto={valorDelGrupo(p.dinero, 'en_camino')}
              alAbrir={enPeriodo('En camino', ['en_camino'])}
            />
            <Indicador
              titulo="En oficina"
              valor={numero(t.en_oficina)}
              parte={parte(t.en_oficina)}
              detalle="para reclamar"
              color={COLOR.en_oficina}
              monto={valorDelGrupo(p.dinero, 'en_oficina')}
              alAbrir={enPeriodo('En oficina para reclamar', ['en_oficina'])}
            />
            <Indicador
              titulo="Con novedad"
              valor={numero(t.novedad)}
              parte={parte(t.novedad)}
              detalle="requieren gestión"
              clase={t.novedad ? 'texto-mal' : undefined}
              color={COLOR.novedad}
              monto={valorDelGrupo(p.dinero, 'novedad')}
              alAbrir={enPeriodo('Con novedad', ['novedad'])}
            />
            <Indicador
              titulo="Entregados"
              valor={numero(t.entregado)}
              parte={parte(t.entregado)}
              detalle="del total de pedidos"
              clase="texto-bien"
              color={COLOR.entregado}
              monto={valorDelGrupo(p.dinero, 'entregado')}
              alAbrir={enPeriodo('Entregados', ['entregado'])}
            />
            <Indicador
              titulo="Devoluciones"
              valor={numero(t.devolucion)}
              parte={parte(t.devolucion)}
              detalle="del total de pedidos"
              clase={t.devolucion ? 'texto-mal' : undefined}
              color={COLOR.devolucion}
              monto={valorDelGrupo(p.dinero, 'devolucion')}
              alAbrir={enPeriodo('Devoluciones', ['devolucion'])}
            />
            <Indicador
              titulo="Indemnizado o perdido"
              valor={numero(t.indemnizado_perdido)}
              parte={parte(t.indemnizado_perdido)}
              detalle="indemnizados, siniestros, incautados"
              color={COLOR.indemnizado_perdido}
              monto={valorDelGrupo(p.dinero, 'indemnizado_perdido')}
              alAbrir={enPeriodo('Indemnizado o perdido', ['indemnizado_perdido'])}
            />
            {t.sin_estado > 0 && (
              <Indicador
                titulo="Sin clasificar"
                valor={numero(t.sin_estado)}
                parte={parte(t.sin_estado)}
                detalle="estados sin grupo (revísalos en Estados)"
                clase="texto-mal"
                color={COLOR.sin_estado}
                alAbrir={enPeriodo('Sin clasificar', ['sin_estado'])}
              />
            )}
            <Indicador
              titulo="Duplicados"
              valor={numero(p.duplicados.pedidos)}
              parte={parte(p.duplicados.pedidos)}
              detalle={`${numero(p.duplicados.clientes)} ${p.duplicados.clientes === 1 ? 'cliente' : 'clientes'} con más de un pedido`}
              clase={p.duplicados.pedidos ? 'texto-mal' : undefined}
            />
            {p.valor_entregado && (
              <Indicador
                titulo="Valor entregado"
                valor={
                  p.valor_entregado.length ? (
                    p.valor_entregado.map((v) => (
                      <span key={v.moneda} className="monto">
                        {dinero(v.total, v.moneda)}
                        {p.valor_entregado && p.valor_entregado.length > 1 && <> <em>{v.moneda}</em></>}
                      </span>
                    ))
                  ) : (
                    '—'
                  )
                }
                detalle="suma de pedidos entregados"
              />
            )}
          </div>

          {p.dinero && p.dinero.length > 0 && (
            <>
              <h3 className="parte">Dinero del periodo</h3>
              <p className="pequeno">
                De los confirmados (lo que avanzó). La ganancia es lo que deja un pedido si se entrega: la exacta de Dropi cuando ya llegó su
                detalle y, mientras tanto, la estimada (total − costo del producto − flete).
              </p>
              <DineroDelPeriodoTarjetas dinero={p.dinero} />
            </>
          )}

          <h3 className="parte">Pedidos por día y estado</h3>
          <div className="tarjeta">
            {t.total === 0 ? (
              <p className="vacio">No hay pedidos en estas fechas.</p>
            ) : (
              <GraficoApilado
                titulo="Pedidos creados por día y grupo"
                series={SERIES}
                desde={p.desde}
                hasta={p.hasta}
                dias={dias}
                nota={t.indemnizado_perdido + t.sin_estado > 0 ? 'Otros: indemnizado o perdido y sin clasificar.' : undefined}
              />
            )}
            {p.dias.length > 0 && (
              <details className="numeros">
                <summary>Ver los números de cada día</summary>
                <Desplazable etiqueta="Pedidos creados por día y grupo">
                  <table className="tabla">
                    <caption className="oculto">Pedidos creados por día y grupo</caption>
                    <thead>
                      <tr>
                        <th scope="col">Día</th>
                        <th scope="col" className="numero">
                          Pedidos
                        </th>
                        {GRUPOS.map((g) => (
                          <th key={g.clave} scope="col" className="numero">
                            {g.texto}
                          </th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      {[...p.dias].reverse().map((d) => (
                        <tr key={d.fecha}>
                          <th scope="row" className="sin-salto">
                            {dia(d.fecha)}
                          </th>
                          <td className="numero">{numero(d.grupos.total)}</td>
                          {GRUPOS.map((g) => (
                            <td key={g.clave} className="numero">
                              {numero(d.grupos[g.clave])}
                            </td>
                          ))}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </Desplazable>
              </details>
            )}
          </div>

          {p.dias.length > 0 && (
            <>
              <h3 className="parte">Comportamiento diario</h3>
              <ComportamientoDiario desde={p.desde} hasta={p.hasta} dias={p.dias} />
            </>
          )}

          {p.dinero && (
            <>
              <h3 className="parte">Rentabilidad por producto</h3>
              <RentabilidadPorProducto rango={{ desde: p.desde, hasta: p.hasta }} />
            </>
          )}

          <h3 className="parte">Por transportadora</h3>
          {p.transportadoras.length === 0 ? (
            <p className="vacio">No hay pedidos en estas fechas.</p>
          ) : (
            <Desplazable etiqueta="Pedidos por transportadora" clase="tarjeta">
              <table className="tabla">
                <caption className="oculto">Pedidos por transportadora</caption>
                <thead>
                  <tr>
                    <th scope="col">Transportadora</th>
                    <EncabezadosDeGrupos />
                  </tr>
                </thead>
                <tbody>
                  {p.transportadoras.map((tr) => (
                    <tr key={tr.nombre}>
                      <th scope="row">{tr.nombre}</th>
                      <CeldasDeGrupos g={tr.grupos} />
                    </tr>
                  ))}
                </tbody>
              </table>
            </Desplazable>
          )}

          <h3 className="parte">Por ciudad</h3>
          <Ciudades periodo={p} />

          <h3 className="parte">Transportadoras por ciudad</h3>
          <RendimientoPorCiudad rango={{ desde: p.desde, hasta: p.hasta }} />

          <h3 className="parte">Pedidos duplicados en el periodo</h3>
          <p className="pequeno">
            Mismo cliente (mismo celular) con más de un pedido en las fechas elegidas. Toca el número para ver la
            ficha.
            {p.duplicados.sin_telefono > 0 &&
              ` ${numero(p.duplicados.sin_telefono)} ${p.duplicados.sin_telefono === 1 ? 'pedido no tiene' : 'pedidos no tienen'} un celular reconocible y no se pueden comparar.`}
          </p>
          <Duplicados periodo={p} />
        </div>
      )}
      {abierta && puede('ver_pedidos') && <ListaDePedidos titulo={abierta.titulo} filtro={abierta.filtro} alCerrar={() => setAbierta(null)} />}
    </section>
  );
}

function Duplicados({ periodo }: { periodo: TableroPeriodo }) {
  const { puede } = useEmpresa();
  const [ficha, setFicha] = useState<{ id: number; numero: number } | null>(null);
  const { lista, clientes } = periodo.duplicados;
  if (lista.length === 0) return <p className="vacio">No hay pedidos duplicados en estas fechas.</p>;
  return (
    <>
      <Desplazable etiqueta="Clientes con más de un pedido" clase="tarjeta">
        <table className="tabla">
          <caption className="oculto">Clientes con más de un pedido</caption>
          <thead>
            <tr>
              <th scope="col">Ciudad</th>
              <th scope="col" className="numero">
                Pedidos
              </th>
              <th scope="col">Número de pedido · fecha · estado</th>
              <th scope="col">Producto</th>
            </tr>
          </thead>
          <tbody>
            {lista.map((c) => (
              <tr key={c.pedidos[0]?.id}>
                <td>
                  {c.ciudad}
                  <div className="pequeno">{c.departamento}</div>
                </td>
                <td className="numero">
                  <strong>{c.pedidos.length}</strong>
                </td>
                <td>
                  {c.pedidos.map((pd) => (
                    <div key={pd.id} className="duplicado">
                      <button type="button" className="enlace" onClick={() => setFicha({ id: pd.id, numero: pd.id_externo })}>
                        #{pd.id_externo}
                      </button>{' '}
                      · <span className="sin-salto">{pd.fecha_hora}</span> ·{' '}
                      <span className={claseDeGrupo(pd.grupo as GrupoEstado)}>{pd.estado}</span>
                    </div>
                  ))}
                </td>
                <td className="pequeno">
                  {c.pedidos.map((pd) => (
                    <div key={pd.id} className="duplicado">
                      {pd.productos || '–'}
                    </div>
                  ))}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </Desplazable>
      {lista.length < clientes && (
        <p className="pequeno">
          Mostrando {numero(lista.length)} de {numero(clientes)}. Reduce el rango de fechas para ver el resto.
        </p>
      )}
      {ficha && <FichaPedido id={ficha.id} numero={ficha.numero} gestiona={puede('gestionar_pedidos')} alCerrar={() => setFicha(null)} />}
    </>
  );
}
