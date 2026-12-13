import { useState } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { api, datos } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';
import { fechaYHora } from '@compartido/formato/fecha';
import { PERMISOS } from '@compartido/formato/permisos';
import { CopiarEnlace, Mensaje } from '@compartido/ui';

import {
  actualizarMiembro,
  asignarPermisos,
  direccion,
  enlaceDeAcceso,
  type Miembro,
  type Perfil,
  type Permiso,
} from './consultas';

type Enlace = components['schemas']['EnlaceGeneradoRespuesta'];

const transferir = async (usuario_id: number) =>
  datos(await api.POST('/api/v1/empresa/propietario', { body: { usuario_id } }));

const ESTADO: Record<string, { texto: string; clase: string }> = {
  pendiente: { texto: 'Pendiente', clase: 'alerta' },
  activo: { texto: 'Activo', clase: 'bien' },
  bloqueado: { texto: 'Bloqueado', clase: 'mal' },
};

function TarjetaMiembro({ miembro, perfiles, yo, soyPropietario }: { miembro: Miembro; perfiles: Perfil[]; yo: number; soyPropietario: boolean }) {
  const [permisos, setPermisos] = useState<Permiso[]>(miembro.permisos);
  const [perfil, setPerfil] = useState('');
  const [enlace, setEnlace] = useState<Enlace | null>(null);
  const cambio = useCambio(actualizarMiembro, ['equipo']);
  const guardarPermisos = useCambio(asignarPermisos, ['equipo']);
  const generarEnlace = useCambio(enlaceDeAcceso, []);
  const transferencia = useCambio(transferir, ['equipo', 'mis-empresas']);
  const usuario = miembro.usuario_id;
  const renombrar = () => {
    const nombre = window.prompt(`Nombre visible de ${miembro.nombre_visible} en el equipo`, miembro.nombre_visible);
    if (nombre && nombre !== miembro.nombre_visible) cambio.mutate({ usuario, cambios: { nombre_visible: nombre } });
  };
  const tocable = !miembro.es_propietario && miembro.usuario_id !== yo;
  const confirmador = miembro.rol === 'confirmador';
  const estado = ESTADO[miembro.estado] ?? { texto: miembro.estado, clase: '' };
  const cambiosSinGuardar = [...permisos].sort().join() !== [...miembro.permisos].sort().join();
  const alternar = (clave: Permiso) =>
    setPermisos((actuales) => (actuales.includes(clave) ? actuales.filter((p) => p !== clave) : [...actuales, clave]));

  return (
    <li className="tarjeta" aria-label={miembro.nombre_visible}>
      <div className="fila">
        <span>
          <span className="nombre">{miembro.nombre_visible}</span>{' '}
          <span className="pequeno">{miembro.usuario}</span>
        </span>
        <span>
          <span className={`insignia ${estado.clase}`}>{estado.texto}</span>{' '}
          <span className="insignia">{confirmador ? 'Confirmador' : 'Administrador'}</span>
          {miembro.es_propietario && <span className="insignia bien"> Propietario</span>}
        </span>
      </div>
      <div className="pequeno">
        Último ingreso: {fechaYHora(miembro.ultimo_acceso_en)}
        {!miembro.cuenta_activada && ' · aún no define su contraseña'}
      </div>

      {confirmador && miembro.estado !== 'pendiente' && (
        <fieldset className="permisos" aria-label={`Permisos de ${miembro.nombre_visible}`}>
          {PERMISOS.map(({ clave, texto }) => (
            <label key={clave}>
              <input type="checkbox" checked={permisos.includes(clave)} onChange={() => alternar(clave)} disabled={!tocable} />
              {texto}
            </label>
          ))}
        </fieldset>
      )}

      {tocable && (
        <div className="acciones">
          {miembro.estado === 'pendiente' && (
            <button type="button" className="boton primario" onClick={() => cambio.mutate({ usuario, cambios: { accion: 'aprobar' } })}>
              Aprobar
            </button>
          )}
          {miembro.estado !== 'bloqueado' ? (
            <button type="button" className="boton peligro" onClick={() => cambio.mutate({ usuario, cambios: { accion: 'bloquear' } })}>
              Bloquear
            </button>
          ) : (
            <button type="button" className="boton" onClick={() => cambio.mutate({ usuario, cambios: { accion: 'reactivar' } })}>
              Reactivar
            </button>
          )}
          <button
            type="button"
            className="boton"
            onClick={() => cambio.mutate({ usuario, cambios: { rol: confirmador ? 'administrador' : 'confirmador' } })}
          >
            {confirmador ? 'Hacer administrador' : 'Quitar administrador'}
          </button>
          {confirmador && cambiosSinGuardar && (
            <button type="button" className="boton primario" onClick={() => guardarPermisos.mutate({ usuario, permisos })}>
              Guardar permisos
            </button>
          )}
          {confirmador && perfiles.length > 0 && (
            <>
              <label className="oculto" htmlFor={`perfil-${usuario}`}>
                Perfil para {miembro.nombre_visible}
              </label>
              <select id={`perfil-${usuario}`} className="boton" value={perfil} onChange={(e) => setPerfil(e.target.value)}>
                <option value="">Aplicar perfil…</option>
                {perfiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.nombre}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="boton"
                disabled={!perfil}
                onClick={() =>
                  guardarPermisos.mutate(
                    { usuario, perfil: Number(perfil) },
                    { onSuccess: (nuevos) => setPermisos(nuevos) },
                  )
                }
              >
                Aplicar
              </button>
            </>
          )}
          <button type="button" className="boton" onClick={() => generarEnlace.mutate(usuario, { onSuccess: setEnlace })}>
            Enlace de acceso
          </button>
        </div>
      )}
      <div className="acciones">
        <button type="button" className="boton" onClick={renombrar}>
          Cambiar nombre
        </button>
        {soyPropietario && miembro.estado === 'activo' && miembro.usuario_id !== yo && (
          <button
            type="button"
            className="boton peligro"
            onClick={() => {
              if (window.confirm(`¿Transferir la propiedad a ${miembro.nombre_visible}? Tú seguirás como administrador.`)) {
                transferencia.mutate(usuario);
              }
            }}
          >
            Hacer propietario
          </button>
        )}
      </div>
      {enlace && (
        <div className="pequeno">
          {enlace.proposito === 'activacion' ? 'Enlace para que defina su contraseña' : 'Enlace para restablecer su contraseña'} (vence{' '}
          {fechaYHora(enlace.expira_en)}):
          <CopiarEnlace etiqueta={`Enlace de acceso de ${miembro.nombre_visible}`} enlace={direccion('/acceso/enlace', enlace.codigo)} />
        </div>
      )}
      <Mensaje error={cambio.error ?? guardarPermisos.error ?? generarEnlace.error ?? transferencia.error} />
    </li>
  );
}

/** EMP-10 a EMP-14 e IDN-07 · Los miembros, pendientes primero. */
export function Miembros({ miembros, perfiles, yo, soyPropietario }: { miembros: Miembro[]; perfiles: Perfil[]; yo: number; soyPropietario: boolean }) {
  return (
    <ul className="lista" aria-label="Miembros del equipo">
      {miembros.map((miembro) => (
        <TarjetaMiembro
          key={`${miembro.usuario_id}-${miembro.permisos.join()}`}
          miembro={miembro}
          perfiles={perfiles}
          yo={yo}
          soyPropietario={soyPropietario}
        />
      ))}
    </ul>
  );
}
