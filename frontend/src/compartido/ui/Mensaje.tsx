import { ErrorApi, mensajeDeError } from '../api/cliente';

/** Mensaje de éxito o de error de un formulario. Los errores por campo se muestran en el campo. */
export function Mensaje({ error, exito }: { error?: unknown; exito?: string | null }) {
  if (error) {
    const conCampos = error instanceof ErrorApi && (error.problema.errores?.length ?? 0) > 0;
    return (
      <p className="mensaje error" role="alert">
        {conCampos ? 'Revisa los datos marcados.' : mensajeDeError(error)}
      </p>
    );
  }
  if (exito) {
    return (
      <p className="mensaje bien" role="status">
        {exito}
      </p>
    );
  }
  return null;
}
