import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useCallback, useState } from 'react';

import { api, datos, empresaElegida, ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';

export type MiDia = components['schemas']['MiDiaRespuesta'];
export type Tarjeta = components['schemas']['TarjetaRespuesta'];
export type EstadoGestion = components['schemas']['EstadoGestionRespuesta'];
export type Gestion = components['schemas']['GestionRespuesta'];
export type GestionPeticion = components['schemas']['GestionPeticion'];
export type PedidoGestion = components['schemas']['PedidoGestionRespuesta'];
export type FichaGestion = components['schemas']['FichaGestionRespuesta'];
export type Suceso = components['schemas']['SucesoRespuesta'];
export type Nota = components['schemas']['NotaRespuesta'];
export type Etiqueta = components['schemas']['EtiquetaRespuesta'];
export type Motivo = components['schemas']['MotivoRespuesta'];
export type AlertasDelPedido = components['schemas']['AlertasDelPedidoRespuesta'];
export type Anticipo = components['schemas']['AnticipoRespuesta'];
export type AnticipoPeticion = components['schemas']['AnticipoPeticion'];
export type WhatsApp = components['schemas']['WhatsAppRespuesta'];
export type MensajeWhatsApp = components['schemas']['MensajeRespuesta'];
export type DatoDelPedido = components['schemas']['DatoDelPedidoRespuesta'];
export type PorPasar = components['schemas']['PorPasarRespuesta'];
export type Archivo = components['schemas']['ArchivoRespuesta'];
export type Asignacion = components['schemas']['AsignacionRespuesta'];
export type Reparto = components['schemas']['RepartoRespuesta'];
export type PersonaEnReparto = components['schemas']['PersonaEnRepartoRespuesta'];
export type CuentaEnReparto = components['schemas']['CuentaEnRepartoRespuesta'];
export type Seguimiento = components['schemas']['SeguimientoRespuesta'];
export type EnSeguimiento = components['schemas']['EnSeguimientoRespuesta'];
export type SeguimientoDelPedido = components['schemas']['SeguimientoDelPedidoRespuesta'];
export type EstadoSeguimiento = components['schemas']['EstadoSeguimientoRespuesta'];
export type GestionSeguimiento = components['schemas']['GestionSeguimientoRespuesta'];
export type SeguimientoPeticion = components['schemas']['SeguimientoPeticion'];
export type OficinaSugerida = components['schemas']['OficinaSugeridaRespuesta'];

/** GES-18 y GES-19 · Los procesos del seguimiento: los pedidos en novedad y los que esperan en una oficina. */
export type Proceso = 'novedad' | 'oficina';
/** En qué va un pedido del seguimiento hoy (las claves de la API). */
export type Turno = 'por_seguir' | 'seguido_hoy' | 'programado' | 'cerrado';

/** `viejos`: los que pasaron del «Día 7» (el apartado de Pedidos; no es un filtro de Mi día). */
export type Filtro = 'todos' | 'sin_gestion' | 'aviso_1' | 'aviso_2' | 'esperando_anticipo' | 'programados' | 'viejos';
export type ColorRuta = 'dia_1' | 'dia_2' | 'dia_3';

export interface ConsultaMiDia {
  ver?: string;
  filtro?: Filtro;
  color?: ColorRuta;
  producto?: string;
  q?: string;
}

/** GES-01 a GES-04 · Mi día: la ruta, los conteos, el progreso y hasta 300 tarjetas. */
export function useMiDia(consulta: ConsultaMiDia) {
  return useQuery({
    queryKey: ['mi-dia', empresaElegida(), consulta],
    queryFn: async () => datos(await api.GET('/api/v1/mi-dia', { params: { query: consulta } })),
    placeholderData: keepPreviousData,
  });
}

/** GES-20 · Lo marcado que Dropi aún muestra pendiente. */
export function usePorPasar() {
  return useQuery({
    queryKey: ['por-pasar', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/por-pasar-a-dropi')),
  });
}

/** GES-11 · La ficha de gestión de un pedido, con su línea de tiempo. */
export function useFichaGestion(id: number) {
  return useQuery({
    queryKey: ['gestion', empresaElegida(), 'ficha', id],
    queryFn: async () => datos(await api.GET('/api/v1/pedidos/{id}/gestion', { params: { path: { id } } })),
  });
}

/** Para qué se abre el WhatsApp: el aviso y el anticipo que se acaban de guardar y, en el seguimiento, el proceso
 * (sus plantillas) y la oficina elegida. */
export interface ParaWhatsApp {
  aviso?: number;
  anticipo?: boolean;
  proceso?: Proceso;
  oficina?: number;
}

/** NOT-02 y NOT-03 · Las plantillas rellenas con los datos del pedido y la que se abre sola. Con `proceso`, las de
 * novedades o de oficina (GES-18, GES-19); en oficina, con las oficinas de la ciudad (ENV-08). Mientras llega otra
 * oficina se sigue viendo lo anterior. */
export function useWhatsApp(id: number, { aviso, anticipo, proceso, oficina }: ParaWhatsApp = {}) {
  return useQuery({
    queryKey: ['gestion', empresaElegida(), 'whatsapp', id, aviso ?? null, anticipo ?? null, proceso ?? null, oficina ?? null],
    queryFn: async () =>
      datos(await api.GET('/api/v1/pedidos/{id}/whatsapp', { params: { path: { id }, query: { aviso, anticipo, proceso, oficina } } })),
    placeholderData: keepPreviousData,
  });
}

/** GES-18 y GES-19 · Los pedidos en novedad o en oficina, en su turno, con los conteos de los dos procesos. */
export function useSeguimiento(proceso: Proceso, q?: string) {
  return useQuery({
    queryKey: ['seguimiento', empresaElegida(), proceso, q ?? null],
    queryFn: async () => datos(await api.GET('/api/v1/seguimiento', { params: { query: { proceso, q } } })),
    placeholderData: keepPreviousData,
  });
}

/** GES-18 y GES-19 · Registra una gestión de seguimiento (se anula como las demás, con `anularGestion`). */
export const registrarSeguimiento = async (pedido: number, cuerpo: SeguimientoPeticion) =>
  datos(await api.POST('/api/v1/pedidos/{id}/seguimientos', { params: { path: { id: pedido } }, body: cuerpo }));

/** CFG-03 · Las etiquetas de las notas (para escribir una nota se usan las activas). */
export function useEtiquetas() {
  return useQuery({
    queryKey: ['etiquetas', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/etiquetas')),
  });
}

/** CFG-04 · Los motivos de cancelación (quien gestiona recibe los activos). `habilitada`: solo si se van a usar
 * (quien solo ve pedidos no los puede pedir). */
export function useMotivos(habilitada = true) {
  return useQuery({
    queryKey: ['motivos', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/motivos')),
    enabled: habilitada,
  });
}

/** Quién atiende qué cuentas y cuántos pendientes tiene cada persona (solo administradores). */
export function useReparto() {
  return useQuery({
    queryKey: ['reparto', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/reparto')),
  });
}

/** Tras un cambio propio: recarga Mi día, la bandeja, las fichas, el reparto y el seguimiento sin esperar el aviso en
 * vivo. */
export function useRecargarGestion() {
  const consultas = useQueryClient();
  return useCallback(() => {
    for (const clave of ['mi-dia', 'por-pasar', 'gestion', 'reparto', 'seguimiento']) void consultas.invalidateQueries({ queryKey: [clave] });
  }, [consultas]);
}

/** GES-15 · «Lo estoy gestionando»: toma el pedido por 15 minutos (o renueva la toma). */
export const tomarPedido = async (pedido: number) =>
  datos(await api.POST('/api/v1/pedidos/{id}/toma', { params: { path: { id: pedido } } }));

export const soltarPedido = async (pedido: number) => {
  datos(await api.DELETE('/api/v1/pedidos/{id}/toma', { params: { path: { id: pedido } } }));
};

/**
 * GES-15 · Toma el pedido que se abre para trabajarlo, para que nadie más llame a ese cliente a la vez. Si otra
 * persona lo tiene, guarda el aviso para mostrarlo; no impide gestionarlo.
 */
export function useToma() {
  const [avisos, setAvisos] = useState<Record<number, string>>({});
  const tomar = useCallback(async (pedido: number) => {
    try {
      await tomarPedido(pedido);
      setAvisos(({ [pedido]: _, ...resto }) => resto);
    } catch (error) {
      if (error instanceof ErrorApi && error.estado === 409) setAvisos((a) => ({ ...a, [pedido]: mensajeDeError(error) }));
    }
  }, []);
  const soltar = useCallback((pedido: number) => {
    setAvisos(({ [pedido]: _, ...resto }) => resto);
    soltarPedido(pedido).catch(() => undefined);
  }, []);
  // Al guardar una gestión el servidor ya la suelta: solo se quita el aviso.
  const olvidar = useCallback((pedido: number) => setAvisos(({ [pedido]: _, ...resto }) => resto), []);
  return { tomar, soltar, olvidar, avisos };
}

/** GES-16 · Reparte los pendientes libres de la ruta entre quienes confirman. */
export const repartir = async () => datos(await api.POST('/api/v1/reparto'));

export const quitarReparto = async () => datos(await api.DELETE('/api/v1/reparto'));

/** Los países o las cuentas que atiende una persona (vacía: lo que nadie tiene). */
export const guardarCartera = async (usuario: number, cartera: { paises: string[]; cuentas: number[]; version: string }) => {
  datos(await api.PUT('/api/v1/reparto/carteras/{usuario}', { params: { path: { usuario } }, body: cartera }));
};

/** Le da un pedido pendiente a una persona que confirma (`null`: queda libre). */
export const asignarPedido = async (pedido: number, usuario: number | null) => {
  datos(await api.PUT('/api/v1/pedidos/{id}/asignacion', { params: { path: { id: pedido } }, body: { usuario_id: usuario } }));
};

/** Cómo se dice quién tiene un pedido, visto por `yo` (quien tiene la sesión). */
export function textoDeAsignacion(a: Asignacion, yo: number | null | undefined): string {
  const mia = yo != null && a.usuario_id === yo;
  if (a.origen === 'toma') return mia ? 'Lo estás gestionando' : `Lo está gestionando ${a.usuario}`;
  if (a.origen === 'reparto') return mia ? 'Te lo repartieron' : `Repartido a ${a.usuario}`;
  return mia ? 'Te lo asignaron' : `Asignado a ${a.usuario}`;
}

/** GES-05 y GES-06 · Un aviso, un programado o una marca (confirmado o cancelado). */
export const registrarGestion = async (pedido: number, cuerpo: GestionPeticion) =>
  datos(await api.POST('/api/v1/pedidos/{id}/gestiones', { params: { path: { id: pedido } }, body: cuerpo }));

/** GES-07 · Anula una gestión (la propia o, siendo administrador, cualquiera). */
export const anularGestion = async (id: number) => {
  datos(await api.DELETE('/api/v1/gestiones/{id}', { params: { path: { id } } }));
};

/** GES-10 · Una nota con etiquetas. */
export const agregarNota = async (pedido: number, texto: string | null, etiquetas: number[]) =>
  datos(await api.POST('/api/v1/pedidos/{id}/notas', { params: { path: { id: pedido } }, body: { texto, etiquetas } }));

/** GES-10 · Borra una nota (queda en la auditoría); pide `borrar_notas`. */
export const borrarNota = async (id: number) => {
  datos(await api.DELETE('/api/v1/notas/{id}', { params: { path: { id } } }));
};

/** GES-17 · Registra el anticipo del pedido (uno vigente por pedido). */
export const registrarAnticipo = async (pedido: number, cuerpo: AnticipoPeticion) =>
  datos(await api.POST('/api/v1/pedidos/{id}/anticipos', { params: { path: { id: pedido } }, body: cuerpo }));

export const anularAnticipo = async (id: number) => {
  datos(await api.DELETE('/api/v1/anticipos/{id}', { params: { path: { id } } }));
};

/** GES-17 · Sube el comprobante (imagen o PDF, hasta 10 MB) tal cual, sin convertirlo. */
export const subirComprobante = async (archivo: File) =>
  datos(
    await api.POST('/api/v1/archivos', {
      params: { query: { nombre: archivo.name } },
      // El cuerpo va crudo: el servidor reconoce el tipo por sus primeros bytes.
      body: archivo as unknown as string,
      bodySerializer: (cuerpo: unknown) => cuerpo as BodyInit,
      headers: { 'Content-Type': archivo.type || 'application/octet-stream' },
    }),
  );

export const crearEtiqueta = async (nombre: string) => datos(await api.POST('/api/v1/etiquetas', { body: { nombre } }));

export const editarEtiqueta = async (e: { id: number; version: number; nombre: string; activa: boolean; orden: number }) =>
  datos(
    await api.PUT('/api/v1/etiquetas/{id}', {
      params: { path: { id: e.id } },
      body: { version: e.version, nombre: e.nombre, activa: e.activa, orden: e.orden },
    }),
  );

export const borrarEtiqueta = async (id: number) => {
  datos(await api.DELETE('/api/v1/etiquetas/{id}', { params: { path: { id } } }));
};

export const crearMotivo = async (nombre: string, orden = 0) => datos(await api.POST('/api/v1/motivos', { body: { nombre, orden } }));

export const editarMotivo = async (m: { id: number; version: number; nombre: string; activo: boolean; orden: number }) =>
  datos(
    await api.PUT('/api/v1/motivos/{id}', {
      params: { path: { id: m.id } },
      body: { version: m.version, nombre: m.nombre, activo: m.activo, orden: m.orden },
    }),
  );

export const borrarMotivo = async (id: number) => {
  datos(await api.DELETE('/api/v1/motivos/{id}', { params: { path: { id } } }));
};

/** Los motivos de ejemplo de la página de motivos («Otro» al final). */
export const MOTIVOS_DE_EJEMPLO: { nombre: string; orden: number }[] = [
  { nombre: 'Ya no lo quiere', orden: 0 },
  { nombre: 'No hizo el pedido', orden: 0 },
  { nombre: 'Pedido duplicado', orden: 0 },
  { nombre: 'No contesta', orden: 0 },
  { nombre: 'Precio o costo del envío', orden: 0 },
  { nombre: 'Demora en la entrega', orden: 0 },
  { nombre: 'Datos errados', orden: 0 },
  { nombre: 'Otro', orden: 1 },
];

export type Marca = 'confirmado' | 'cancelado';

/**
 * GES-06 · Marcar confirmado o cancelado. Con motivos activos, «Cancelado» primero pregunta por qué (`eligiendo`); sin
 * motivos, cancela de una. Si los motivos cambiaron mientras tanto, el servidor pide uno: se recargan y se pregunta.
 */
export function useMarcar(pedido: number, alMarcar: (gestion: Gestion) => void, habilitada = true) {
  const motivos = useMotivos(habilitada);
  const [eligiendo, setEligiendo] = useState(false);
  const marcar = useMutation({
    mutationFn: ({ resultado, motivo }: { resultado: Marca; motivo?: number }) =>
      registrarGestion(pedido, { resultado, motivo_id: motivo ?? null }),
    onSuccess: (r) => {
      setEligiendo(false);
      alMarcar(r.gestion);
    },
    onError: (error) => {
      if (error instanceof ErrorApi && error.campo('motivo_id')) {
        void motivos.refetch();
        setEligiendo(true);
      }
    },
  });
  const activos = (motivos.data ?? []).filter((m) => m.activo);
  return {
    marcar,
    activos,
    eligiendo,
    confirmar: () => {
      setEligiendo(false);
      marcar.mutate({ resultado: 'confirmado' });
    },
    cancelar: () => {
      marcar.reset();
      if (activos.length > 0) setEligiendo(true);
      else marcar.mutate({ resultado: 'cancelado' });
    },
    elegir: (motivo: number) => marcar.mutate({ resultado: 'cancelado', motivo }),
    volver: () => {
      marcar.reset();
      setEligiendo(false);
    },
  };
}
