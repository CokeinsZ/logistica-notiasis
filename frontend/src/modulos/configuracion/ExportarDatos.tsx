import { useMutation } from '@tanstack/react-query';

import { api, datos } from '@compartido/api/cliente';
import { guardarDescarga } from '@compartido/api/descarga';
import { Mensaje } from '@compartido/ui';

/** EMP-19 · El ZIP con todos los datos de la empresa, con el nombre que pone el servidor. */
async function descargarDatos() {
  const resultado = await api.GET('/api/v1/empresa/exportacion', { parseAs: 'blob' });
  guardarDescarga(datos(resultado) as Blob, resultado.response, 'datos-de-la-empresa.zip');
}

/** EMP-19 · Llevarse los datos de la empresa, p. ej. antes de cerrarla (solo el propietario). */
export function ExportarDatos() {
  const descarga = useMutation({ mutationFn: descargarDatos });
  return (
    <section aria-labelledby="titulo-exportar">
      <h2 id="titulo-exportar">Los datos de la empresa</h2>
      <div className="tarjeta">
        <p>
          Descarga en un ZIP todo lo que la empresa guarda en la plataforma: pedidos, clientes, gestiones, productos,
          envíos, cortes, el equipo, la auditoría y los comprobantes de los anticipos. Cada tabla va en un archivo CSV
          que se abre con Excel, y el archivo LEEME.txt explica cada uno.
        </p>
        <p className="pequeno">
          Sirve para guardar una copia o para llevarse los datos antes de cerrar la empresa. No lleva contraseñas ni
          tokens de Dropi, y queda en la auditoría. Solo tú, como propietario, ves esta opción.
        </p>
        <button type="button" className="boton" disabled={descarga.isPending} onClick={() => descarga.mutate()}>
          {descarga.isPending ? 'Preparando el ZIP…' : 'Descargar todos los datos'}
        </button>
        <Mensaje error={descarga.error} exito={descarga.isSuccess ? 'Listo: el ZIP está en tus descargas.' : null} />
      </div>
    </section>
  );
}
