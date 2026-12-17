import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi } from '@compartido/api/cliente';
import { diaSinAno, sumarDias } from '@compartido/formato/fecha';
import { Campo, Dialogo, Mensaje } from '@compartido/ui';

import { cancelarPausa, programarPausas, usePausas, type Miembro, type Pausa } from './consultas';

/** Duraciones de un toque, en minutos. */
const DURACIONES = [5, 10, 15, 30, 60];

/** La fecha (AAAA-MM-DD) y la hora (HH:MM) de un momento en la zona de la empresa (o en la del equipo, si el
 * navegador no la conoce). */
function enLaZona(momento: Date, zona: string): { fecha: string; hora: string } {
  const opciones = (timeZone: string | undefined) => ({
    fecha: new Intl.DateTimeFormat('en-CA', { timeZone }).format(momento),
    hora: new Intl.DateTimeFormat('en-GB', { timeZone, hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(momento),
  });
  try {
    return opciones(zona);
  } catch {
    return opciones(undefined);
  }
}

/** Hoy y la próxima hora redonda de 5 minutos (con al menos uno de margen), en la zona de la empresa. */
function cuandoPorOmision(zona: string): { fecha: string; hora: string } {
  return enLaZona(new Date(Math.ceil((Date.now() + 60_000) / 300_000) * 300_000), zona);
}

/** «Hoy», «Mañana» o «17 dic», según el día de la empresa. */
function dia(fecha: string, zona: string): string {
  const hoy = enLaZona(new Date(), zona).fecha;
  if (fecha === hoy) return 'Hoy';
  if (fecha === sumarDias(hoy, 1)) return 'Mañana';
  return diaSinAno(fecha);
}

/** Las pausas de la misma hora, juntas. */
function porHorario(pausas: Pausa[]): { clave: string; pausas: Pausa[] }[] {
  const grupos = new Map<string, Pausa[]>();
  for (const p of pausas) {
    const clave = `${p.inicio}|${p.fin}`;
    grupos.set(clave, [...(grupos.get(clave) ?? []), p]);
  }
  return [...grupos.entries()].map(([clave, lista]) => ({ clave, pausas: lista }));
}

/** EMP-21 · Programar una pausa activa: fecha, hora, cuántos minutos y para quiénes (solo quienes confirman). */
function ProgramarPausa({ confirmadoras, zona, alCerrar }: { confirmadoras: Miembro[]; zona: string; alCerrar: () => void }) {
  const [datos, setDatos] = useState(() => ({ ...cuandoPorOmision(zona), minutos: '15', usuarios: [] as number[] }));
  const programacion = useCambio(programarPausas, ['pausas']);
  const error = programacion.error instanceof ErrorApi ? programacion.error : null;
  const errorDe = (campo: string) => error?.campo(campo);
  const deUsuarios = error?.problema.errores?.filter((e) => e.campo === 'usuarios').map((e) => e.mensaje) ?? [];
  const todas = datos.usuarios.length === confirmadoras.length;
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    programacion.mutate(
      { fecha: datos.fecha, hora: datos.hora, minutos: Number(datos.minutos), usuarios: datos.usuarios },
      { onSuccess: alCerrar },
    );
  };
  return (
    <Dialogo titulo="Programar pausa activa" alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Programar pausa activa">
        <p className="sub">Mientras dura, esas personas no trabajan en la empresa: ven la pantalla de pausa con lo que falta.</p>
        <div className="fila-campos">
          <Campo etiqueta="Fecha" type="date" required value={datos.fecha} onChange={(e) => setDatos({ ...datos, fecha: e.target.value })} error={errorDe('fecha')} />
          <Campo
            etiqueta="Hora"
            type="time"
            required
            value={datos.hora}
            onChange={(e) => setDatos({ ...datos, hora: e.target.value })}
            error={errorDe('hora')}
            ayuda={`Hora de la empresa (${zona}).`}
          />
        </div>
        <Campo
          etiqueta="Duración (minutos)"
          type="number"
          min={1}
          max={240}
          required
          inputMode="numeric"
          value={datos.minutos}
          onChange={(e) => setDatos({ ...datos, minutos: e.target.value })}
          error={errorDe('minutos')}
          ayuda="De 1 a 240 minutos."
        />
        <div className="chips duraciones" role="group" aria-label="Duraciones">
          {DURACIONES.map((m) => (
            <button key={m} type="button" className="chip" aria-pressed={datos.minutos === String(m)} onClick={() => setDatos({ ...datos, minutos: String(m) })}>
              {m < 60 ? `${m} min` : '1 hora'}
            </button>
          ))}
        </div>
        <fieldset className="permisos personas-de-la-pausa">
          <legend>Para quiénes</legend>
          <label>
            <input
              type="checkbox"
              checked={todas}
              onChange={() => setDatos({ ...datos, usuarios: todas ? [] : confirmadoras.map((m) => m.usuario_id) })}
            />
            Todas ({confirmadoras.length})
          </label>
          {confirmadoras.map((m) => (
            <label key={m.usuario_id}>
              <input
                type="checkbox"
                checked={datos.usuarios.includes(m.usuario_id)}
                onChange={() => {
                  const elegidas = datos.usuarios.includes(m.usuario_id)
                    ? datos.usuarios.filter((u) => u !== m.usuario_id)
                    : [...datos.usuarios, m.usuario_id];
                  setDatos({ ...datos, usuarios: elegidas });
                }}
              />
              {m.nombre_visible}
            </label>
          ))}
        </fieldset>
        {deUsuarios.map((mensaje) => (
          <p key={mensaje} className="error-campo" role="alert">
            {mensaje}
          </p>
        ))}
        <div className="acciones">
          <button type="submit" className="boton primario" disabled={programacion.isPending || datos.usuarios.length === 0}>
            {datos.usuarios.length > 1 ? `Programar a ${datos.usuarios.length} personas` : 'Programar pausa'}
          </button>
          <button type="button" className="boton" onClick={alCerrar}>
            Cancelar
          </button>
        </div>
        <Mensaje error={programacion.error} />
      </form>
    </Dialogo>
  );
}

/** EMP-21 · Las pausas activas de quienes confirman: las en curso y las programadas, juntas las de la misma hora. Se
 * cancelan antes de empezar o se terminan ya (la persona vuelve a trabajar). */
export function PausasActivas({ miembros }: { miembros: Miembro[] }) {
  const pausas = usePausas();
  const [programando, setProgramando] = useState(false);
  const cancelacion = useCambio(cancelarPausa, ['pausas']);
  const confirmadoras = miembros.filter((m) => m.rol === 'confirmador' && m.estado === 'activo');
  const zona = pausas.data?.zona ?? 'America/Bogota';
  const grupos = porHorario(pausas.data?.pausas ?? []);
  return (
    <>
      <p className="sub">
        Un descanso programado para quienes confirman: mientras dura, no pueden trabajar en la empresa (la cuenta queda en
        pausa) y ven cuánto falta. Se les avisa 15 minutos antes.
      </p>
      {pausas.isPending && <p className="cargando">Cargando las pausas…</p>}
      <Mensaje error={pausas.error} />
      {pausas.data && grupos.length === 0 && <p className="vacio">No hay pausas programadas.</p>}
      {grupos.length > 0 && (
        <ul className="lista" aria-label="Pausas activas">
          {grupos.map(({ clave, pausas: lista }) => {
            const p = lista[0];
            return (
              <li key={clave} className={p.en_curso ? 'tarjeta pausa en-curso' : 'tarjeta pausa'} aria-label={`${dia(p.dia, zona)}, de ${p.desde} a ${p.hasta}`}>
                <div className="fila">
                  <span className="nombre">
                    {dia(p.dia, zona)} · {p.desde} a {p.hasta}
                  </span>
                  {p.en_curso ? <span className="insignia alerta">En curso</span> : <span className="pequeno">{p.minutos} min</span>}
                </div>
                <ul className="lista personas-en-pausa">
                  {lista.map((x) => (
                    <li key={x.id} className="fila">
                      <span>{x.nombre}</span>
                      <button
                        type="button"
                        className="boton peligro"
                        disabled={cancelacion.isPending}
                        onClick={() => {
                          const pregunta = x.en_curso
                            ? `¿Terminar ya la pausa de ${x.nombre}? Vuelve a trabajar enseguida.`
                            : `¿Cancelar la pausa de ${x.nombre} (${dia(x.dia, zona).toLowerCase()} a las ${x.desde})?`;
                          if (window.confirm(pregunta)) cancelacion.mutate(x.id);
                        }}
                      >
                        {x.en_curso ? 'Terminar ya' : 'Cancelar'}
                      </button>
                    </li>
                  ))}
                </ul>
              </li>
            );
          })}
        </ul>
      )}
      <Mensaje error={cancelacion.error} />
      <button type="button" className="boton" disabled={confirmadoras.length === 0 || !pausas.data} onClick={() => setProgramando(true)}>
        Programar pausa
      </button>
      {confirmadoras.length === 0 && <p className="pequeno">Las pausas son para quienes confirman: aún no hay nadie activo con ese rol.</p>}
      {programando && <ProgramarPausa confirmadoras={confirmadoras} zona={zona} alCerrar={() => setProgramando(false)} />}
    </>
  );
}
