import { ErrorApi } from '@compartido/api/cliente';
import { Campo } from '@compartido/ui';

export interface DatosPersona {
  nombre: string;
  usuario: string;
  contrasena: string;
}

/** Datos de una cuenta nueva (nombre, usuario y contraseña), con los errores de cada campo. */
export function FormularioPersona({
  persona,
  cambiar,
  error,
}: {
  persona: DatosPersona;
  cambiar: (persona: DatosPersona) => void;
  error: unknown;
}) {
  const de = (campo: string) => (error instanceof ErrorApi ? error.campo(campo) : undefined);
  return (
    <>
      <Campo
        etiqueta="Tu nombre"
        ayuda="Así te verá tu equipo."
        autoComplete="name"
        value={persona.nombre}
        onChange={(e) => cambiar({ ...persona, nombre: e.target.value })}
        error={de('nombre')}
      />
      <Campo
        etiqueta="Usuario o correo"
        ayuda="Con esto vas a entrar (p. ej. dalia, o tu correo)."
        autoComplete="username"
        autoCapitalize="none"
        value={persona.usuario}
        onChange={(e) => cambiar({ ...persona, usuario: e.target.value })}
        error={de('usuario')}
      />
      <Campo
        etiqueta="Contraseña"
        ayuda="Al menos 6 caracteres, con letras, números y un carácter especial (. - _ ! @ #)."
        type="password"
        autoComplete="new-password"
        value={persona.contrasena}
        onChange={(e) => cambiar({ ...persona, contrasena: e.target.value })}
        error={de('contrasena')}
      />
    </>
  );
}
