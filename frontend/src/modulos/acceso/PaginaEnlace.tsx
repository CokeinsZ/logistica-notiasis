import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';
import { Link, useNavigate } from 'react-router';

import { ErrorApi, api, datos } from '@compartido/api/cliente';
import { Campo, Mensaje } from '@compartido/ui';

import { CajaAcceso } from './CajaAcceso';
import { codigoDelEnlace } from './consultas';

/** IDN-05 · Activar la cuenta o restablecer la contraseña con un enlace (`/acceso/enlace#código`). */
export function PaginaEnlace() {
  const [codigo] = useState(codigoDelEnlace);
  const [contrasena, setContrasena] = useState('');
  const [repetida, setRepetida] = useState('');
  const navegar = useNavigate();
  const consultas = useQueryClient();
  const enlace = useQuery({
    queryKey: ['enlace', codigo],
    queryFn: async () => datos(await api.POST('/api/v1/auth/enlace/consulta', { body: { codigo } })),
    enabled: codigo.length > 0,
    retry: false,
    refetchInterval: false,
  });
  const envio = useMutation({
    mutationFn: async () => datos(await api.POST('/api/v1/auth/enlace', { body: { codigo, contrasena } })),
    onSuccess: async () => {
      // El enlace ya se usó: consultarlo de nuevo daría 404 y, un instante, «Enlace no válido».
      await consultas.resetQueries({ predicate: (q) => q.queryKey[0] !== 'enlace' });
      void navegar('/app/');
    },
  });
  const noCoinciden = repetida.length > 0 && repetida !== contrasena;
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    if (!noCoinciden) envio.mutate();
  };

  if (!codigo || enlace.isError) {
    return (
      <CajaAcceso titulo="Enlace no válido">
        <p className="mensaje error" role="alert">
          {enlace.error instanceof ErrorApi ? enlace.error.message : 'Este enlace no tiene código. Pide uno nuevo.'}
        </p>
        <p className="sub espacio">
          <Link to="/acceso">Ir a entrar</Link>
        </p>
      </CajaAcceso>
    );
  }
  if (!enlace.data) return <CajaAcceso titulo="Revisando el enlace…" />;
  const activacion = enlace.data.proposito === 'activacion';
  return (
    <CajaAcceso
      titulo={activacion ? `Hola, ${enlace.data.nombre}` : 'Nueva contraseña'}
      subtitulo={
        activacion
          ? `Define tu contraseña para entrar como «${enlace.data.usuario}».`
          : `Elige una contraseña nueva para «${enlace.data.usuario}». Se cerrarán tus otras sesiones.`
      }
    >
      <form onSubmit={enviar} noValidate>
        <Campo
          etiqueta="Contraseña"
          ayuda="Al menos 6 caracteres, con letras, números y un carácter especial (. - _ ! @ #)."
          type="password"
          autoComplete="new-password"
          value={contrasena}
          onChange={(e) => setContrasena(e.target.value)}
          error={envio.error instanceof ErrorApi ? envio.error.campo('contrasena') : undefined}
        />
        <Campo
          etiqueta="Repite la contraseña"
          type="password"
          autoComplete="new-password"
          value={repetida}
          onChange={(e) => setRepetida(e.target.value)}
          error={noCoinciden ? 'No coincide con la anterior.' : undefined}
        />
        <button type="submit" className="enviar" disabled={envio.isPending || !contrasena || noCoinciden || !repetida}>
          {envio.isPending ? 'Guardando…' : 'Guardar y entrar'}
        </button>
        <Mensaje error={envio.error} />
      </form>
    </CajaAcceso>
  );
}
