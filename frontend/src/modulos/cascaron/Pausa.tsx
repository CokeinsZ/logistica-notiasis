import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';

import type { MiEmpresa } from './empresa';

/** Con cuánta anticipación se avisa que viene una pausa. */
const AVISO_ANTES_MS = 15 * 60_000;

/** Cada cuánto se pregunta, durante una pausa, si un administrador la terminó antes (sin cambios en vivo). */
const REVISAR_DURANTE_MS = 30_000;

/** La hora del equipo de la persona: la que ve en su reloj. */
const formatoHora = new Intl.DateTimeFormat('es-CO', { hour: 'numeric', minute: '2-digit' });

function hora(momento: number): string {
  return formatoHora.format(new Date(momento));
}

/** Lo que falta: «14:05» o, desde una hora, «1:04:05». */
export function faltan(ms: number): string {
  const total = Math.max(0, Math.ceil(ms / 1000));
  const [h, m, s] = [Math.floor(total / 3600), Math.floor((total % 3600) / 60), total % 60];
  const dos = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${dos(m)}:${dos(s)}` : `${m}:${dos(s)}`;
}

/** Lo más que espera `setTimeout` (unos 24 días). */
const ESPERA_MAXIMA_MS = 2 ** 31 - 1;

/** La hora del equipo, al día justo cuando la pausa cambia de momento: al empezar el aviso, al empezar la pausa y,
 * mientras dura, cada segundo (la cuenta). Con el aviso a la vista, cada 15 segundos (los minutos que faltan). Al
 * volver a la pestaña, también (el navegador frena los relojes de las pestañas ocultas). */
function useAhora(inicio: number | null, fin: number | null): number {
  const [ahora, setAhora] = useState(() => Date.now());
  useEffect(() => {
    if (inicio === null || fin === null) return;
    const t = Date.now();
    // Llegó una pausa y la hora que se tenía es vieja (sin pausa no se lleva): primero, la de ahora.
    if (t - ahora > 1000) {
      setAhora(t);
      return;
    }
    const espera =
      t < inicio - AVISO_ANTES_MS ? inicio - AVISO_ANTES_MS - t : t < inicio ? Math.min(15_000, inicio - t) : 1000 - (t % 1000);
    const reloj = window.setTimeout(() => setAhora(Date.now()), Math.min(espera, ESPERA_MAXIMA_MS));
    return () => window.clearTimeout(reloj);
  }, [inicio, fin, ahora]);
  useEffect(() => {
    const alVolver = () => {
      if (document.visibilityState === 'visible') setAhora(Date.now());
    };
    document.addEventListener('visibilitychange', alVolver);
    return () => document.removeEventListener('visibilitychange', alVolver);
  }, []);
  return ahora;
}

export type EstadoDePausa =
  | { tipo: 'ninguna' }
  | { tipo: 'proxima'; inicio: number; fin: number }
  | { tipo: 'en-curso'; inicio: number; fin: number };

/** EMP-21 · La pausa activa de quien confirma en la empresa elegida, según su reloj: si viene pronto (aviso), si está
 * en curso (pantalla de pausa) o nada. La pausa termina cuando el servidor deja de mandarla: si el reloj del equipo
 * ya pasó el fin, se le pregunta cada 5 segundos hasta que la quite (o mande la siguiente). Durante la pausa también
 * se le pregunta cada 30 segundos, por si un administrador la terminó antes (sin cambios en vivo mientras tanto). */
export function usePausaActiva(empresa: MiEmpresa | null): EstadoDePausa & { ahora: number } {
  const consultas = useQueryClient();
  const pausa = empresa?.pausa ?? null;
  const inicio = pausa ? Date.parse(pausa.inicio) : null;
  const fin = pausa ? Date.parse(pausa.fin) : null;
  const ahora = useAhora(inicio, fin);

  const enCurso = inicio !== null && fin !== null && ahora >= inicio;
  const vencida = fin !== null && ahora >= fin;
  useEffect(() => {
    if (!enCurso) return;
    const revisar = () => void consultas.invalidateQueries({ queryKey: ['mis-empresas'] });
    if (vencida) revisar();
    const reloj = window.setInterval(revisar, vencida ? 5000 : REVISAR_DURANTE_MS);
    return () => window.clearInterval(reloj);
  }, [enCurso, vencida, consultas]);
  // Al salir de la pausa, todo lo que se ve se trae de nuevo (pudo cambiar mientras tanto).
  const [estuvo, setEstuvo] = useState(false);
  useEffect(() => {
    if (enCurso) setEstuvo(true);
    else if (estuvo) {
      setEstuvo(false);
      void consultas.invalidateQueries();
    }
  }, [enCurso, estuvo, consultas]);

  if (inicio === null || fin === null) return { tipo: 'ninguna', ahora };
  if (enCurso) return { tipo: 'en-curso', inicio, fin, ahora };
  if (ahora >= inicio - AVISO_ANTES_MS) return { tipo: 'proxima', inicio, fin, ahora };
  return { tipo: 'ninguna', ahora };
}

/** EMP-21 · Si ya empezó la pausa activa de quien confirma en la empresa, según su reloj: mientras dura, la API no le
 * responde. Para lo que se pide fuera de las pantallas (las tiendas de la empresa); al empezar, vuelve a mirar. Termina
 * cuando el servidor deja de mandarla (lo pregunta `usePausaActiva`). */
export function usePausaEmpezada(empresa: MiEmpresa | null): boolean {
  const inicio = empresa?.pausa ? Date.parse(empresa.pausa.inicio) : null;
  const [, setAhora] = useState(0);
  useEffect(() => {
    if (inicio === null) return;
    const falta = inicio - Date.now();
    if (falta <= 0) return;
    const reloj = window.setTimeout(() => setAhora(Date.now()), Math.min(falta, ESPERA_MAXIMA_MS));
    return () => window.clearTimeout(reloj);
  }, [inicio]);
  return inicio !== null && Date.now() >= inicio;
}

/** El aviso de que viene una pausa activa (desde 15 minutos antes). */
export function AvisoDePausa({ inicio, fin, ahora }: { inicio: number; fin: number; ahora: number }) {
  const minutos = Math.max(1, Math.ceil((inicio - ahora) / 60_000));
  const dura = Math.round((fin - inicio) / 60_000);
  return (
    <p className="aviso aviso-pausa" role="status">
      ⏸️ Tu pausa activa empieza a las <strong>{hora(inicio)}</strong> (en {minutos} min) y dura {dura} minutos. Deja
      listo lo que estés haciendo.
    </p>
  );
}

/** La pantalla de la pausa activa: lo que falta y a qué hora se vuelve. Reemplaza las pantallas de la empresa. */
export function PantallaDePausa({ fin, ahora, empresa, otras }: { fin: number; ahora: number; empresa: string; otras: boolean }) {
  const terminando = ahora >= fin;
  return (
    <section className="pantalla-pausa" aria-labelledby="titulo-pausa">
      <div className="pausa-icono" aria-hidden="true">
        🧘
      </div>
      <h2 id="titulo-pausa">Pausa activa</h2>
      <p className="pausa-cuenta" role="timer" aria-label={terminando ? 'Terminando la pausa' : `Faltan ${faltan(fin - ahora)}`}>
        {terminando ? '0:00' : faltan(fin - ahora)}
      </p>
      <p>{terminando ? 'Terminando la pausa…' : <>Vuelves a las {hora(fin)}. Levántate, estira el cuerpo y descansa la vista.</>}</p>
      <p className="pequeno">
        Mientras dura la pausa no trabajas en {empresa}.{otras && ' Puedes cambiarte a otra de tus empresas arriba.'}
      </p>
    </section>
  );
}
