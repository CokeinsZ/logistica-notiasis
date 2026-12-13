import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, api, datos } from '@compartido/api/cliente';
import { fechaYHora } from '@compartido/formato/fecha';
import { Campo, CopiarEnlace, Mensaje } from '@compartido/ui';

import { direccion, useInvitaciones, type Perfil } from './consultas';

type Nueva = { tipo: 'personal' | 'abierta'; rol?: 'administrador' | 'confirmador'; perfil?: number | null; nombre_sugerido?: string | null };

const crear = async (nueva: Nueva) => datos(await api.POST('/api/v1/invitaciones', { body: nueva }));
const revocar = async (id: number) => datos(await api.DELETE('/api/v1/invitaciones/{id}', { params: { path: { id } } }));

/** EMP-07 y EMP-08 · Invitar a una persona (un uso) o crear el enlace abierto del equipo. */
export function Invitaciones({ perfiles }: { perfiles: Perfil[] }) {
  const invitaciones = useInvitaciones();
  const [nombre, setNombre] = useState('');
  const [rol, setRol] = useState<'confirmador' | 'administrador'>('confirmador');
  const [perfil, setPerfil] = useState('');
  const [enlace, setEnlace] = useState<{ texto: string; direccion: string } | null>(null);
  const creacion = useCambio(crear, ['invitaciones']);
  const revocacion = useCambio(revocar, ['invitaciones']);

  const invitar = (evento: SubmitEvent) => {
    evento.preventDefault();
    creacion.mutate(
      { tipo: 'personal', rol, perfil: perfil ? Number(perfil) : null, nombre_sugerido: nombre || null },
      {
        onSuccess: (creada) => {
          setEnlace({ texto: `Enlace para ${nombre || 'la persona invitada'} (un solo uso)`, direccion: direccion('/unirse', creada.codigo) });
          setNombre('');
        },
      },
    );
  };
  const abrir = () =>
    creacion.mutate(
      { tipo: 'abierta' },
      { onSuccess: (creada) => setEnlace({ texto: 'Enlace abierto del equipo', direccion: direccion('/unirse', creada.codigo) }) },
    );
  const nombrePerfil = (id: number | null | undefined) => perfiles.find((p) => p.id === id)?.nombre;

  return (
    <>
      <form className="tarjeta" onSubmit={invitar} aria-labelledby="titulo-invitar">
        <h3 id="titulo-invitar">Invitar a una persona</h3>
        <p className="pequeno">Recibe un enlace de un solo uso (vence en 7 días) y entra activa con el rol y el perfil que elijas.</p>
        <Campo
          etiqueta="Nombre en el equipo (opcional)"
          value={nombre}
          onChange={(e) => setNombre(e.target.value)}
          error={creacion.error instanceof ErrorApi ? creacion.error.campo('nombre_sugerido') : undefined}
        />
        <div className="campo">
          <label htmlFor="rol-invitacion">Rol</label>
          <select id="rol-invitacion" value={rol} onChange={(e) => setRol(e.target.value as 'confirmador' | 'administrador')}>
            <option value="confirmador">Confirmador</option>
            <option value="administrador">Administrador</option>
          </select>
        </div>
        {rol === 'confirmador' && (
          <div className="campo">
            <label htmlFor="perfil-invitacion">Perfil de permisos</label>
            <select id="perfil-invitacion" value={perfil} onChange={(e) => setPerfil(e.target.value)}>
              <option value="">Sin permisos (los marcas después)</option>
              {perfiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.nombre}
                </option>
              ))}
            </select>
          </div>
        )}
        <div className="acciones">
          <button type="submit" className="boton primario" disabled={creacion.isPending}>
            Crear invitación
          </button>
          <button type="button" className="boton" onClick={abrir} disabled={creacion.isPending}>
            Crear enlace abierto
          </button>
        </div>
        {enlace && (
          <div className="pequeno" role="status">
            {enlace.texto}. Cópialo y envíalo (solo se muestra ahora):
            <CopiarEnlace etiqueta={enlace.texto} enlace={enlace.direccion} />
          </div>
        )}
        <Mensaje error={creacion.error ?? revocacion.error} />
      </form>

      <h2 id="titulo-invitaciones">Invitaciones vigentes</h2>
      {invitaciones.data?.length === 0 && <p className="vacio">No hay invitaciones vigentes.</p>}
      <ul className="lista" aria-labelledby="titulo-invitaciones">
        {invitaciones.data?.map((i) => (
          <li key={i.id} className="tarjeta fila">
            <span>
              <span className="nombre">{i.tipo === 'abierta' ? 'Enlace abierto del equipo' : (i.nombre_sugerido ?? 'Invitación personal')}</span>
              <div className="pequeno">
                {i.tipo === 'abierta' ? `Quien lo use queda pendiente · ${i.usos} uso(s)` : i.rol === 'administrador' ? 'Administrador' : (nombrePerfil(i.perfil_id) ?? 'Confirmador')}
                {' · vence '}
                {fechaYHora(i.expira_en)}
              </div>
            </span>
            <button
              type="button"
              className="boton peligro"
              onClick={() => {
                if (window.confirm('¿Revocar esta invitación? El enlace dejará de servir.')) revocacion.mutate(i.id);
              }}
            >
              Revocar
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}
