import type { components } from '../api/esquema';

export type Permiso = components['schemas']['Permiso'];

/** Textos de los permisos (los mismos de `contratos::acceso::Permiso`), en el orden en que se muestran. */
export const PERMISOS: { clave: Permiso; texto: string }[] = [
  { clave: 'gestionar_pedidos', texto: 'Gestionar pedidos (Mi día y notas)' },
  { clave: 'ver_pedidos', texto: 'Ver pedidos y tablero' },
  { clave: 'ver_clientes', texto: 'Ver datos de clientes' },
  { clave: 'ver_valores', texto: 'Ver valores $' },
  { clave: 'exportar', texto: 'Descargar listas' },
  { clave: 'editar_envios', texto: 'Editar transportadoras y oficinas' },
  { clave: 'borrar_notas', texto: 'Borrar notas' },
  { clave: 'gestionar_productos', texto: 'Gestionar productos y precios' },
  { clave: 'ver_desempeno', texto: 'Ver desempeño y cortes' },
  { clave: 'gestionar_seguimiento', texto: 'Gestionar novedades y oficinas' },
];
