import { useMutation, useQueryClient } from '@tanstack/react-query';

import { ErrorApi } from './cliente';

/** Una mutación que, al terminar bien, recarga las consultas que empiezan por las claves indicadas.
 *  También las recarga si otra persona cambió el registro (409 `registro_cambiado`): así, al volver a
 *  abrirlo, se edita lo que hay ahora. */
export function useCambio<E, R>(funcion: (entrada: E) => Promise<R>, recargar: string[]) {
  const consultas = useQueryClient();
  const recargarTodo = () =>
    Promise.all(recargar.map((clave) => consultas.invalidateQueries({ queryKey: [clave] })));
  return useMutation({
    mutationFn: funcion,
    onSuccess: async () => {
      await recargarTodo();
    },
    onError: async (error) => {
      if (error instanceof ErrorApi && error.codigo === 'registro_cambiado') await recargarTodo();
    },
  });
}
