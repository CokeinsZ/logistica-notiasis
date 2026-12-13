import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';

import { api, datos, mensajeDeError } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';
import { fechaYHora } from '@compartido/formato/fecha';
import { normalizar } from '@compartido/formato/texto';
import { Campo, Desplazable } from '@compartido/ui';

type Operacion = components['schemas']['OperacionRespuesta'];
type Problema = components['schemas']['Problema'];
type Paso = components['schemas']['PasoDeRespaldoRespuesta'];
type Cuenta = components['schemas']['CuentaEnOperacionRespuesta'];
type Empresa = components['schemas']['EmpresaEnOperacionRespuesta'];

/** Con muchas empresas, la lista de problemas se recoge: primero van los graves. */
const PROBLEMAS_A_LA_VISTA = 5;

const numero = new Intl.NumberFormat('es-CO');

/** 52311 → «51 KB»; 7340032 → «7 MB». */
function tamano(bytes: number | null | undefined): string | null {
  if (bytes == null) return null;
  if (bytes < 1024 * 1024) return `${numero.format(Math.max(1, Math.round(bytes / 1024)))} KB`;
  return `${numero.format(Math.round((bytes / (1024 * 1024)) * 10) / 10)} MB`;
}

const ESTADOS_EMPRESA: Record<string, { texto: string; clase: string }> = {
  activa: { texto: 'Activa', clase: 'bien' },
  suspendida: { texto: 'Inhabilitada', clase: 'mal' },
  cerrada: { texto: 'Cerrada', clase: '' },
};

/** Un paso de los respaldos: cuándo salió bien por última vez y, si la última vez falló, por qué. */
function DatoDePaso({ paso, sinPaso, detalle }: { paso: Paso | null | undefined; sinPaso: string; detalle?: (p: Paso) => string | null }) {
  if (!paso) return <dd>{sinPaso}</dd>;
  const extra = detalle?.(paso);
  return (
    <dd>
      {paso.ultimo_ok ? fechaYHora(paso.ultimo_ok) : 'Nunca ha salido bien'}
      {extra && <span className="pequeno"> · {extra}</span>}
      {!paso.ok && (
        <div className="pequeno">
          <span className="insignia mal">Falló</span> {fechaYHora(paso.fin)}
          {paso.error && `: ${paso.error}`}
        </div>
      )}
    </dd>
  );
}

/** El estado de una cuenta de Dropi en palabras (con su insignia: nunca solo el color). */
function EstadoDeCuenta({ cuenta: c }: { cuenta: Cuenta }) {
  const [texto, clase] = c.token_rechazado
    ? ['Token rechazado', 'mal']
    : !c.activa
      ? ['Apagada', '']
      : c.pausada_hasta
        ? [`En pausa (${c.fallos_seguidos} fallas)`, 'alerta']
        : ['Sincroniza', 'bien'];
  return (
    <div>
      {c.nombre} <span className={`insignia ${clase}`}>{texto}</span>
      <div className="pequeno">
        Última vuelta: {fechaYHora(c.ultima_vuelta)}
        {!c.historial_completo && ' · trayendo el historial'}
      </div>
    </div>
  );
}

function Problemas({ problemas }: { problemas: Problema[] }) {
  const [todos, setTodos] = useState(false);
  if (problemas.length === 0) {
    return (
      <p className="tarjeta" role="status">
        <span className="insignia bien">Todo en orden</span> Respaldos al día, el worker trabajando y todas las empresas
        sincronizando con Dropi.
      </p>
    );
  }
  const graves = problemas.filter((p) => p.grave).length;
  const mostrados = todos ? problemas : problemas.slice(0, PROBLEMAS_A_LA_VISTA);
  return (
    <>
      <p className="pequeno">
        {numero.format(graves)} grave(s) · {numero.format(problemas.length - graves)} para revisar
      </p>
      <ul className="lista" aria-label="Problemas">
        {mostrados.map((p) => (
          <li key={p.clave} className="tarjeta">
            <span className={`insignia ${p.grave ? 'mal' : 'alerta'}`}>{p.grave ? 'Grave' : 'Para revisar'}</span>{' '}
            <span className="nombre">{p.titulo}</span>
            {p.detalle && <div className="pequeno">{p.detalle}</div>}
          </li>
        ))}
      </ul>
      {problemas.length > PROBLEMAS_A_LA_VISTA && (
        <button type="button" className="boton" aria-expanded={todos} onClick={() => setTodos(!todos)}>
          {todos ? 'Ver solo los primeros' : `Ver los ${numero.format(problemas.length)} problemas`}
        </button>
      )}
    </>
  );
}

