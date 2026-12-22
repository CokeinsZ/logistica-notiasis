import { useEffect, useState } from 'react';
import { Link } from 'react-router';

import { mensajeDeError } from '@compartido/api/cliente';
import { Desplazable } from '@compartido/ui';
import { useEmpresa, useTienda } from '@modulos/cascaron';

import {
  useAnalisisDeNovedades,
  type ConteoDeNovedades,
  type DesenlaceDeNovedades,
  type FiltroDeNovedades,
  type MotivoAnalizado,
  type NovedadesDeTransportadora,
} from './consultas';
import { numero, porcentaje } from './formato';
import { ATAJOS_CALCULADORA, enOrden, resolver, textoDeRango, type Eleccion } from './rangos';
import { SelectorDeRango } from './SelectorDeRango';

/** El valor de un motivo en el filtro: `r:` y su nombre, `otros` o `sin_texto`. */
function claveDeMotivo(m: MotivoAnalizado): string {
  return m.tipo === 'regla' ? `r:${m.nombre ?? ''}` : m.tipo;
}

function nombreDeMotivo(m: MotivoAnalizado): string {
  if (m.tipo === 'regla') return m.nombre ?? '';
  return m.tipo === 'otros' ? 'Otros (ninguna regla)' : 'Sin texto';
}

function filtroDe(transportadora: string, motivo: string): FiltroDeNovedades {
  const filtro: FiltroDeNovedades = {};
  if (transportadora) filtro.transportadora = transportadora;
  if (motivo.startsWith('r:')) filtro.motivo = motivo.slice(2);
  else if (motivo === 'otros' || motivo === 'sin_texto') filtro.sin_motivo = motivo;
  return filtro;
}

const totalDe = (d: DesenlaceDeNovedades) => d.entregados + d.devueltos + d.en_curso + d.perdidos;

/** Cómo terminaron unos pedidos, en una barra: entregados, en curso, devueltos y perdidos, con su texto. */
function BarraDeDesenlace({ d }: { d: DesenlaceDeNovedades }) {
  const total = totalDe(d);
  if (total === 0) return <span className="pequeno">–</span>;
  const partes = [
    { clave: 'entregado', valor: d.entregados, texto: 'entregados' },
    { clave: 'en-camino', valor: d.en_curso, texto: 'en curso' },
    { clave: 'devolucion', valor: d.devueltos, texto: 'devueltos' },
    { clave: 'otros', valor: d.perdidos, texto: 'perdidos' },
  ].filter((p) => p.valor > 0);
  const descripcion = partes.map((p) => `${numero(p.valor)} ${p.texto}`).join(', ');
  return (
    <span className="barra-apilada" role="img" aria-label={descripcion} title={descripcion}>
      {partes.map((p) => (
        <span key={p.clave} style={{ flexGrow: p.valor, background: `var(--serie-${p.clave})` }} />
      ))}
    </span>
  );
}

/** Con y sin solución, en una barra. */
function BarraDeSolucion({ c }: { c: ConteoDeNovedades }) {
  const con = totalDe(c.con_solucion);
  const sin = totalDe(c.sin_solucion);
  if (con + sin === 0) return <span className="pequeno">–</span>;
  const descripcion = `${numero(con)} con solución, ${numero(sin)} sin solución`;
  return (
    <span className="barra-con-texto">
      <span className="barra-apilada" role="img" aria-label={descripcion} title={descripcion}>
        {con > 0 && <span style={{ flexGrow: con, background: 'var(--serie-entregado)' }} />}
        {sin > 0 && <span style={{ flexGrow: sin, background: 'var(--serie-otros)' }} />}
      </span>
      <span className="pequeno">{porcentaje(con, con + sin)}</span>
    </span>
  );
}

/** Las columnas de cómo terminaron, en %, de los que pasaron por novedad. */
function Desenlace({ d }: { d: DesenlaceDeNovedades }) {
  const total = totalDe(d);
  return (
    <>
      <td className="numero">{porcentaje(d.entregados, total)}</td>
      <td className="numero">{porcentaje(d.devueltos, total)}</td>
      <td className="numero">{porcentaje(d.en_curso, total)}</td>
    </>
  );
}

/** Una tarjeta del resumen. `texto`: el valor es un nombre (una transportadora, un motivo), no un número. */
function Tarjeta({ titulo, valor, detalle, texto = false }: { titulo: string; valor: string; detalle?: string; texto?: boolean }) {
  return (
    <div className={texto ? 'indicador de-texto' : 'indicador'}>
      <span className="indicador-titulo">{titulo}</span>
      <strong>{valor}</strong>
      {detalle && <small>{detalle}</small>}
    </div>
  );
}

