import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';
import { useNavigate, useSearchParams } from 'react-router';

import { Campo, Mensaje } from '@compartido/ui';

import { CajaAcceso } from './CajaAcceso';
import { entrar, rutaDeVuelta, useMotivoDelCierre } from './consultas';

/** IDN-01 · Entrar con usuario (o correo) y contraseña. */
export function PaginaEntrar() {
  const [usuario, setUsuario] = useState('');
  const [contrasena, setContrasena] = useState('');
  const [recordarme, setRecordarme] = useState(false);
  const [parametros] = useSearchParams();
  const navegar = useNavigate();
  const consultas = useQueryClient();
  const motivo = useMotivoDelCierre();
  const envio = useMutation({
    mutationFn: () => entrar(usuario, contrasena, recordarme),
    onSuccess: async () => {
      await consultas.resetQueries();
      void navegar(rutaDeVuelta(parametros.get('volver')));
    },
  });
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    envio.mutate();
  };
  return (
    <CajaAcceso titulo="Logistica Notiasis" subtitulo="Entra con tu usuario o correo y tu contraseña.">
      {motivo && envio.isIdle && (
        <p className="mensaje error" role="alert">
          {motivo}
        </p>
      )}
      <form onSubmit={enviar} noValidate>
        <Campo
          etiqueta="Usuario o correo"
          autoComplete="username"
          autoCapitalize="none"
          value={usuario}
          onChange={(e) => setUsuario(e.target.value)}
          required
        />
        <Campo
          etiqueta="Contraseña"
          type="password"
          autoComplete="current-password"
          value={contrasena}
          onChange={(e) => setContrasena(e.target.value)}
          required
        />
        <label className="casilla">
          <input type="checkbox" checked={recordarme} onChange={(e) => setRecordarme(e.target.checked)} />
          Mantener la sesión en este dispositivo (30 días)
        </label>
        <button type="submit" className="enviar" disabled={envio.isPending || !usuario || !contrasena}>
          {envio.isPending ? 'Entrando…' : 'Entrar'}
        </button>
        <Mensaje error={envio.error} />
      </form>
      <p className="sub espacio">
        ¿Tu equipo te envió un enlace? Ábrelo para unirte. <a href="/privacidad">Política de datos</a>
      </p>
    </CajaAcceso>
  );
}
