import { useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { normalizar } from '@compartido/formato/texto';
import { Desplazable } from '@compartido/ui';
import { useTransportadoraDeLaLista } from '@modulos/envios';

import { useTransportadorasPorCiudad, type Rendimiento } from './consultas';
import { dias, numero, porcentaje } from './formato';
import type { Rango } from './rangos';

const COLUMNAS = 7;

function Fila({ t }: { t: Rendimiento }) {
  return (
    <tr>
      <th scope="row">{t.nombre}</th>
      <td className="numero">
        {porcentaje(t.entregados, t.terminados)}
        {t.terminados > 0 && <div className="pequeno">de {numero(t.terminados)}</div>}
      </td>
      <td className="numero">{numero(t.despachados)}</td>
      <td className="numero">{numero(t.entregados)}</td>
      <td className="numero">
        {numero(t.devueltos)}
        {t.perdidos > 0 && (
          <div className="pequeno">{t.perdidos === 1 ? 'y 1 perdido' : `y ${numero(t.perdidos)} perdidos`}</div>
        )}
      </td>
      <td className="numero">{numero(t.en_curso)}</td>
      <td className="numero">
        {t.dias_hasta_entregar == null ? '–' : dias(t.dias_hasta_entregar)}
        {t.entregas_medidas > 0 && <div className="pequeno">de {numero(t.entregas_medidas)}</div>}
      </td>
    </tr>
  );
}

/** ENV-10 · Cómo le fue a cada transportadora en cada ciudad con los pedidos creados en las fechas del tablero: los
 * que ya recogió, cuántos entregó y cuántos se devolvieron, la efectividad (entregados de los que terminaron) y la
 * mediana de los días hasta entregar. Se pide al abrirla. */
export function RendimientoPorCiudad({ rango }: { rango: Rango }) {
  const [abierto, setAbierto] = useState(false);
  const [texto, setTexto] = useState('');
  const consulta = useTransportadorasPorCiudad(rango, abierto);
  const deLaLista = useTransportadoraDeLaLista();
  const buscado = normalizar(texto);
  const todas = consulta.data?.ciudades ?? [];
  const ciudades = todas.filter((c) => !buscado || normalizar(`${c.ciudad} ${c.departamento}`).includes(buscado));

  return (
    <details className="numeros" onToggle={(e) => setAbierto(e.currentTarget.open)}>
      <summary>Ver cómo le fue a cada transportadora en cada ciudad</summary>
      <p className="pequeno">
        De los pedidos creados en estas fechas que la transportadora ya recogió. <b>En curso</b>: en camino, en
        oficina o con novedad. <b>Efectividad</b>: de los que terminaron (entregados, devueltos o perdidos), la parte
        entregada. <b>Días hasta entregar</b>: la mediana desde que salió hasta que se entregó, de los pedidos que la
        plataforma vio salir. Con fechas de un mes o más se ve mejor.
      </p>
      {consulta.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(consulta.error)}
        </div>
      )}
      {consulta.isPending && abierto && <p className="cargando">Cargando…</p>}
      {consulta.data && todas.length === 0 && (
        <p className="vacio">Ninguna transportadora ha recogido pedidos de estas fechas.</p>
      )}
      {todas.length > 0 && (
        <>
          <div className="buscador pequeno-buscador">
            <input
              type="search"
              value={texto}
              onChange={(e) => setTexto(e.target.value)}
              placeholder="Filtrar por ciudad…"
              aria-label="Filtrar por ciudad"
            />
          </div>
          {ciudades.length === 0 ? (
            <p className="vacio">No hay ciudades para mostrar.</p>
          ) : (
            <Desplazable etiqueta="Transportadoras por ciudad" clase="tarjeta">
              <table className="tabla">
                <caption className="oculto">Cómo le fue a cada transportadora en cada ciudad</caption>
                <thead>
                  <tr>
                    <th scope="col">Transportadora</th>
                    <th scope="col" className="numero">
                      Efectividad
                    </th>
                    <th scope="col" className="numero">
                      Despachados
                    </th>
                    <th scope="col" className="numero">
                      Entregados
                    </th>
                    <th scope="col" className="numero">
                      Devueltos
                    </th>
                    <th scope="col" className="numero">
                      En curso
                    </th>
                    <th scope="col" className="numero">
                      Días hasta entregar
                    </th>
                  </tr>
                </thead>
                {ciudades.map((c) => {
                  const lista = deLaLista(c.ciudad, c.municipio_id);
                  return (
                    <tbody key={`${c.ciudad}|${c.departamento}`}>
                      <tr className="grupo-de-filas">
                        <th scope="rowgroup" colSpan={COLUMNAS}>
                          {c.ciudad} <span className="pequeno">{c.departamento}</span>
                          {lista && <span className="pequeno"> · En tu lista: {lista}</span>}
                        </th>
                      </tr>
                      {c.transportadoras.map((t) => (
                        <Fila key={t.nombre} t={t} />
                      ))}
                    </tbody>
                  );
                })}
              </table>
            </Desplazable>
          )}
          {todas.length >= 60 && <p className="pequeno">Las 60 ciudades con más despachos de estas fechas.</p>}
        </>
      )}
    </details>
  );
}
