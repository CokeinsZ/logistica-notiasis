import { useMutation } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';

import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { Campo, Mensaje } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import { borrarEtiqueta, crearEtiqueta, editarEtiqueta, useEtiquetas, useRecargarGestion, type Etiqueta } from './consultas';

function FilaEtiqueta({ etiqueta, alCambiar }: { etiqueta: Etiqueta; alCambiar: () => void }) {
  const [editando, setEditando] = useState(false);
  const [nombre, setNombre] = useState(etiqueta.nombre);
  const editar = useMutation({
    mutationFn: (cambios: Partial<Pick<Etiqueta, 'nombre' | 'activa' | 'orden'>>) => editarEtiqueta({ ...etiqueta, ...cambios }),
    onSuccess: () => {
      setEditando(false);
      alCambiar();
    },
  });
  const borrar = useMutation({ mutationFn: () => borrarEtiqueta(etiqueta.id), onSuccess: alCambiar });
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    editar.mutate({ nombre });
  };
  const error = editar.error ?? borrar.error;
  return (
    <li className="tarjeta" aria-label={etiqueta.nombre}>
      {editando ? (
        <form onSubmit={enviar} aria-label={`Editar ${etiqueta.nombre}`}>
          <Campo
            etiqueta="Nombre"
            maxLength={40}
            value={nombre}
            onChange={(e) => setNombre(e.target.value)}
            error={editar.error instanceof ErrorApi ? editar.error.campo('nombre') : undefined}
          />
          <div className="acciones">
            <button type="submit" className="boton primario" disabled={editar.isPending}>
              Guardar
            </button>
            <button type="button" className="boton" onClick={() => setEditando(false)}>
              Cancelar
            </button>
          </div>
        </form>
      ) : (
        <>
          <div className="fila">
            <span className="nombre">{etiqueta.nombre}</span>
            <span className={etiqueta.activa ? 'insignia bien' : 'insignia'}>{etiqueta.activa ? 'Activa' : 'Desactivada'}</span>
          </div>
          <div className="pequeno">{etiqueta.notas === 1 ? 'En 1 nota' : `En ${etiqueta.notas} notas`}</div>
          <div className="acciones">
            <button type="button" className="boton" onClick={() => setEditando(true)}>
              Cambiar nombre
            </button>
            <button type="button" className="boton" disabled={editar.isPending} onClick={() => editar.mutate({ activa: !etiqueta.activa })}>
              {etiqueta.activa ? 'Desactivar' : 'Activar'}
            </button>
            {etiqueta.notas === 0 && (
              <button type="button" className="boton peligro" disabled={borrar.isPending} onClick={() => borrar.mutate()}>
                Borrar
              </button>
            )}
          </div>
        </>
      )}
      {error && !(error instanceof ErrorApi && error.campo('nombre')) && (
        <p className="mensaje error" role="alert">
          {mensajeDeError(error)}
        </p>
      )}
    </li>
  );
}

/** CFG-03 · Las etiquetas de las notas (hasta 40 activas). Una que ya está en notas no se borra: se
 * desactiva y deja de salir al escribir una nota. */
export function PaginaEtiquetas() {
  const { esAdministrador } = useEmpresa();
  const recargar = useRecargarGestion();
  const etiquetas = useEtiquetas();
  const [nombre, setNombre] = useState('');
  const crear = useMutation({
    mutationFn: () => crearEtiqueta(nombre.trim()),
    onSuccess: () => {
      setNombre('');
      void etiquetas.refetch();
    },
  });
  const alCambiar = () => {
    void etiquetas.refetch();
    recargar();
  };
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    crear.mutate();
  };
  const lista = etiquetas.data ?? [];

  return (
    <section aria-labelledby="titulo-etiquetas">
      <h2 id="titulo-etiquetas">Etiquetas de las notas</h2>
      <p className="pequeno">Sirven para marcar las notas de un pedido («No contesta», «Pidió cambio de dirección»…).</p>
      {!esAdministrador && <p className="aviso">Solo los administradores cambian las etiquetas.</p>}
      {esAdministrador && (
        <form className="tarjeta" aria-label="Nueva etiqueta" onSubmit={enviar}>
          <Campo
            etiqueta="Nueva etiqueta"
            maxLength={40}
            value={nombre}
            onChange={(e) => setNombre(e.target.value)}
            error={crear.error instanceof ErrorApi ? crear.error.campo('nombre') : undefined}
          />
          <div className="acciones">
            <button type="submit" className="boton primario" disabled={crear.isPending || !nombre.trim()}>
              Agregar etiqueta
            </button>
          </div>
          <Mensaje error={crear.error} />
        </form>
      )}
      {etiquetas.isPending && <p className="cargando">Cargando…</p>}
      {etiquetas.data && lista.length === 0 && <p className="vacio">Todavía no hay etiquetas.</p>}
      <ul className="lista" aria-label="Etiquetas">
        {lista.map((e) =>
          esAdministrador ? (
            <FilaEtiqueta key={`${e.id}-${e.version}`} etiqueta={e} alCambiar={alCambiar} />
          ) : (
            <li key={e.id} className="tarjeta" aria-label={e.nombre}>
              <span className="nombre">{e.nombre}</span>
            </li>
          ),
        )}
      </ul>
    </section>
  );
}
