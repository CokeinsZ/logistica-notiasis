import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, api, datos } from '@compartido/api/cliente';
import { PERMISOS } from '@compartido/formato/permisos';
import { Campo, Mensaje } from '@compartido/ui';

import { type Perfil, type Permiso } from './consultas';

type Datos = { nombre: string; descripcion: string; permisos: Permiso[] };

const guardar = async ({ id, datos: d }: { id: number | null; datos: Datos }) => {
  const cuerpo = { nombre: d.nombre, descripcion: d.descripcion || null, permisos: d.permisos };
  return id === null
    ? datos(await api.POST('/api/v1/perfiles', { body: cuerpo }))
    : datos(await api.PUT('/api/v1/perfiles/{id}', { params: { path: { id } }, body: cuerpo }));
};
const borrar = async (id: number) => datos(await api.DELETE('/api/v1/perfiles/{id}', { params: { path: { id } } }));

/** EMP-15 · Perfiles de permisos de la empresa (los que se aplican a los confirmadores). */
export function Perfiles({ perfiles }: { perfiles: Perfil[] }) {
  const [editando, setEditando] = useState<{ id: number | null; datos: Datos } | null>(null);
  const guardado = useCambio(guardar, ['perfiles']);
  const borrado = useCambio(borrar, ['perfiles']);
  const texto = (clave: Permiso) => PERMISOS.find((p) => p.clave === clave)?.texto ?? clave;
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    if (editando) guardado.mutate(editando, { onSuccess: () => setEditando(null) });
  };

  return (
    <>
      <ul className="lista" aria-label="Perfiles de permisos">
        {perfiles.map((p) => (
          <li key={p.id} className="tarjeta">
            <div className="fila">
              <span className="nombre">{p.nombre}</span>
              <span className="acciones">
                <button
                  type="button"
                  className="boton"
                  onClick={() => setEditando({ id: p.id, datos: { nombre: p.nombre, descripcion: p.descripcion ?? '', permisos: p.permisos } })}
                >
                  Editar
                </button>
                <button
                  type="button"
                  className="boton peligro"
                  onClick={() => {
                    if (window.confirm(`¿Borrar el perfil «${p.nombre}»? Los permisos ya aplicados no cambian.`)) borrado.mutate(p.id);
                  }}
                >
                  Borrar
                </button>
              </span>
            </div>
            {p.descripcion && <div className="pequeno">{p.descripcion}</div>}
            <div className="pequeno">{p.permisos.map(texto).join(' · ') || 'Sin permisos'}</div>
          </li>
        ))}
      </ul>
      {editando ? (
        <form className="tarjeta" onSubmit={enviar} aria-label={editando.id === null ? 'Perfil nuevo' : 'Editar perfil'}>
          <Campo
            etiqueta="Nombre del perfil"
            value={editando.datos.nombre}
            onChange={(e) => setEditando({ ...editando, datos: { ...editando.datos, nombre: e.target.value } })}
            error={guardado.error instanceof ErrorApi ? guardado.error.campo('nombre') : undefined}
          />
          <Campo
            etiqueta="Descripción (opcional)"
            value={editando.datos.descripcion}
            onChange={(e) => setEditando({ ...editando, datos: { ...editando.datos, descripcion: e.target.value } })}
          />
          <fieldset className="permisos" aria-label="Permisos del perfil">
            {PERMISOS.map(({ clave, texto: t }) => (
              <label key={clave}>
                <input
                  type="checkbox"
                  checked={editando.datos.permisos.includes(clave)}
                  onChange={() => {
                    const actuales = editando.datos.permisos;
                    const permisos = actuales.includes(clave) ? actuales.filter((x) => x !== clave) : [...actuales, clave];
                    setEditando({ ...editando, datos: { ...editando.datos, permisos } });
                  }}
                />
                {t}
              </label>
            ))}
          </fieldset>
          <div className="acciones">
            <button type="submit" className="boton primario" disabled={guardado.isPending}>
              Guardar perfil
            </button>
            <button type="button" className="boton" onClick={() => setEditando(null)}>
              Cancelar
            </button>
          </div>
          <Mensaje error={guardado.error} />
        </form>
      ) : (
        <button type="button" className="boton" onClick={() => setEditando({ id: null, datos: { nombre: '', descripcion: '', permisos: [] } })}>
          Nuevo perfil
        </button>
      )}
      <Mensaje error={borrado.error} />
    </>
  );
}
