import { useId, type ComponentPropsWithRef, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from 'react';

interface Comunes {
  etiqueta: string;
  ayuda?: string;
  error?: string;
}

/** Atributos que asocian el control con su ayuda y su error (para lectores de pantalla). */
interface Asociacion {
  id: string;
  'aria-invalid'?: true;
  'aria-describedby'?: string;
}

/** La etiqueta, la ayuda y el error alrededor de un control. */
function Envoltura({ etiqueta, ayuda, error, children }: Comunes & { children: (asociacion: Asociacion) => ReactNode }) {
  const id = useId();
  const descripcion = [ayuda ? `${id}-ayuda` : '', error ? `${id}-error` : ''].join(' ').trim();
  return (
    <div className="campo">
      <label htmlFor={id}>{etiqueta}</label>
      {ayuda && (
        <div className="ayuda" id={`${id}-ayuda`}>
          {ayuda}
        </div>
      )}
      {children({ id, 'aria-invalid': error ? true : undefined, 'aria-describedby': descripcion || undefined })}
      {error && (
        <div className="error-campo" id={`${id}-error`} role="alert">
          {error}
        </div>
      )}
    </div>
  );
}

/** Campo de texto con su etiqueta, ayuda y error. */
export function Campo({ etiqueta, ayuda, error, ...props }: Comunes & InputHTMLAttributes<HTMLInputElement>) {
  return (
    <Envoltura etiqueta={etiqueta} ayuda={ayuda} error={error}>
      {(asociacion) => <input {...asociacion} {...props} />}
    </Envoltura>
  );
}

/** Texto de varias líneas (notas, especificaciones). Acepta `ref` (p. ej. para escribir donde está el cursor). */
export function CampoArea({ etiqueta, ayuda, error, ...props }: Comunes & ComponentPropsWithRef<'textarea'>) {
  return (
    <Envoltura etiqueta={etiqueta} ayuda={ayuda} error={error}>
      {(asociacion) => <textarea rows={3} {...asociacion} {...props} />}
    </Envoltura>
  );
}

/** Lista para elegir una opción (las opciones van como hijos). */
export function CampoLista({ etiqueta, ayuda, error, children, ...props }: Comunes & SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <Envoltura etiqueta={etiqueta} ayuda={ayuda} error={error}>
      {(asociacion) => (
        <select {...asociacion} {...props}>
          {children}
        </select>
      )}
    </Envoltura>
  );
}
