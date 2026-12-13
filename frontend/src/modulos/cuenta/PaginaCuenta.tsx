import { useQuery } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';
import { useNavigate } from 'react-router';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, api, datos } from '@compartido/api/cliente';
import { fechaYHora } from '@compartido/formato/fecha';
import { Campo, Mensaje } from '@compartido/ui';
import { salir, useSesion } from '@modulos/acceso';
import { useMisEmpresas } from '@modulos/cascaron';

import { InstalarApp } from './InstalarApp';

const cambiarContrasena = async (cuerpo: { actual: string; nueva: string }) =>
  datos(await api.PUT('/api/v1/yo/contrasena', { body: cuerpo }));
const cerrarSesion = async (id: number) => datos(await api.DELETE('/api/v1/yo/sesiones/{id}', { params: { path: { id } } }));
const salirDeEmpresa = async (id: number) => datos(await api.DELETE('/api/v1/yo/empresas/{id}', { params: { path: { id } } }));

/** IDN-04, IDN-08, EMP-18 y OPS-05 · Mi cuenta: instalar la app, contraseña, sesiones abiertas, empresas y salir. */
export function PaginaCuenta() {
  const sesion = useSesion();
  const navegar = useNavigate();
  const empresas = useMisEmpresas();
  const sesiones = useQuery({ queryKey: ['sesiones'], queryFn: async () => datos(await api.GET('/api/v1/yo/sesiones')) });
  const [actual, setActual] = useState('');
  const [nueva, setNueva] = useState('');
  const contrasena = useCambio(cambiarContrasena, ['sesiones']);
  const cierre = useCambio(cerrarSesion, ['sesiones']);
  const salida = useCambio(salirDeEmpresa, ['mis-empresas']);
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    contrasena.mutate({ actual, nueva }, { onSuccess: () => { setActual(''); setNueva(''); } });
  };
  const de = (campo: string) => (contrasena.error instanceof ErrorApi ? contrasena.error.campo(campo) : undefined);
  return (
    <section aria-labelledby="titulo-cuenta">
      <h2 id="titulo-cuenta">Mi cuenta · {sesion.data?.nombre}</h2>
      <div className="acciones">
        <button
          type="button"
          className="boton"
          onClick={async () => {
            await salir();
            window.location.assign('/acceso');
          }}
        >
          Cerrar sesión
        </button>
      </div>

      <InstalarApp />

      <form className="tarjeta" onSubmit={enviar} aria-label="Cambiar contraseña">
        <h3>Cambiar contraseña</h3>
        <Campo etiqueta="Contraseña actual" type="password" autoComplete="current-password" value={actual}
          onChange={(e) => setActual(e.target.value)} error={de('actual')} />
        <Campo etiqueta="Contraseña nueva" ayuda="Al menos 6 caracteres, con letras, números y un carácter especial. Se cerrarán tus otras sesiones." type="password"
          autoComplete="new-password" value={nueva} onChange={(e) => setNueva(e.target.value)} error={de('contrasena')} />
        <button type="submit" className="boton primario" disabled={contrasena.isPending || !actual || !nueva}>
          Cambiar contraseña
        </button>
        <Mensaje error={contrasena.error} exito={contrasena.isSuccess ? 'Contraseña cambiada. Cerramos tus otras sesiones.' : null} />
      </form>

      <h2 id="titulo-sesiones">Sesiones abiertas</h2>
      <ul className="lista" aria-labelledby="titulo-sesiones">
        {sesiones.data?.map((s) => (
          <li key={s.id} className="tarjeta fila">
            <span>
              <span className="nombre">{s.actual ? 'Este dispositivo' : (s.agente_usuario?.slice(0, 60) ?? 'Otro dispositivo')}</span>
              <div className="pequeno">Último uso: {fechaYHora(s.ultimo_uso_en)}{s.ip && ` · ${s.ip}`}</div>
            </span>
            {!s.actual && (
              <button type="button" className="boton peligro" onClick={() => cierre.mutate(s.id)}>
                Cerrar
              </button>
            )}
          </li>
        ))}
      </ul>

      <h2 id="titulo-mis-empresas">Mis empresas</h2>
      <ul className="lista" aria-labelledby="titulo-mis-empresas">
        {empresas.data?.map((e) => (
          <li key={e.id} className="tarjeta fila">
            <span className="nombre">{e.nombre}</span>
            {!e.es_propietario && (
              <button
                type="button"
                className="boton peligro"
                onClick={() => {
                  if (window.confirm(`¿Salir de ${e.nombre}? Para volver necesitarás una invitación.`)) {
                    salida.mutate(e.id, { onSuccess: () => void navegar('/app/elegir-empresa') });
                  }
                }}
              >
                Salir de la empresa
              </button>
            )}
          </li>
        ))}
      </ul>
      <Mensaje error={cierre.error ?? salida.error} />
    </section>
  );
}
