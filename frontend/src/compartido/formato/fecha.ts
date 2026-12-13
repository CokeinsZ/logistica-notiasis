const fechaHora = new Intl.DateTimeFormat('es-CO', {
  timeZone: 'America/Bogota',
  day: 'numeric',
  month: 'short',
  year: 'numeric',
  hour: 'numeric',
  minute: '2-digit',
});

/** Fecha y hora en Colombia, p. ej. «1 dic 2026, 3:04 p. m.». */
export function fechaYHora(iso: string | null | undefined): string {
  if (!iso) return '—';
  const fecha = new Date(iso);
  return Number.isNaN(fecha.getTime()) ? '—' : fechaHora.format(fecha);
}

// Una fecha sin hora (`2026-12-03`) es un día del calendario: se formatea en UTC para que no cambie
// de día con la zona horaria.
const soloFecha = new Intl.DateTimeFormat('es-CO', { timeZone: 'UTC', day: 'numeric', month: 'short', year: 'numeric' });

/** Un día, p. ej. «2026-12-03» → «3 dic 2026». */
export function dia(fecha: string | null | undefined): string {
  if (!fecha) return '—';
  const valor = new Date(`${fecha}T00:00:00Z`);
  return Number.isNaN(valor.getTime()) ? '—' : soloFecha.format(valor);
}

const diaCorto = new Intl.DateTimeFormat('es-CO', { timeZone: 'UTC', day: 'numeric', month: 'short' });

/** Un día corto, sin el año: «3 dic». */
export function diaSinAno(fecha: string | null | undefined): string {
  if (!fecha) return '—';
  const valor = new Date(`${fecha}T00:00:00Z`);
  return Number.isNaN(valor.getTime()) ? '—' : diaCorto.format(valor);
}

/** Suma días a un día del calendario (`2026-12-03` + 1 → `2026-12-04`). */
export function sumarDias(fecha: string, dias: number): string {
  const valor = new Date(`${fecha}T00:00:00Z`);
  valor.setUTCDate(valor.getUTCDate() + dias);
  return valor.toISOString().slice(0, 10);
}

/** «hoy, 10:42», «ayer, 9:05» o «3 dic, 4:10»: cuándo fue algo, visto desde `hoy` (el día de la empresa). */
export function cuando(fecha: string, hora: string | null | undefined, hoy: string): string {
  const diaTexto = fecha === hoy ? 'hoy' : fecha === sumarDias(hoy, -1) ? 'ayer' : diaSinAno(fecha);
  return hora ? `${diaTexto}, ${hora}` : diaTexto;
}

/** Minutos como texto corto: «45 min», «2 h 5 min», «3 d». */
export function duracion(minutos: number): string {
  if (minutos < 60) return `${Math.max(0, minutos)} min`;
  if (minutos < 24 * 60) {
    const resto = minutos % 60;
    return `${Math.floor(minutos / 60)} h${resto ? ` ${resto} min` : ''}`;
  }
  return `${Math.floor(minutos / (24 * 60))} d`;
}
