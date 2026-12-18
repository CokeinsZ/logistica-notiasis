import { useMutation } from '@tanstack/react-query';

import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { useEmpresa } from '@modulos/cascaron';

import { pedirSincronizacion } from './consultas';

/** DRO-06 · «Traer de Dropi»: adelanta la sincronización de todas las cuentas (o, con una tienda elegida arriba,
 * la de esa tienda) sin quedarse esperando; los pedidos llegan en vivo. Para quien ve o gestiona pedidos. */
export function TraerDeDropi() {
  const { puede } = useEmpresa();
  const traer = useMutation({ mutationFn: () => pedirSincronizacion({ tipo: 'rapida' }) });
  if (!puede('ver_pedidos') && !puede('gestionar_pedidos')) return null;
  const sinCuentas = traer.error instanceof ErrorApi && traer.error.codigo === 'sin_cuentas_dropi';
  return (
    <div className="traer">
      <button type="button" className="boton" disabled={traer.isPending} onClick={() => traer.mutate()}>
        Traer de Dropi
      </button>
      <span className="pequeno" role="status">
        {traer.isSuccess && 'Pedido a Dropi: los cambios llegan en unos segundos.'}
        {sinCuentas && 'No hay cuentas de Dropi sincronizando.'}
        {traer.error && !sinCuentas && mensajeDeError(traer.error)}
      </span>
    </div>
  );
}
