import { useMutation } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';

import { mensajeDeError } from '@compartido/api/cliente';
import { dia, fechaYHora } from '@compartido/formato/fecha';
import { Desplazable } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import { AsistenteDeCuenta, ResultadoDePrueba } from './AsistenteDeCuenta';
import {
  pedirSincronizacion,
  probarCuenta,
  useCuentas,
  useEjecuciones,
  useEstadoDeSincronizacion,
  type Conciliacion,
  type Cuenta,
  type EstadoDeCuenta,
  type TipoDeSincronizacion,
} from './consultas';
import { FormularioCuenta } from './FormularioCuenta';
import { TraerDeDropi } from './TraerDeDropi';

const ESTRATEGIAS: Record<string, string> = {
  pedidos: 'Pedidos pedidos',
  pendientes: 'Pendientes',
  nuevos: 'Nuevos',
  cambios: 'Cambios',
  conciliacion: 'Conciliación',
  historial: 'Historial',
  // DIN-03 · El pedido completo, para la ganancia exacta.
  detalle: 'Detalle (ganancia)',
};

const RESULTADOS: Record<string, { texto: string; clase: string }> = {
  en_curso: { texto: 'En curso', clase: 'insignia' },
  exitosa: { texto: 'Bien', clase: 'insignia bien' },
  parcial: { texto: 'Parcial: sigue en la próxima', clase: 'insignia alerta' },
  fallida: { texto: 'Falló', clase: 'insignia mal' },
};

/** Lo que impide sincronizar a una cuenta, si algo lo impide. */
function Detenida({ cuenta }: { cuenta: Pick<EstadoDeCuenta, 'activa' | 'token_rechazado_en' | 'pausada_hasta'> }) {
  if (!cuenta.activa) return <span className="insignia">Desactivada</span>;
  if (cuenta.token_rechazado_en) return <span className="insignia mal">Dropi rechazó el token</span>;
  if (cuenta.pausada_hasta && new Date(cuenta.pausada_hasta) > new Date()) {
    return <span className="insignia alerta">En pausa hasta {fechaYHora(cuenta.pausada_hasta)}</span>;
  }
  return null;
}

/** Conciliar o recargar el historial de una cuenta (solo administradores). */
function PedirDeCuenta({ cuenta }: { cuenta: EstadoDeCuenta }) {
  const pedir = useMutation({ mutationFn: (tipo: TipoDeSincronizacion) => pedirSincronizacion({ tipo, cuenta: cuenta.id }) });
  return (
    <>
      <div className="acciones">
        <button type="button" className="boton" disabled={pedir.isPending} onClick={() => pedir.mutate('conciliacion')}>
          Conciliar los últimos 7 días
        </button>
        {cuenta.historial_desde && (
          <button type="button" className="boton" disabled={pedir.isPending} onClick={() => pedir.mutate('historial')}>
            Recargar el historial
          </button>
        )}
      </div>
      <p className="pequeno" role="status">
        {pedir.isSuccess && 'Pedido: corre en la siguiente vuelta, sin frenar los pedidos de hoy.'}
        {pedir.error && mensajeDeError(pedir.error)}
      </p>
    </>
  );
}

