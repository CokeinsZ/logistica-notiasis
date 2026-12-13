import { useQuery } from '@tanstack/react-query';

import { api, datos, empresaElegida } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';
import { componer, DATOS, lineaDeDato } from '@compartido/formato/whatsapp';

export type Plantilla = components['schemas']['PlantillaRespuesta'];
export type PlantillaPeticion = components['schemas']['PlantillaPeticion'];
export type Variable = components['schemas']['VariableRespuesta'];

/** Dónde sale una plantilla en el WhatsApp (las claves de la API). */
export type Contexto = 'confirmacion' | 'novedad' | 'oficina';

/** Los contextos de las plantillas, en el orden de la lista (GES-18, GES-19). */
export const CONTEXTOS: { clave: Contexto; titulo: string; donde: string }[] = [
  { clave: 'confirmacion', titulo: 'Confirmación', donde: 'En Mi día, para confirmar los pedidos pendientes.' },
  { clave: 'novedad', titulo: 'Novedades', donde: 'En «Novedades y oficina», para los pedidos con una novedad de la transportadora.' },
  { clave: 'oficina', titulo: 'Oficina', donde: 'En «Novedades y oficina», para los pedidos que esperan en una oficina.' },
];

export function tituloDeContexto(contexto: string): string {
  return CONTEXTOS.find((c) => c.clave === contexto)?.titulo ?? contexto;
}

/** Las variables que van en las plantillas de un contexto (las demás son solo de otro, p. ej. `{oficina}`). */
export const delContexto = (variables: Variable[], contexto: string) => variables.filter((v) => !v.solo_en || v.solo_en === contexto);

/** Las `{variables}` escritas que son de otro contexto (el servidor no las acepta), con el suyo. */
export function deOtroContexto(mensaje: string, variables: Variable[], contexto: string): { clave: string; contexto: string }[] {
  const escritas = new Set([...mensaje.matchAll(/\{([A-Za-z0-9_]+)\}/g)].map((m) => m[1] ?? ''));
  return variables
    .filter((v) => v.solo_en && v.solo_en !== contexto && escritas.has(v.clave))
    .map((v) => ({ clave: v.clave, contexto: v.solo_en ?? '' }));
}

/** NOT-01 · Las plantillas (todas para un administrador) y las variables que se pueden escribir. */
export function usePlantillas() {
  return useQuery({
    queryKey: ['plantillas', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/plantillas')),
  });
}

export const crearPlantilla = async (cuerpo: PlantillaPeticion) => datos(await api.POST('/api/v1/plantillas', { body: cuerpo }));

export const editarPlantilla = async (id: number, version: number, cuerpo: PlantillaPeticion) =>
  datos(await api.PUT('/api/v1/plantillas/{id}', { params: { path: { id } }, body: { ...cuerpo, version } }));

export const borrarPlantilla = async (id: number) => {
  datos(await api.DELETE('/api/v1/plantillas/{id}', { params: { path: { id } } }));
};

/** Los grupos de las variables, en el orden en que se muestran. */
export const GRUPOS: { clave: string; nombre: string }[] = [
  { clave: 'pedido', nombre: 'Pedido' },
  { clave: 'cliente', nombre: 'Cliente' },
  { clave: 'envio', nombre: 'Envío' },
  { clave: 'tienda', nombre: 'Tienda' },
];

/** La vista previa mientras se escribe: cada `{variable}` conocida por su ejemplo y `{datos}` por los ejemplos de
 * los datos marcados (como el servidor). */
export function vistaPrevia(mensaje: string, variables: Variable[], marcados: string[] = []): string {
  const relleno = mensaje.replace(/\{([A-Za-z0-9_]+)\}/g, (completa, clave: string) => variables.find((v) => v.clave === clave)?.ejemplo ?? completa);
  const lineas = variables.filter((v) => v.etiqueta && marcados.includes(v.clave)).map((v) => lineaDeDato(v.etiqueta ?? v.clave, v.ejemplo));
  return componer(relleno, lineas);
}

/** Las `{variables}` escritas que no existen (el servidor no las acepta). */
export function desconocidas(mensaje: string, variables: Variable[]): string[] {
  const claves = new Set([...variables.map((v) => v.clave), DATOS]);
  return [...mensaje.matchAll(/\{([A-Za-z0-9_]+)\}/g)].map((m) => m[1] ?? '').filter((clave) => !claves.has(clave));
}
