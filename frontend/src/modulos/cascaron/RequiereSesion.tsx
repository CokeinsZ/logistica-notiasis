import type { ReactNode } from 'react';
import { Navigate, useLocation } from 'react-router';

import { useSesion } from '@modulos/acceso';

/** La app exige sesión: sin ella, a entrar (y de vuelta a donde iba). */
export function RequiereSesion({ children }: { children: ReactNode }) {
  const sesion = useSesion();
  const { pathname, search } = useLocation();
  if (sesion.isPending) return <p className="cargando">Cargando…</p>;
  if (!sesion.data) {
    return <Navigate to={`/acceso?volver=${encodeURIComponent(pathname + search)}`} replace />;
  }
  return <>{children}</>;
}