/** Cada empresa con su actividad de la semana y sus cuentas de Dropi; con buscador, como en Empresas. */
function EmpresasEnOperacion({ empresas }: { empresas: Empresa[] }) {
  const [buscar, setBuscar] = useState('');
  const filtro = normalizar(buscar);
  const visibles = filtro ? empresas.filter((e) => normalizar(e.nombre).includes(filtro)) : empresas;
  return (
    <>
      <Campo etiqueta="Buscar empresa" type="search" value={buscar} onChange={(e) => setBuscar(e.target.value)} />
      <p className="pequeno" aria-live="polite">
        {filtro ? `${numero.format(visibles.length)} de ${numero.format(empresas.length)} empresa(s)` : `${numero.format(empresas.length)} empresa(s)`}
      </p>
      <Desplazable etiqueta="Empresas en operación">
        <table className="tabla operacion" aria-label="Empresas en operación">
          <thead>
            <tr>
              <th>Empresa</th>
              <th className="numero">Miembros activos</th>
              <th className="numero">Pedidos (7{'\u00a0'}días)</th>
              <th className="numero">Gestiones (7{'\u00a0'}días)</th>
              <th>Dropi</th>
            </tr>
          </thead>
          <tbody>
            {visibles.map((e) => {
              const estado = ESTADOS_EMPRESA[e.estado] ?? { texto: e.estado, clase: '' };
              return (
                <tr key={e.id}>
                  <td>
                    {e.nombre} <span className={`insignia ${estado.clase}`}>{estado.texto}</span>
                  </td>
                  <td className="numero">{numero.format(e.miembros_activos)}</td>
                  <td className="numero">{numero.format(e.pedidos_semana)}</td>
                  <td className="numero">{numero.format(e.gestiones_semana)}</td>
                  <td>
                    {e.cuentas.length === 0 ? (
                      <span className="pequeno">Sin cuenta</span>
                    ) : (
                      e.cuentas.map((c) => <EstadoDeCuenta key={c.id} cuenta={c} />)
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </Desplazable>
    </>
  );
}

/** OPS-03 · La operación de la plataforma: lo que hay que atender, los respaldos, el worker y cada empresa con su
 * actividad de la semana y sus cuentas de Dropi. Se actualiza cada minuto. Lo grave también llega como aviso. */
export function OperacionDePlataforma() {
  const operacion = useQuery({
    queryKey: ['plataforma', 'operacion'],
    queryFn: async () => datos(await api.GET('/api/v1/plataforma/operacion')),
    refetchInterval: 60_000,
  });
  return (
    <section aria-labelledby="titulo-operacion">
      <h2 id="titulo-operacion">Operación de la plataforma</h2>
      {operacion.isPending && <p className="cargando">Revisando…</p>}
      {operacion.error && <p className="aviso">{mensajeDeError(operacion.error)}</p>}
      {operacion.data && <Panel operacion={operacion.data} />}
    </section>
  );
}

function Panel({ operacion: o }: { operacion: Operacion }) {
  const { respaldos: r, worker: w } = o;
  return (
    <>
      <p className="pequeno">Revisado: {fechaYHora(o.revisado_en)}</p>
      <Problemas problemas={o.problemas} />

      <h3>Respaldos</h3>
      <dl className="datos tarjeta">
        <dt>Último respaldo</dt>
        <DatoDePaso
          paso={r.respaldo}
          sinPaso={r.leido ? 'Todavía no hay' : 'Sin registro del servicio respaldo'}
          detalle={(p) => [tamano(p.bytes), p.filas != null ? `${numero.format(p.filas)} filas` : null].filter(Boolean).join(' · ') || null}
        />
        <dt>Restauración probada</dt>
        <DatoDePaso paso={r.prueba} sinPaso="Todavía no" />
        <dt>Copia externa</dt>
        <DatoDePaso paso={r.remoto} sinPaso="Sin configurar" />
      </dl>

      <h3>Worker</h3>
      <dl className="datos tarjeta">
        <dt>Último trabajo terminado</dt>
        <dd>{fechaYHora(w.ultimo_terminado)}</dd>
        <dt>En cola</dt>
        <dd>
          {numero.format(w.pendientes)} pendiente(s) · {numero.format(w.en_proceso)} en proceso
          {w.atrasados > 0 && <span className="insignia mal">{numero.format(w.atrasados)} atrasado(s)</span>}
        </dd>
        <dt>Fallidos (24 h)</dt>
        <dd>{w.fallidos.length === 0 ? 'Ninguno' : w.fallidos.map((f) => `${f.tipo}: ${numero.format(f.cuantos)}`).join(' · ')}</dd>
      </dl>

      <h3>Empresas</h3>
      <EmpresasEnOperacion empresas={o.empresas} />
    </>
  );
}
