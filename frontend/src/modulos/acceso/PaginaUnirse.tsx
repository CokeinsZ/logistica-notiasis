import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';
import { Link, useNavigate } from 'react-router';

import { ErrorApi, api, datos } from '@compartido/api/cliente';
import { Campo, Mensaje } from '@compartido/ui';

import { CajaAcceso } from './CajaAcceso';
import { codigoDelEnlace, entrar, useSesion } from './consultas';
import { FormularioPersona, type DatosPersona } from './FormularioPersona';

/** EMP-07 y EMP-09 · Unirse a una empresa con una invitación (`/unirse#código`). */
export function PaginaUnirse() {
  const [codigo] = useState(codigoDelEnlace);
  const sesion = useSesion();
  const navegar = useNavigate();
  const consultas = useQueryClient();
  const [persona, setPersona] = useState<DatosPersona>({ nombre: '', usuario: '', contrasena: '' });
  const [nombreVisible, setNombreVisible] = useState('');
  const invitacion = useQuery({
    queryKey: ['invitacion', codigo],
    queryFn: async () => datos(await api.POST('/api/v1/registro/invitacion/consulta', { body: { codigo } })),
    enabled: codigo.length > 0,
    retry: false,
    refetchInterval: false,
  });
  const conSesion = Boolean(sesion.data);
  const envio = useMutation({
    mutationFn: async () => {
      const resultado = datos(
        await api.POST('/api/v1/registro/invitacion', {
          body: { codigo, persona: conSesion ? null : persona, nombre_visible: nombreVisible || null },
        }),
      );
      if (!conSesion) await entrar(persona.usuario, persona.contrasena);
      return resultado;
    },
    onSuccess: async (unido) => {
      // La invitación personal ya se usó: consultarla de nuevo daría 404 («Invitación no válida»).
      await consultas.resetQueries({ predicate: (q) => q.queryKey[0] !== 'invitacion' });
      if (unido.estado === 'activo') void navegar('/app/');
    },
  });

  if (!codigo || invitacion.isError) {
    return (
      <CajaAcceso titulo="Invitación no válida">
        <p className="mensaje error" role="alert">
          {invitacion.error instanceof ErrorApi ? invitacion.error.message : 'Este enlace no tiene código. Pide uno nuevo.'}
        </p>
      </CajaAcceso>
    );
  }
  if (!invitacion.data || sesion.isPending) return <CajaAcceso titulo="Revisando la invitación…" />;
  if (envio.data?.estado === 'pendiente') {
    return (
      <CajaAcceso titulo="¡Listo!" subtitulo={`Ya pediste entrar a ${invitacion.data.empresa}.`}>
        <p className="mensaje bien" role="status">
          Un administrador debe aprobarte. Cuando lo haga, entra y elige la empresa.
        </p>
        <p className="sub espacio">
          <Link to="/app/">Ir a la aplicación</Link>
        </p>
      </CajaAcceso>
    );
  }
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    envio.mutate();
  };
  const volver = `/unirse#${codigo}`;
  return (
    <CajaAcceso
      titulo={`Unirte a ${invitacion.data.empresa}`}
      subtitulo={
        invitacion.data.tipo === 'personal'
          ? 'Te invitaron a trabajar con este equipo.'
          : 'Con este enlace pides entrar al equipo; un administrador te aprobará.'
      }
    >
      <form onSubmit={enviar} noValidate>
        {conSesion ? (
          <p className="sub">Entrarás con tu cuenta, {sesion.data?.nombre}.</p>
        ) : (
          <FormularioPersona persona={persona} cambiar={setPersona} error={envio.error} />
        )}
        <Campo
          etiqueta="Nombre en el equipo (opcional)"
          ayuda={invitacion.data.nombre_sugerido ? `Por omisión: ${invitacion.data.nombre_sugerido}` : 'Por omisión, tu nombre.'}
          value={nombreVisible}
          onChange={(e) => setNombreVisible(e.target.value)}
          error={envio.error instanceof ErrorApi ? envio.error.campo('nombre_visible') : undefined}
        />
        <button type="submit" className="enviar" disabled={envio.isPending}>
          {envio.isPending ? 'Uniéndote…' : 'Unirme'}
        </button>
        <Mensaje error={envio.error} />
      </form>
      {!conSesion && (
        <p className="sub espacio">
          ¿Ya tienes cuenta? <Link to={`/acceso?volver=${encodeURIComponent(volver)}`}>Entra primero</Link>
        </p>
      )}
    </CajaAcceso>
  );
}
