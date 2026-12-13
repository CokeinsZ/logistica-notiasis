import { useMemo, useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { dia } from '@compartido/formato/fecha';
import { normalizar } from '@compartido/formato/texto';
import { Desplazable } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import { useCortes, useDesempeno, useDesempenoHoy, type Cifras, type CifrasDelDia, type Desempeno, type DesempenoHoy } from './consultas';
import { Cortes, HorasDeLosCortes } from './Cortes';
import { EfectividadReal } from './EfectividadReal';
import { numero, porcentaje } from './formato';
import { GraficoApilado, type Serie } from './GraficoApilado';
import { MotivosDeCancelacion } from './MotivosDeCancelacion';
import { ATAJOS_DESEMPENO, enOrden, resolver, textoDeRango, type Eleccion } from './rangos';
import { SelectorDeRango } from './SelectorDeRango';

/** De abajo hacia arriba (validado con la paleta): confirmados, gestionados y cancelados. El naranja de cancelados
 * es el mismo del tablero. */
const SERIES: Serie[] = [
  { clave: 'confirmados', texto: 'Confirmados', color: 'var(--serie-entregado)' },
  { clave: 'gestionados', texto: 'Gestionados', color: 'var(--serie-en-camino)' },
  { clave: 'cancelados', texto: 'Cancelados', color: 'var(--serie-cancelado)' },
];

const FRANJAS = ['Hasta las 12:00', '12:00 – 18:00', '18:00 – cierre'];

const CERO: Cifras = { gestionados: 0, confirmados: 0, cancelados: 0, total: 0 };
const DIA_EN_CERO: CifrasDelDia = { ...CERO, franjas: [CERO, CERO, CERO] };

interface Persona {
  id: number;
  nombre: string;
}

/** Quienes confirman y quienes tienen resultados hoy o en el periodo, por nombre. */
function personasDe(hoy: DesempenoHoy | undefined, dias: Desempeno | undefined): Persona[] {
  const todas = new Map<number, Persona>();
  for (const p of [...(hoy?.personas ?? []), ...(dias?.personas ?? [])]) {
    if (!todas.has(p.id)) todas.set(p.id, { id: p.id, nombre: p.nombre || 'Persona sin nombre' });
  }
  return [...todas.values()].sort((a, b) => normalizar(a.nombre).localeCompare(normalizar(b.nombre)) || a.id - b.id);
}

/** REP-05, REP-06, REP-07, COR-01 a COR-03, CFG-02 · El desempeño del equipo y de cada persona («Ver a»): lo de hoy
 * y por franja (sin compararlo con ayer), día por día con el gráfico y lo «sin marcar», la efectividad real de cada
 * persona, los motivos de cancelación del equipo por producto, los cortes y sus horas. Reemplaza la pestaña Cortes del sistema anterior (ahí solo la veía el administrador; aquí, quien tiene
 * `ver_desempeno`). */
export function PaginaDesempeno() {
  const { esAdministrador } = useEmpresa();
  const hoyR = useDesempenoHoy();
  const [ver, setVer] = useState<number | null>(null);
  const [eleccion, setEleccion] = useState<Eleccion>({ clave: '7' });
  const [hoyConocido, setHoyConocido] = useState<string>();
  const hoy = hoyR.data?.hoy ?? hoyConocido;
  if (hoy && hoy !== hoyConocido) setHoyConocido(hoy);
  const rango = hoy ? resolver(eleccion, hoy) : {};
  const listo = hoy !== undefined && enOrden(rango);
  const diasR = useDesempeno(rango, listo);
  const cortesR = useCortes(rango, listo);

  const personas = personasDe(hoyR.data, diasR.data);
  // Si la persona elegida ya no está (otro periodo), se vuelve al equipo, como antes.
  const elegida = ver !== null && personas.some((p) => p.id === ver) ? ver : null;

  const h = hoyR.data;
  const deHoy: CifrasDelDia | null = h
    ? elegida === null
      ? h.equipo
      : (h.por_persona.find((p) => p.usuario_id === elegida)?.hoy ?? DIA_EN_CERO)
    : null;

  const d = diasR.data;
  const cifrasDelDia = (x: Desempeno['dias'][number]): Cifras =>
    elegida === null ? x.equipo : (x.por_persona.find((p) => p.usuario_id === elegida) ?? CERO);
  const delGrafico = useMemo(
    () =>
      (d?.dias ?? []).map((x) => {
        const c = elegida === null ? x.equipo : (x.por_persona.find((p) => p.usuario_id === elegida) ?? CERO);
        return { fecha: x.fecha, valores: { confirmados: c.confirmados, gestionados: c.gestionados, cancelados: c.cancelados } };
      }),
    [d, elegida],
  );

  return (
    <section aria-labelledby="titulo-desempeno" className="reportes">
      <div className="encabezado-seccion">
        <h2 id="titulo-desempeno">Desempeño</h2>
      </div>
      {hoyR.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(hoyR.error)}
        </div>
      )}
      {hoyR.isPending && <p className="cargando">Cargando…</p>}
      {h && deHoy && (
        <div className="tarjeta">
          <p className="pequeno">
            {dia(h.hoy)} hasta las {h.hora}
          </p>
          <div className="chips ver-a" role="group" aria-label="Ver a">
            <span className="pequeno">Ver a</span>
            <button type="button" className="chip" aria-pressed={elegida === null} onClick={() => setVer(null)}>
              Equipo
            </button>
            {personas.map((p) => (
              <button key={p.id} type="button" className="chip" aria-pressed={elegida === p.id} onClick={() => setVer(p.id)}>
                {p.nombre}
              </button>
            ))}
          </div>
          <div className={hoyR.isPlaceholderData ? 'indicadores recargando' : 'indicadores'} role="group" aria-label="Hoy">
            <div className="indicador">
              <span className="indicador-titulo">Gestionados</span>
              <strong>{numero(deHoy.gestionados)}</strong>
            </div>
            <div className="indicador">
              <span className="indicador-titulo">Confirmados</span>
              <strong className="texto-bien">{numero(deHoy.confirmados)}</strong>
            </div>
            <div className="indicador">
              <span className="indicador-titulo">Cancelados</span>
              <strong className="texto-mal">{numero(deHoy.cancelados)}</strong>
            </div>
            <div className="indicador">
              <span className="indicador-titulo">Total trabajados</span>
              <strong>{numero(deHoy.total)}</strong>
            </div>
          </div>
          <p className="pequeno">
            Cada pedido cuenta una sola vez por día, en su mejor resultado. <strong>Gestionados</strong> = le mandó aviso 1,
            aviso 2 o lo programó y sigue pendiente. <strong>Confirmados</strong> y <strong>Cancelados</strong> = tocó ese botón.
          </p>
          <h3 className="sub">Por franja del día</h3>
          <Desplazable etiqueta="Hoy por franja del día">
            <table className="tabla">
              <caption className="oculto">Hoy por franja del día</caption>
              <thead>
                <tr>
                  <th scope="col">Franja</th>
                  <th scope="col" className="numero">
                    Gestionados
                  </th>
                  <th scope="col" className="numero">
                    Confirmados
                  </th>
                  <th scope="col" className="numero">
                    Cancelados
                  </th>
                </tr>
              </thead>
              <tbody>
                {FRANJAS.map((texto, i) => {
                  const franja = deHoy.franjas[i] ?? CERO;
                  return (
                    <tr key={texto}>
                      <th scope="row">{texto}</th>
                      {(['gestionados', 'confirmados', 'cancelados'] as const).map((clave) => (
                        <td key={clave} className="numero">
                          {numero(franja[clave])}
                        </td>
                      ))}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </Desplazable>
        </div>
      )}

      <h3 className="parte">Por día</h3>
      <SelectorDeRango etiqueta="Días del desempeño, la efectividad, los motivos y los cortes" atajos={ATAJOS_DESEMPENO} eleccion={eleccion} hoy={hoy} porOmision="7" alCambiar={setEleccion} />
      {!enOrden(rango) && <p className="aviso">La fecha «Desde» tiene que ir antes de «Hasta».</p>}
      {diasR.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(diasR.error)}
        </div>
      )}
      {diasR.isPending && listo && <p className="cargando">Cargando…</p>}
      {d && (
        <div className={diasR.isPlaceholderData ? 'recargando' : undefined}>
          <p className="pequeno">
            {textoDeRango({ desde: d.desde, hasta: d.hasta }).replace(/^./, (l) => l.toUpperCase())}. «Sin marcar» = salieron de
            pendiente en Dropi sin que nadie tocara el botón.
          </p>
          <div className="tarjeta">
            <GraficoApilado titulo="Pedidos trabajados por día" series={SERIES} desde={d.desde} hasta={d.hasta} dias={delGrafico} />
          </div>
          <Desplazable etiqueta="Desempeño por día" clase="tarjeta">
            <table className="tabla">
              <caption className="oculto">Desempeño por día</caption>
              <thead>
                <tr>
                  <th scope="col">Día</th>
                  <th scope="col" className="numero">
                    Gestionados
                  </th>
                  <th scope="col" className="numero">
                    Confirmados
                  </th>
                  <th scope="col" className="numero">
                    Cancelados
                  </th>
                  <th scope="col" className="numero">
                    Total
                  </th>
                  <th scope="col" className="numero">
                    % confirmación
                  </th>
                  {elegida === null && (
                    <th scope="col" className="numero">
                      Sin marcar (conf. / canc.)
                    </th>
                  )}
                </tr>
              </thead>
              <tbody>
                {d.dias.map((x) => {
                  const c = cifrasDelDia(x);
                  return (
                    <tr key={x.fecha}>
                      <th scope="row" className="sin-salto">
                        {dia(x.fecha)}
                      </th>
                      <td className="numero">{numero(c.gestionados)}</td>
                      <td className="numero texto-bien">{numero(c.confirmados)}</td>
                      <td className="numero texto-mal">{numero(c.cancelados)}</td>
                      <td className="numero">
                        <strong>{numero(c.total)}</strong>
                      </td>
                      <td className="numero">{porcentaje(c.confirmados, c.confirmados + c.cancelados)}</td>
                      {elegida === null && (
                        <td className="numero pequeno">
                          {numero(x.sin_marcar.confirmados)} / {numero(x.sin_marcar.cancelados)}
                        </td>
                      )}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </Desplazable>
        </div>
      )}

      <EfectividadReal rango={rango} listo={listo} />

      <MotivosDeCancelacion rango={rango} listo={listo} />

      <h3 className="parte">Cortes</h3>
      {cortesR.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(cortesR.error)}
        </div>
      )}
      {cortesR.data && (
        <div className={cortesR.isPlaceholderData ? 'recargando' : undefined}>
          <Cortes cortes={cortesR.data.cortes} administrador={esAdministrador} />
        </div>
      )}
      <h3 className="parte">Horas de los cortes</h3>
      <HorasDeLosCortes administrador={esAdministrador} />
    </section>
  );
}
