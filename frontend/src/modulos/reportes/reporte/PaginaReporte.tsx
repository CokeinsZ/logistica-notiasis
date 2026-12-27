import { useMutation } from '@tanstack/react-query';
import { useEffect, useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { Campo, Mensaje } from '@compartido/ui';
import { useEmpresa, useTienda } from '@modulos/cascaron';

import { descargarReporte, useReporte, type Esperado } from '../consultas';
import { ComportamientoDiario, DineroAhoraMismo, DineroDelPeriodoTarjetas } from '../DineroDelTablero';
import { porcentajeDe } from '../formato';
import { errorDePorcentaje, leerNumero } from '../numeros';
import { ATAJOS_CALCULADORA, enOrden, resolver, textoDeRango, type Eleccion } from '../rangos';
import { SelectorDeRango } from '../SelectorDeRango';
import { TablaDeMotivos } from '../TablaDeMotivos';
import { CostosDelMes } from './CostosDelMes';
import { PedidosPorDia, PedidosPorGrupo } from './PedidosDelPeriodo';
import { ProyeccionYCaja } from './ProyeccionYCaja';

/** El porcentaje escrito, o `undefined` si está vacío o mal escrito (entonces, el real de cada moneda). */
function porcentajeEscrito(texto: string): number | undefined {
  return errorDePorcentaje(texto) ? undefined : (leerNumero(texto) ?? undefined);
}

/** Mientras se ve el reporte, el título de la pestaña: el navegador lo propone como nombre del PDF. */
function useTituloDelDocumento(titulo: string | undefined) {
  useEffect(() => {
    if (!titulo) return;
    const anterior = document.title;
    document.title = titulo;
    return () => {
      document.title = anterior;
    };
  }, [titulo]);
}

/** CAJ-01 a CAJ-03, CAJ-05 y CAJ-06 · El reporte del periodo (fase 14, lo que se toma de Optimux): los pedidos creados
 * en él, sus promedios, lo que no ha terminado con su proyección, la caja con los costos del mes, el comportamiento
 * diario y los motivos de cancelación. Se imprime o se guarda en PDF desde el navegador y se descarga en Excel. */
export function PaginaReporte() {
  const { empresa, puede, esAdministrador } = useEmpresa();
  const { tienda } = useTienda();
  const [eleccion, setEleccion] = useState<Eleccion>({ clave: 'mes' });
  const [hoy, setHoy] = useState<string | undefined>(undefined);
  const [confirmacion, setConfirmacion] = useState('');
  const [devolucion, setDevolucion] = useState('');
  const [costosAbiertos, setCostosAbiertos] = useState(false);
  const rango = hoy ? resolver(eleccion, hoy) : {};
  const enOrdenRango = enOrden(rango);
  const esperado: Esperado = { confirmacion: porcentajeEscrito(confirmacion), devolucion: porcentajeEscrito(devolucion) };

  const consulta = useReporte(rango, esperado, enOrdenRango);
  const r = consulta.data;
  useEffect(() => {
    if (r?.hoy) setHoy(r.hoy);
  }, [r?.hoy]);
  const excel = useMutation({ mutationFn: () => descargarReporte(rango, esperado) });
  // La primera respuesta (sin fechas) solo trae el día de la empresa: se espera la del periodo elegido.
  const listo = r && hoy && r.desde === rango.desde && r.hasta === rango.hasta ? r : undefined;
  const deQuien = listo?.tienda ?? tienda?.nombre ?? 'Todas las tiendas';
  useTituloDelDocumento(listo && `Reporte ${deQuien} ${listo.desde} a ${listo.hasta}`);

  const monedas = listo?.dinero ?? undefined;
  const periodo = monedas?.map((d) => d.periodo);
  // Con una sola moneda se ve de dónde sale el % que se usa si no se escribe otro.
  const real = monedas?.length === 1 ? monedas[0].real : undefined;
  const cancelaciones = listo?.cancelaciones;

  return (
    <section aria-labelledby="titulo-reporte" className="reportes reporte">
      <div className="encabezado-seccion">
        <h2 id="titulo-reporte">Reporte</h2>
        <div className="acciones no-imprimir">
          {esAdministrador && hoy && (
            <button type="button" className="boton" onClick={() => setCostosAbiertos(true)}>
              Costos del mes
            </button>
          )}
          {puede('exportar') && (
            <button type="button" className="boton" disabled={excel.isPending || !listo} onClick={() => excel.mutate()}>
              Descargar Excel
            </button>
          )}
          <button type="button" className="boton primario" disabled={!listo || consulta.isPlaceholderData} onClick={() => window.print()}>
            Imprimir o guardar en PDF
          </button>
        </div>
      </div>
      <div className="no-imprimir">
        <SelectorDeRango etiqueta="Periodo del reporte" atajos={ATAJOS_CALCULADORA} eleccion={eleccion} hoy={hoy} conMes porOmision="mes" alCambiar={setEleccion} />
        {!enOrdenRango && <p className="aviso">La fecha «Desde» tiene que ir antes de «Hasta».</p>}
        {puede('ver_valores') && (
          <div className="calculadora-campos" role="group" aria-label="Lo que se espera">
            <Campo
              etiqueta="% de confirmación esperado"
              ayuda={`De los pendientes. Vacío: el de hasta ahora${real ? ` (${porcentajeDe(real.confirmacion ?? null)})` : ''}.`}
              inputMode="decimal"
              autoComplete="off"
              value={confirmacion}
              error={errorDePorcentaje(confirmacion)}
              onChange={(e) => setConfirmacion(e.target.value)}
            />
            <Campo
              etiqueta="% de devolución esperado"
              ayuda={`De los confirmados. Vacío: el de hasta ahora${real ? ` (${porcentajeDe(real.devolucion ?? null)})` : ''}.`}
              inputMode="decimal"
              autoComplete="off"
              value={devolucion}
              error={errorDePorcentaje(devolucion)}
              onChange={(e) => setDevolucion(e.target.value)}
            />
          </div>
        )}
        <Mensaje error={excel.error} />
      </div>
      {consulta.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(consulta.error)}
        </div>
      )}
      {!listo && !consulta.error && enOrdenRango && <p className="cargando">Cargando…</p>}
      {listo && (
        <div className={consulta.isPlaceholderData ? 'recargando' : undefined}>
          <p>
            <strong>
              {empresa?.nombre} · {deQuien}
            </strong>
            <br />
            Pedidos creados {textoDeRango({ desde: listo.desde, hasta: listo.hasta })}.
          </p>
          <PedidosPorGrupo total={listo.total} dinero={periodo} />

          {monedas && monedas.length > 0 && periodo && (
            <>
              <h3 className="parte">Promedios</h3>
              <DineroDelPeriodoTarjetas dinero={periodo} />
              <h3 className="parte">Sin terminar</h3>
              <DineroAhoraMismo dinero={monedas.map((d) => d.sin_terminar)} etiqueta="Dinero sin terminar" />
              {monedas.map((d) => (
                <ProyeccionYCaja key={d.moneda} d={d} varias={monedas.length > 1} />
              ))}
            </>
          )}

          <h3 className="parte">Comportamiento diario</h3>
          <ComportamientoDiario desde={listo.desde} hasta={listo.hasta} dias={listo.dias} />
          {listo.dias.length > 0 && <PedidosPorDia dias={listo.dias} total={listo.total} />}

          {cancelaciones && (
            <>
              <h3 className="parte">Motivos de cancelación</h3>
              {cancelaciones.cancelados === 0 ? (
                <p className="vacio">Ningún pedido cancelado por el equipo en estos días.</p>
              ) : (
                <>
                  <p className="pequeno">
                    Los pedidos que el equipo canceló en estos días, sin importar cuándo se crearon: por eso no suman lo mismo que los cancelados
                    de arriba.
                  </p>
                  <TablaDeMotivos
                    titulo="Motivos de cancelación del periodo"
                    motivos={cancelaciones.motivos}
                    total={cancelaciones.cancelados}
                    conValor={monedas !== undefined}
                  />
                </>
              )}
            </>
          )}
        </div>
      )}
      {costosAbiertos && hoy && (
        <CostosDelMes inicial={(rango.hasta ?? hoy).slice(0, 7)} hoy={hoy} alCerrar={() => setCostosAbiertos(false)} />
      )}
    </section>
  );
}
