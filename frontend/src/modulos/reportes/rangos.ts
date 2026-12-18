import { dia, sumarDias } from '@compartido/formato/fecha';

/** Los días de una consulta, ambos incluidos (AAAA-MM-DD). Sin ninguno: todo. */
export interface Rango {
  desde?: string;
  hasta?: string;
}

/** Lo que eligió la persona: un atajo (`hoy`, `7`…), un mes (`mes:2026-11`) o sus fechas (`fechas`). Las fechas
 * de un atajo salen del día de la empresa, que llega con cada respuesta. */
export interface Eleccion {
  clave: string;
  desde?: string;
  hasta?: string;
}

export interface Atajo {
  clave: string;
  texto: string;
}

// Los mismos atajos del sistema anterior, en cada parte.
const TODOS: Record<string, string> = {
  total: 'Total',
  hoy: 'Hoy',
  ayer: 'Ayer',
  '7': '7 días',
  '30': '30 días',
  '90': '90 días',
  mes: 'Este mes',
  ano: 'Este año',
};
const atajos = (...claves: string[]): Atajo[] => claves.map((clave) => ({ clave, texto: TODOS[clave] }));

export const ATAJOS_AHORA = atajos('total', 'hoy', 'ayer', '7', '30', 'mes');
export const ATAJOS_PERIODO = atajos('hoy', 'ayer', '7', '30', '90', 'mes', 'ano');
export const ATAJOS_DESEMPENO = atajos('hoy', 'ayer', '7', '30', 'mes');
/** La calculadora: periodos largos, para que las cifras no dependan de un día raro. */
export const ATAJOS_CALCULADORA = atajos('7', '30', '90', 'mes');

/** El último día de un mes (`2026-02` → `2026-02-28`). */
function finDeMes(mes: string): string {
  const [ano, numero] = mes.split('-').map(Number);
  return new Date(Date.UTC(ano, numero, 0)).toISOString().slice(0, 10);
}

/** Los días de una elección, vistos desde `hoy`. */
export function resolver(eleccion: Eleccion, hoy: string): Rango {
  switch (eleccion.clave) {
    case 'total':
      return {};
    case 'hoy':
      return { desde: hoy, hasta: hoy };
    case 'ayer': {
      const ayer = sumarDias(hoy, -1);
      return { desde: ayer, hasta: ayer };
    }
    case '7':
    case '30':
    case '90':
      return { desde: sumarDias(hoy, 1 - Number(eleccion.clave)), hasta: hoy };
    case 'mes':
      return { desde: `${hoy.slice(0, 8)}01`, hasta: hoy };
    case 'ano':
      return { desde: `${hoy.slice(0, 4)}-01-01`, hasta: hoy };
    default: {
      if (eleccion.clave.startsWith('mes:')) {
        const mes = eleccion.clave.slice(4);
        const fin = finDeMes(mes);
        return { desde: `${mes}-01`, hasta: fin > hoy ? hoy : fin };
      }
      return { desde: eleccion.desde, hasta: eleccion.hasta };
    }
  }
}

/** Las fechas a mano tienen que ir en orden (la API respondería 422). */
export function enOrden(rango: Rango): boolean {
  return !rango.desde || !rango.hasta || rango.desde <= rango.hasta;
}

const nombreDeMes = new Intl.DateTimeFormat('es-CO', { timeZone: 'UTC', month: 'long', year: 'numeric' });

/** Los meses de este año (hasta el actual) y del anterior, del más nuevo al más viejo, como antes. */
export function meses(hoy: string): { valor: string; texto: string }[] {
  const ano = Number(hoy.slice(0, 4));
  const actual = Number(hoy.slice(5, 7));
  const lista: { valor: string; texto: string }[] = [];
  for (let a = ano; a >= ano - 1; a--) {
    for (let m = a === ano ? actual : 12; m >= 1; m--) {
      const valor = `${a}-${String(m).padStart(2, '0')}`;
      const texto = nombreDeMes.format(new Date(`${valor}-01T00:00:00Z`));
      lista.push({ valor, texto: texto.charAt(0).toUpperCase() + texto.slice(1) });
    }
  }
  return lista;
}

/** «del 1 dic 2026 al 5 dic 2026», «el 5 dic 2026» o «todos». */
export function textoDeRango(rango: Rango): string {
  const desde = rango.desde ?? rango.hasta;
  const hasta = rango.hasta ?? rango.desde;
  if (!desde || !hasta) return 'todos';
  return desde === hasta ? `el ${dia(desde)}` : `del ${dia(desde)} al ${dia(hasta)}`;
}