const plural = (n: number, uno: string, varios: string) => `${numero(n)} ${n === 1 ? uno : varios}`;

/** NOV-05 · Las tarjetas de resumen. */
function Resumen({ a }: { a: NonNullable<ReturnType<typeof useAnalisisDeNovedades>['data']> }) {
  const t = a.total;
  const mayor = a.transportadoras.find((x) => x.nombre === a.transportadora_con_mas);
  const motivo = a.motivos.find((m) => m.motivo.tipo === 'regla' && m.motivo.nombre === a.motivo_mas_repetido);
  const con = totalDe(t.con_solucion);
  return (
    <div className="indicadores" role="group" aria-label="Resumen de novedades">
      <Tarjeta
        titulo="Pasaron por novedad"
        valor={porcentaje(t.pedidos, a.enviados)}
        detalle={`${plural(t.pedidos, 'pedido', 'pedidos')} de ${plural(a.enviados, 'enviado', 'enviados')} · ${plural(t.novedades, 'novedad', 'novedades')}`}
      />
      <Tarjeta
        titulo="Transportadora con más novedades"
        texto
        valor={mayor?.nombre ?? '–'}
        detalle={mayor ? `${plural(mayor.conteo.pedidos, 'pedido', 'pedidos')} (${porcentaje(mayor.conteo.pedidos, mayor.enviados)} de sus enviados)` : undefined}
      />
      <Tarjeta titulo="Motivo más repetido" texto valor={motivo?.motivo.nombre ?? '–'} detalle={motivo ? plural(motivo.conteo.pedidos, 'pedido', 'pedidos') : undefined} />
      <Tarjeta titulo="Con solución" valor={porcentaje(con, t.pedidos)} detalle={`${plural(con, 'pedido', 'pedidos')}, en Dropi o en el seguimiento`} />
      <Tarjeta
        titulo="Recuperados"
        valor={porcentaje(t.desenlace.entregados, t.pedidos)}
        detalle={`${plural(t.desenlace.entregados, 'entregado', 'entregados')} después de la novedad`}
      />
    </div>
  );
}

