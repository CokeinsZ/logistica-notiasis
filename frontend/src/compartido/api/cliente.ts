import createClient, { type Middleware } from 'openapi-fetch';

import type { paths } from './esquema';

/** Empresa con la que se trabaja en esta pestaña: viaja en `X-Notiasis-Empresa` en cada petición. */
let empresaActual: number | null = null;

export function fijarEmpresa(empresa: number | null) {
  empresaActual = empresa;
}

export function empresaElegida(): number | null {
  return empresaActual;
}

/** Tienda (cuenta de Dropi) con la que se trabaja en esta pestaña: viaja en `X-Notiasis-Tienda`. `null`: todas. */
let tiendaActual: number | null = null;

export function fijarTienda(tienda: number | null) {
  tiendaActual = tienda;
}

/** La empresa y la tienda de trabajo, para la clave de las consultas de lo que cambia con la tienda (pedidos,
 * gestión, reportes y Dropi): los datos de una tienda no se muestran con otra. Lo de configuración, que no depende
 * de la tienda, lleva `empresaElegida()`. */
export function ambito(): string {
  return `${empresaActual ?? 'sin-empresa'}:${tiendaActual ?? 'todas'}`;
}

const conEmpresa: Middleware = {
  onRequest({ request }) {
    if (empresaActual !== null) {
      request.headers.set('X-Notiasis-Empresa', String(empresaActual));
      if (tiendaActual !== null) request.headers.set('X-Notiasis-Tienda', String(tiendaActual));
    }
    return request;
  },
};

/** La hora que dijo el servidor en su última respuesta (`Date`) y cuándo llegó, en el reloj del navegador que no
 * cambia aunque se mueva la hora del equipo. */
let referencia: { servidor: number; llego: number } | null = null;

const conLaHoraDelServidor: Middleware = {
  onResponse({ response }) {
    const servidor = Date.parse(response.headers.get('Date') ?? '');
    if (!Number.isNaN(servidor)) referencia = { servidor, llego: performance.now() };
  },
};

/** La hora del servidor (con uno o dos segundos de atraso): la que decide cuándo empieza una pausa activa, aunque el
 * reloj del equipo esté mal. Antes de la primera respuesta, la del equipo. */
export function ahoraDelServidor(): number {
  return referencia ? referencia.servidor + (performance.now() - referencia.llego) : Date.now();
}

/** Cliente tipado de la API (tipos generados del OpenAPI con `pnpm generar:api`). */
export const api = createClient<paths>({ baseUrl: '' });
api.use(conEmpresa, conLaHoraDelServidor);

/** Error de la API: Problem Details (RFC 9457) con un `codigo` estable. */
export interface Problema {
  title: string;
  status: number;
  codigo: string;
  detail?: string;
  errores?: { campo: string; mensaje: string }[];
}

export class ErrorApi extends Error {
  readonly problema: Problema;

  constructor(problema: Problema) {
    super(problema.title);
    this.name = 'ErrorApi';
    this.problema = problema;
  }

  get codigo() {
    return this.problema.codigo;
  }

  get estado() {
    return this.problema.status;
  }

  /** Mensaje de un campo, para mostrarlo junto a él. */
  campo(nombre: string): string | undefined {
    return this.problema.errores?.find((e) => e.campo === nombre)?.mensaje;
  }
}

function esProblema(valor: unknown): valor is Problema {
  return typeof valor === 'object' && valor !== null && 'title' in valor && 'codigo' in valor;
}

/** Convierte la respuesta de error de `openapi-fetch` en un `ErrorApi`. */
export function aErrorApi(error: unknown, respuesta: Response): ErrorApi {
  if (esProblema(error)) return new ErrorApi(error);
  return new ErrorApi({
    title: 'El servidor no respondió como se esperaba. Intenta de nuevo.',
    status: respuesta.status,
    codigo: 'respuesta_inesperada',
  });
}

/** Lanza el error si la respuesta no fue correcta; si no, devuelve los datos. */
export function datos<T>(resultado: { data?: T; error?: unknown; response: Response }): T {
  if (!resultado.response.ok) throw aErrorApi(resultado.error, resultado.response);
  return resultado.data as T;
}

/** Mensaje para la persona, sea un error de la API o de la red. */
export function mensajeDeError(error: unknown): string {
  if (error instanceof ErrorApi) return error.message;
  return 'No se pudo conectar con el servidor. Revisa tu internet e intenta de nuevo.';
}

export function esSinSesion(error: unknown): boolean {
  return error instanceof ErrorApi && error.estado === 401;
}
