import { Copiar } from './Copiar';

/** Un enlace para copiar y compartir (p. ej. por WhatsApp). */
export function CopiarEnlace({ enlace, etiqueta }: { enlace: string; etiqueta: string }) {
  return (
    <div className="copiar">
      <input readOnly value={enlace} aria-label={etiqueta} onFocus={(e) => e.currentTarget.select()} />
      <Copiar texto={enlace} />
    </div>
  );
}