/** NOV-04 · Cómo terminan los que pasaron por novedad: todos, con y sin solución, gestionados y sin gestión. */
function ComoTerminan({ t }: { t: ConteoDeNovedades }) {
  const filas: { titulo: string; d: DesenlaceDeNovedades }[] = [
    { titulo: 'Todos', d: t.desenlace },
    { titulo: 'Con solución', d: t.con_solucion },
    { titulo: 'Sin solución', d: t.sin_solucion },
    { titulo: 'Gestionados por el equipo', d: t.gestionados },
    { titulo: 'Sin gestión del equipo', d: t.sin_gestion },
  ];
  return (
    <Desplazable etiqueta="Cómo terminan" clase="tarjeta">
      <table className="tabla">
        <caption className="oculto">Cómo terminan los pedidos que pasaron por novedad</caption>
        <thead>
          <tr>
            <th scope="col">Pedidos</th>
            <th scope="col" className="numero">
              Cuántos
            </th>
            <th scope="col" className="numero">
              Recuperados
            </th>
            <th scope="col" className="numero">
              Devueltos
            </th>
            <th scope="col" className="numero">
              En curso
            </th>
            <th scope="col">Cómo van</th>
          </tr>
        </thead>
        <tbody>
          {filas.map((f) => (
            <tr key={f.titulo}>
              <th scope="row">{f.titulo}</th>
              <td className="numero">{numero(totalDe(f.d))}</td>
              <Desenlace d={f.d} />
              <td>
                <BarraDeDesenlace d={f.d} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </Desplazable>
  );
}

/** Una transportadora y, al abrirla, sus motivos (N7). */
function FilasDeTransportadora({ t, conNovedad }: { t: NovedadesDeTransportadora; conNovedad: number }) {
  const [abierta, setAbierta] = useState(false);
  const c = t.conteo;
  return (
    <>
      <tr>
        <th scope="row">
          {t.motivos.length > 0 ? (
            <button type="button" className="enlace" aria-expanded={abierta} onClick={() => setAbierta(!abierta)}>
              {abierta ? '▾' : '▸'} {t.nombre}
            </button>
          ) : (
            t.nombre
          )}
        </th>
        <td className="numero">{numero(t.enviados)}</td>
        <td className="numero">{numero(c.pedidos)}</td>
        <td className="numero">
          <strong>{porcentaje(c.pedidos, t.enviados)}</strong>
        </td>
        <td className="numero">{porcentaje(c.pedidos, conNovedad)}</td>
        <td>
          <BarraDeSolucion c={c} />
        </td>
        <Desenlace d={c.desenlace} />
      </tr>
      {abierta &&
        t.motivos.map((m) => (
          <tr key={claveDeMotivo(m.motivo)} className="subfila">
            <th scope="row">{nombreDeMotivo(m.motivo)}</th>
            <td className="numero" />
            <td className="numero">{numero(m.conteo.pedidos)}</td>
            <td className="numero" />
            <td className="numero">{porcentaje(m.conteo.pedidos, c.pedidos)}</td>
            <td>
              <BarraDeSolucion c={m.conteo} />
            </td>
            <Desenlace d={m.conteo.desenlace} />
          </tr>
        ))}
    </>
  );
}

/** NOV-02 y N7 · Por transportadora, con sus motivos, y la fila de totales. */
function PorTransportadora({ a }: { a: NonNullable<ReturnType<typeof useAnalisisDeNovedades>['data']> }) {
  return (
    <Desplazable etiqueta="Novedades por transportadora" clase="tarjeta">
      <table className="tabla novedades-por-transportadora">
        <caption className="oculto">Novedades por transportadora y motivo</caption>
        <thead>
          <tr>
            <th scope="col">Transportadora</th>
            <th scope="col" className="numero">
              Enviados
            </th>
            <th scope="col" className="numero">
              Con novedad
            </th>
            <th scope="col" className="numero">
              % de novedad
            </th>
            <th scope="col" className="numero">
              Participación
            </th>
            <th scope="col">Con solución</th>
            <th scope="col" className="numero">
              Recuperados
            </th>
            <th scope="col" className="numero">
              Devueltos
            </th>
            <th scope="col" className="numero">
              En curso
            </th>
          </tr>
        </thead>
        <tbody>
          {a.transportadoras.map((t) => (
            <FilasDeTransportadora key={t.nombre} t={t} conNovedad={a.total.pedidos} />
          ))}
        </tbody>
        <tfoot>
          <tr>
            <th scope="row">Total</th>
            <td className="numero">{numero(a.enviados)}</td>
            <td className="numero">{numero(a.total.pedidos)}</td>
            <td className="numero">
              <strong>{porcentaje(a.total.pedidos, a.enviados)}</strong>
            </td>
            <td className="numero">{a.total.pedidos > 0 ? '100%' : '–'}</td>
            <td>
              <BarraDeSolucion c={a.total} />
            </td>
            <Desenlace d={a.total.desenlace} />
          </tr>
        </tfoot>
      </table>
    </Desplazable>
  );
}

/** NOV-03 · Por motivo, de todas las transportadoras. */
function PorMotivo({ a }: { a: NonNullable<ReturnType<typeof useAnalisisDeNovedades>['data']> }) {
  return (
    <Desplazable etiqueta="Novedades por motivo" clase="tarjeta">
      <table className="tabla">
        <caption className="oculto">Novedades por motivo</caption>
        <thead>
          <tr>
            <th scope="col">Motivo</th>
            <th scope="col" className="numero">
              Pedidos
            </th>
            <th scope="col" className="numero">
              De los que pasaron por novedad
            </th>
            <th scope="col" className="numero">
              Novedades
            </th>
            <th scope="col">Con solución</th>
            <th scope="col" className="numero">
              Recuperados
            </th>
            <th scope="col" className="numero">
              Devueltos
            </th>
            <th scope="col" className="numero">
              En curso
            </th>
          </tr>
        </thead>
        <tbody>
          {a.motivos.map((m) => (
            <tr key={claveDeMotivo(m.motivo)}>
              <th scope="row">
                {nombreDeMotivo(m.motivo)}
                {m.motivo.tipo === 'regla' && m.motivo.nombre === a.motivo_mas_repetido && <span className="insignia">El más repetido</span>}
              </th>
              <td className="numero">{numero(m.conteo.pedidos)}</td>
              <td className="numero">{porcentaje(m.conteo.pedidos, a.total.pedidos)}</td>
              <td className="numero">{numero(m.conteo.novedades)}</td>
              <td>
                <BarraDeSolucion c={m.conteo} />
              </td>
              <Desenlace d={m.conteo.desenlace} />
            </tr>
          ))}
        </tbody>
      </table>
    </Desplazable>
  );
}

/** NOV-02 a NOV-05 · El análisis de novedades (fase 12, lo que se toma de Optimux): de los pedidos creados en el
 * periodo que la transportadora ya recogió, en la tienda de trabajo, cuántos pasaron por novedad, en qué
 * transportadora, por qué motivo, con o sin solución, si el equipo los gestionó y cómo terminaron. */
export function PaginaNovedades() {
  const { esAdministrador } = useEmpresa();
  const { tienda } = useTienda();
  const [eleccion, setEleccion] = useState<Eleccion>({ clave: '30' });
  const [hoy, setHoy] = useState<string | undefined>(undefined);
  const [transportadora, setTransportadora] = useState('');
  const [motivo, setMotivo] = useState('');
  const rango = hoy ? resolver(eleccion, hoy) : {};
  const enOrdenRango = enOrden(rango);
  const consulta = useAnalisisDeNovedades(rango, filtroDe(transportadora, motivo), enOrdenRango);
  const a = consulta.data;
  useEffect(() => {
    if (a?.hoy) setHoy(a.hoy);
  }, [a?.hoy]);
  // La primera respuesta (sin fechas) solo trae el día de la empresa: se espera la del periodo elegido.
  const delPeriodo = a && hoy && a.desde === rango.desde && a.hasta === rango.hasta ? a : undefined;
  const periodo = delPeriodo ? textoDeRango({ desde: delPeriodo.desde, hasta: delPeriodo.hasta }) : '';

  return (
    <section aria-labelledby="titulo-novedades" className="reportes novedades">
      <h2 id="titulo-novedades">Análisis de novedades</h2>
      <p className="pequeno">
        De los pedidos creados en el periodo que la transportadora ya recogió{tienda ? ` en ${tienda.nombre}` : ''}: cuántos pasaron por novedad, en
        qué transportadora, por qué motivo, si se solucionaron (en Dropi o en el seguimiento) y cómo terminaron.
      </p>
      <SelectorDeRango etiqueta="Periodo" atajos={ATAJOS_CALCULADORA} eleccion={eleccion} hoy={hoy} conMes porOmision="30" alCambiar={setEleccion} />
      {!enOrdenRango && <p className="aviso">La fecha «Desde» tiene que ir antes de «Hasta».</p>}
      {a && (
        <div className="filtros-de-novedades" role="group" aria-label="Filtros">
          <label>
            Transportadora
            <select value={transportadora} onChange={(e) => setTransportadora(e.target.value)}>
              <option value="">Todas</option>
              {a.transportadoras_disponibles.map((t) => (
                <option key={t} value={t}>
                  {t}
                </option>
              ))}
            </select>
          </label>
          <label>
            Motivo
            <select value={motivo} onChange={(e) => setMotivo(e.target.value)}>
              <option value="">Todos</option>
              {a.motivos_disponibles.map((m) => (
                <option key={claveDeMotivo(m)} value={claveDeMotivo(m)}>
                  {nombreDeMotivo(m)}
                </option>
              ))}
            </select>
          </label>
        </div>
      )}
      {consulta.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(consulta.error)}
        </div>
      )}
      {!delPeriodo && !consulta.error && enOrdenRango && <p className="cargando">Cargando…</p>}
      {delPeriodo && (
        <div className={consulta.isPlaceholderData ? 'recargando' : undefined}>
          {delPeriodo.enviados === 0 ? (
            <p className="vacio">Ninguna transportadora ha recogido pedidos creados {periodo}.</p>
          ) : (
            <>
              <Resumen a={delPeriodo} />
              <h3 className="parte">Cómo terminan</h3>
              {delPeriodo.total.pedidos === 0 ? (
                <p className="vacio">Ningún pedido pasó por novedad.</p>
              ) : (
                <ComoTerminan t={delPeriodo.total} />
              )}
              <h3 className="parte">Por transportadora</h3>
              <PorTransportadora a={delPeriodo} />
              {delPeriodo.motivos.length > 0 && (
                <>
                  <h3 className="parte">Por motivo</h3>
                  <PorMotivo a={delPeriodo} />
                </>
              )}
              <p className="pequeno">
                <b>% de novedad</b>: los que pasaron por novedad de los enviados. <b>Participación</b>: de todos los que pasaron por novedad (en un
                motivo, de los de su transportadora). <b>Con solución</b>: su última novedad se solucionó en Dropi («NOVEDAD SOLUCIONADA») o en el
                seguimiento («Solucionado»); si fue en los dos, cuenta una vez. <b>Recuperados</b>: entregados después de la novedad. Un pedido
                con novedades de dos motivos cuenta en los dos.
              </p>
              {esAdministrador && (
                <p className="pequeno">
                  Los motivos salen de lo que escribe la transportadora con las reglas de la empresa: <Link to="/app/motivos">ajústalas en Motivos</Link>.
                </p>
              )}
            </>
          )}
        </div>
      )}
    </section>
  );
}
