import type { ReactNode } from 'react';

import { useTema } from '@compartido/tema';

/** La caja centrada sobre la franja roja, como la pantalla de acceso de hoy. */
export function CajaAcceso({ titulo, subtitulo, children }: { titulo: string; subtitulo?: string; children?: ReactNode }) {
  const { tema, alternar } = useTema();
  return (
    <main className="acceso">
      <button
        type="button"
        className="boton-claro"
        onClick={alternar}
        aria-label={tema === 'dark' ? 'Usar modo claro' : 'Usar modo oscuro'}
      >
        {tema === 'dark' ? '☀️' : '🌙'}
      </button>
      <div className="caja">
        <h1>{titulo}</h1>
        {subtitulo && <p className="sub">{subtitulo}</p>}
        {children}
      </div>
    </main>
  );
}