/** DRO-09 · Las últimas vueltas de una cuenta: qué hizo, cuántas peticiones y qué trajo. */
function Ejecuciones({ cuenta }: { cuenta: number }) {
  const ejecuciones = useEjecuciones(cuenta);
  if (ejecuciones.isPending) return <p className="cargando">Cargando vueltas…</p>;
  if (ejecuciones.error) return <p className="aviso">{mensajeDeError(ejecuciones.error)}</p>;
  if (ejecuciones.data.length === 0) return <p className="vacio">Todavía no hay vueltas.</p>;
  return (
    <Desplazable etiqueta="Últimas vueltas">
      <table className="tabla" aria-label="Últimas vueltas">
        <thead>
          <tr>
            <th>Empezó</th>
            <th>Qué hizo</th>
            <th>Resultado</th>
            <th className="numero">Peticiones</th>
            <th className="numero">Recibidos</th>
            <th className="numero">Nuevos</th>
            <th className="numero">Cambiados</th>
            <th className="numero">Retirados</th>
          </tr>
        </thead>
        <tbody>
          {ejecuciones.data.map((e) => {
            const resultado = RESULTADOS[e.estado] ?? { texto: e.estado, clase: 'insignia' };
            return (
              <tr key={e.id}>
                <td>
                  {fechaYHora(e.iniciada_en)}
                  {e.solicitada && <div className="pequeno">Pedida por una persona</div>}
                </td>
                <td>{e.estrategias.map((x) => ESTRATEGIAS[x] ?? x).join(', ')}</td>
                <td>
                  <span className={resultado.clase}>{resultado.texto}</span>
                  {e.error && <div className="pequeno">{e.error}</div>}
                </td>
                <td className="numero">
                  {e.peticiones}
                  {e.esperas_por_limite > 0 && <div className="pequeno">{e.esperas_por_limite} esperas</div>}
                </td>
                <td className="numero">{e.pedidos_recibidos}</td>
                <td className="numero">{e.pedidos_nuevos}</td>
                <td className="numero">{e.pedidos_actualizados}</td>
                <td className="numero">{e.pedidos_retirados}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </Desplazable>
  );
}

/** DRO-04 y DRO-08 · Lo que encontró la conciliación cada día: si Dropi y la plataforma coinciden. */
function Conciliaciones({ conciliaciones, nombres }: { conciliaciones: Conciliacion[]; nombres: Map<number, string> }) {
  if (conciliaciones.length === 0) return null;
  return (
    <section aria-labelledby="titulo-conciliacion">
      <h3 id="titulo-conciliacion">Conciliación por día</h3>
      <p className="pequeno">
        Cada noche se recorren los 7 días anteriores (y 3 más viejos que rotan): lo que faltaba se trae y lo que Dropi
        borró se retira.
      </p>
      <Desplazable etiqueta="Conciliación por día">
        <table className="tabla" aria-label="Conciliación por día">
          <thead>
            <tr>
              <th>Día</th>
              <th>Cuenta</th>
              <th className="numero">En Dropi</th>
              <th className="numero">Aquí</th>
              <th>Resultado</th>
            </tr>
          </thead>
          <tbody>
            {conciliaciones.map((k) => (
              <tr key={`${k.cuenta}-${k.dia}`}>
                <td>{dia(k.dia)}</td>
                <td>{nombres.get(k.cuenta) ?? `#${k.cuenta}`}</td>
                <td className="numero">{k.en_dropi}</td>
                <td className="numero">{k.guardados}</td>
                <td>
                  {k.nuevos === 0 && k.retirados === 0 ? (
                    <span className="insignia bien">Sin diferencias</span>
                  ) : (
                    <span className="insignia alerta">
                      {[k.nuevos > 0 && `${k.nuevos} traídos`, k.retirados > 0 && `${k.retirados} retirados`].filter(Boolean).join(' · ')}
                    </span>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </Desplazable>
    </section>
  );
}

/** DRO-09 · El estado de la sincronización de cada cuenta, para quien ve o gestiona pedidos. */
function Sincronizacion({ administra }: { administra: boolean }) {
  const estado = useEstadoDeSincronizacion();
  const [vueltas, setVueltas] = useState<number | null>(null);
  const cuentas = estado.data?.cuentas ?? [];
  const nombres = new Map(cuentas.map((c) => [c.id, c.nombre]));
  return (
    <section aria-labelledby="titulo-sincronizacion">
      <div className="encabezado-seccion">
        <h2 id="titulo-sincronizacion">Sincronización con Dropi</h2>
        <TraerDeDropi />
      </div>
      {estado.isPending && <p className="cargando">Cargando…</p>}
      {estado.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(estado.error)}
        </div>
      )}
      {estado.data && cuentas.length === 0 && (
        <p className="vacio">
          {administra ? 'Todavía no hay cuentas de Dropi: conecta la primera abajo.' : 'La empresa todavía no tiene cuentas de Dropi.'}
        </p>
      )}
      <ul className="lista" aria-label="Estado de las cuentas">
        {cuentas.map((c) => (
          <li key={c.id} className="tarjeta" aria-label={c.nombre}>
            <div className="fila">
              <span className="nombre">{c.nombre}</span>
              <span className="pequeno">{c.pais}</span>
              {c.sincronizando && <span className="insignia">Sincronizando…</span>}
              <Detenida cuenta={c} />
            </div>
            <div className="pequeno">
              Pendientes: {fechaYHora(c.pendientes_en)} · Nuevos: {fechaYHora(c.nuevos_en)} · Cambios: {fechaYHora(c.cambios_en)} ·
              Conciliación: {fechaYHora(c.conciliacion_en)}
              {c.conciliacion_pendiente > 0 && ` (faltan ${c.conciliacion_pendiente} días)`}
            </div>
            {c.historial_desde && (
              <div className="pequeno">
                Historial desde el {dia(c.historial_desde)}:{' '}
                {c.historial_completo_en
                  ? `completo (${fechaYHora(c.historial_completo_en)}).`
                  : `trayendo, va en el ${dia(c.historial_cursor)}.`}
              </div>
            )}
            {c.detalles_pendientes > 0 && (
              <div className="pequeno">
                {c.detalles_pendientes} {c.detalles_pendientes === 1 ? 'pedido espera' : 'pedidos esperan'} su detalle de Dropi: mientras
                tanto, los reportes usan la ganancia estimada si no tienen la exacta y los tiempos que se alcanzaron a ver.
              </div>
            )}
            {c.fallos_seguidos > 0 && c.ultimo_error && (
              <div className="pequeno">
                {c.fallos_seguidos} {c.fallos_seguidos === 1 ? 'falla' : 'fallas seguidas'}: {c.ultimo_error}
              </div>
            )}
            {administra && <PedirDeCuenta cuenta={c} />}
            <div className="acciones">
              <button type="button" className="boton" aria-expanded={vueltas === c.id}
                onClick={() => setVueltas(vueltas === c.id ? null : c.id)}>
                {vueltas === c.id ? 'Ocultar vueltas' : 'Ver últimas vueltas'}
              </button>
            </div>
            {vueltas === c.id && <Ejecuciones cuenta={c.id} />}
          </li>
        ))}
      </ul>
      <Conciliaciones conciliaciones={estado.data?.conciliaciones ?? []} nombres={nombres} />
    </section>
  );
}

/** Una cuenta en la lista del administrador, con su prueba. */
function TarjetaDeCuenta({ cuenta, alEditar }: { cuenta: Cuenta; alEditar: () => void }) {
  const probar = useMutation({ mutationFn: () => probarCuenta(cuenta.id) });
  return (
    <li className="tarjeta" aria-label={cuenta.nombre}>
      <div className="fila">
        <span className="nombre">{cuenta.nombre}</span>
        <Detenida cuenta={cuenta} />
      </div>
      <div className="pequeno">
        {cuenta.pais} · {cuenta.moneda} · hora de {cuenta.zona_horaria} · token ••••{cuenta.token_final}
      </div>
      {cuenta.prueba ? (
        <div className="pequeno">
          Última prueba ({fechaYHora(cuenta.prueba.en)}):{' '}
          {cuenta.prueba.ok ? <span className="insignia bien">Conexión correcta</span> : cuenta.prueba.detalle}
        </div>
      ) : (
        <ResultadoDePrueba cuenta={cuenta} />
      )}
      <div className="acciones">
        <button type="button" className="boton" onClick={alEditar}>
          Editar
        </button>
        <button type="button" className="boton" disabled={probar.isPending} onClick={() => probar.mutate()}>
          Probar el token
        </button>
      </div>
      <p className="pequeno" role="status">
        {probar.isSuccess && 'Probando: el resultado aparece aquí en unos segundos.'}
        {probar.error && mensajeDeError(probar.error)}
      </p>
    </li>
  );
}

/** DRO-01, DRO-02 y DRO-14 · Las cuentas de Dropi de la empresa (solo administradores). */
function Cuentas() {
  const cuentas = useCuentas(true);
  const [conectando, setConectando] = useState(false);
  const [editando, setEditando] = useState<Cuenta | null>(null);
  return (
    <section aria-labelledby="titulo-cuentas">
      <div className="encabezado-seccion">
        <h2 id="titulo-cuentas">Cuentas de Dropi</h2>
        <button type="button" className="boton primario" onClick={() => setConectando(true)}>
          Conectar cuenta
        </button>
      </div>
      <p className="pequeno">
        Cada cuenta trae sus pedidos con su token de integración, en la moneda y la hora de su país. Los estados que
        llegan se clasifican en <Link to="/app/estados">Estados de Dropi</Link>.
      </p>
      {cuentas.isPending && <p className="cargando">Cargando cuentas…</p>}
      {cuentas.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(cuentas.error)}
        </div>
      )}
      <ul className="lista" aria-label="Cuentas de Dropi">
        {(cuentas.data ?? []).map((c) => (
          <TarjetaDeCuenta key={c.id} cuenta={c} alEditar={() => setEditando(c)} />
        ))}
      </ul>
      {conectando && <AsistenteDeCuenta alCerrar={() => setConectando(false)} />}
      {editando && <FormularioCuenta cuenta={editando} alCerrar={() => setEditando(null)} />}
    </section>
  );
}

/** La sincronización con Dropi: su estado para quien ve o gestiona pedidos, y las cuentas para el
 * administrador. */
export function PaginaDropi() {
  const { puede, esAdministrador } = useEmpresa();
  const vePedidos = puede('ver_pedidos') || puede('gestionar_pedidos');
  if (!vePedidos && !esAdministrador) {
    return <p className="aviso">Necesitas ver o gestionar pedidos para ver la sincronización con Dropi.</p>;
  }
  return (
    <>
      {vePedidos && <Sincronizacion administra={esAdministrador} />}
      {esAdministrador && <Cuentas />}
    </>
  );
}
