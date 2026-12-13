import { useMutation } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';

import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { Campo, Mensaje } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import { borrarMotivo, crearMotivo, editarMotivo, MOTIVOS_DE_EJEMPLO, useMotivos, useRecargarGestion, type Motivo } from './consultas';

function FilaMotivo({ motivo, alCambiar }: { motivo: Motivo; alCambiar: () => void }) {
  const [editando, setEditando] = useState(false);
  const [nombre, setNombre] = useState(motivo.nombre);
  const editar = useMutation({
    mutationFn: (cambios: Partial<Pick<Motivo, 'nombre' | 'activo' | 'orden'>>) => editarMotivo({ ...motivo, ...cambios }),
    onSuccess: () => {
      setEditando(false);
      alCambiar();
    },
  });
  const borrar = useMutation({ mutationFn: () => borrarMotivo(motivo.id), onSuccess: alCambiar });
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    editar.mutate({ nombre });
  };
  const error = editar.error ?? borrar.error;
  return (
    <li className="tarjeta" aria-label={motivo.nombre}>
      {editando ? (
        <form onSubmit={enviar} aria-label={`Editar ${motivo.nombre}`}>
          <Campo
            etiqueta="Nombre"
            maxLength={60}
            value={nombre}
            onChange={(e) => setNombre(e.target.value)}
            error={editar.error instanceof ErrorApi ? editar.error.campo('nombre') : undefined}
            ayuda="Cambia también cómo se ven los pedidos que ya lo tienen."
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
            <span className="nombre">{motivo.nombre}</span>
            <span className={motivo.activo ? 'insignia bien' : 'insignia'}>{motivo.activo ? 'Activo' : 'Desactivado'}</span>
          </div>
          <div className="pequeno">
            {motivo.gestiones === 0 ? 'Sin usar' : motivo.gestiones === 1 ? 'En 1 cancelado' : `En ${motivo.gestiones} cancelados`}
          </div>
          <div className="acciones">
            <button type="button" className="boton" onClick={() => setEditando(true)}>
              Cambiar nombre
            </button>
            <button type="button" className="boton" disabled={editar.isPending} onClick={() => editar.mutate({ activo: !motivo.activo })}>
              {motivo.activo ? 'Desactivar' : 'Activar'}
            </button>
            {motivo.gestiones === 0 && (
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

/** CFG-04 · Los motivos de cancelación (hasta 30 activos). Con alguno activo, quien cancela un pedido elige por qué
 * (GES-06) y el desempeño los cuenta por producto (REP-07). Uno que ya está en pedidos no se borra: se desactiva. */
export function PaginaMotivos() {
  const { esAdministrador } = useEmpresa();
  const recargar = useRecargarGestion();
  const motivos = useMotivos();
  const [nombre, setNombre] = useState('');
  const alCambiar = () => {
    void motivos.refetch();
    recargar();
  };
  const crear = useMutation({
    mutationFn: () => crearMotivo(nombre.trim()),
    onSuccess: () => {
      setNombre('');
      void motivos.refetch();
    },
  });
  // Los de ejemplo, uno por uno; los que ya existen se saltan.
  const ejemplos = useMutation({
    mutationFn: async () => {
      for (const m of MOTIVOS_DE_EJEMPLO) {
        try {
          await crearMotivo(m.nombre, m.orden);
        } catch (error) {
          if (!(error instanceof ErrorApi && error.estado === 409)) throw error;
        }
      }
    },
    onSettled: () => void motivos.refetch(),
  });
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    crear.mutate();
  };
  const lista = motivos.data ?? [];

  return (
    <section aria-labelledby="titulo-motivos">
      <h2 id="titulo-motivos">Motivos de cancelación</h2>
      <p className="pequeno">
        Con algún motivo activo, quien cancela un pedido elige por qué («Ya no lo quiere», «Pedido duplicado»…). En Desempeño se ven por
        producto. Sin motivos, se cancela sin preguntar.
      </p>
      {!esAdministrador && <p className="aviso">Solo los administradores cambian los motivos.</p>}
      {esAdministrador && (
        <form className="tarjeta" aria-label="Nuevo motivo" onSubmit={enviar}>
          <Campo
            etiqueta="Nuevo motivo"
            maxLength={60}
            value={nombre}
            onChange={(e) => setNombre(e.target.value)}
            error={crear.error instanceof ErrorApi ? crear.error.campo('nombre') : undefined}
          />
          <div className="acciones">
            <button type="submit" className="boton primario" disabled={crear.isPending || nombre.trim().length < 2}>
              Agregar motivo
            </button>
          </div>
          <Mensaje error={crear.error} />
        </form>
      )}
      {motivos.isPending && <p className="cargando">Cargando…</p>}
      {motivos.data && lista.length === 0 && (
        <div className="vacio">
          <p>Todavía no hay motivos: se cancela sin preguntar por qué.</p>
          {esAdministrador && (
            <>
              <button type="button" className="boton" disabled={ejemplos.isPending} onClick={() => ejemplos.mutate()}>
                Agregar los motivos de ejemplo
              </button>
              <p className="pequeno">{MOTIVOS_DE_EJEMPLO.map((m) => m.nombre).join(' · ')}</p>
              <Mensaje error={ejemplos.error} />
            </>
          )}
        </div>
      )}
      <ul className="lista" aria-label="Motivos">
        {lista.map((m) =>
          esAdministrador ? (
            <FilaMotivo key={`${m.id}-${m.version}`} motivo={m} alCambiar={alCambiar} />
          ) : (
            <li key={m.id} className="tarjeta" aria-label={m.nombre}>
              <span className="nombre">{m.nombre}</span>
            </li>
          ),
        )}
      </ul>
    </section>
  );
}
