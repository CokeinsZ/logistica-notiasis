import { useQuery } from '@tanstack/react-query';

import { api, datos, empresaElegida } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';

export type Producto = components['schemas']['ProductoRespuesta'];
export type Proveedor = components['schemas']['ProveedorRespuesta'];
export type PrecioDeProducto = components['schemas']['PrecioDeProducto'];
type ProductoPeticion = components['schemas']['ProductoPeticion'];
type ProveedorPeticion = components['schemas']['ProveedorPeticion'];

/** PRO-01 · Los productos con sus precios de hoy. Los desactivados solo llegan a quien los gestiona. */
export function useProductos(incluirInactivos: boolean) {
  return useQuery({
    queryKey: ['productos', empresaElegida(), incluirInactivos],
    queryFn: async () =>
      datos(await api.GET('/api/v1/productos', { params: { query: { incluir_inactivos: incluirInactivos } } })),
  });
}

/** PRO-03 · Los precios que ha tenido un producto. */
export function useHistorialDePrecios(producto: number) {
  return useQuery({
    queryKey: ['productos', empresaElegida(), 'precios', producto],
    queryFn: async () => datos(await api.GET('/api/v1/productos/{id}/precios', { params: { path: { id: producto } } })),
  });
}

/** PRO-05 · Los proveedores (solo para quien gestiona productos). */
export function useProveedores(incluirInactivos: boolean, activo = true) {
  return useQuery({
    queryKey: ['proveedores', empresaElegida(), incluirInactivos],
    queryFn: async () =>
      datos(await api.GET('/api/v1/proveedores', { params: { query: { incluir_inactivos: incluirInactivos } } })),
    enabled: activo,
  });
}

/** Lo que se edita: `id` nulo es uno nuevo; `version` es la que se leyó. */
interface Edicion<T> {
  id: number | null;
  version: number;
  datos: T;
}

export const guardarProducto = async ({ id, version, datos: cuerpo }: Edicion<ProductoPeticion>) =>
  id === null
    ? datos(await api.POST('/api/v1/productos', { body: cuerpo }))
    : datos(await api.PUT('/api/v1/productos/{id}', { params: { path: { id } }, body: { ...cuerpo, version } }));

export const guardarProveedor = async ({ id, version, datos: cuerpo }: Edicion<ProveedorPeticion>) =>
  id === null
    ? datos(await api.POST('/api/v1/proveedores', { body: cuerpo }))
    : datos(await api.PUT('/api/v1/proveedores/{id}', { params: { path: { id } }, body: { ...cuerpo, version } }));

export type ProductoNuevo = components['schemas']['ProductoNuevoPeticion'];

/** PED-08 · Agrega de una vez los que llegan en los pedidos sin estar en el catálogo: devuelve los agregados y
 * los omitidos con su motivo (ya estaban, o un ID es de otro). */
export const agregarProductos = async (productos: ProductoNuevo[]) =>
  datos(await api.POST('/api/v1/productos/varios', { body: { productos } }));
