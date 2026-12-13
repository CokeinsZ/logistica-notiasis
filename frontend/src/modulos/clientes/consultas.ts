import { useQuery } from '@tanstack/react-query';

import { api, datos, empresaElegida } from '@compartido/api/cliente';

import type { TipoDeMarca } from './textos';

/** CLI-04 · Las marcas vigentes de un cliente. */
export function useMarcasDelCliente(cliente: number) {
  return useQuery({
    queryKey: ['clientes', empresaElegida(), cliente, 'marcas'],
    queryFn: async () => datos(await api.GET('/api/v1/clientes/{id}/marcas', { params: { path: { id: cliente } } })),
  });
}

export const marcarCliente = async (cliente: number, tipo: TipoDeMarca, motivo: string) =>
  datos(await api.POST('/api/v1/clientes/{id}/marcas', { params: { path: { id: cliente } }, body: { tipo, motivo } }));

export const quitarMarca = async (cliente: number, id: number) => {
  datos(await api.DELETE('/api/v1/clientes/{cliente}/marcas/{id}', { params: { path: { cliente, id } } }));
};
