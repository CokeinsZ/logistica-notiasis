import type { ReactNode } from 'react';
import { Link } from 'react-router';

import { useSesion } from '@modulos/acceso';

import { useEmpresa, type Permiso } from './empresa';

/** Las secciones de la app (bajo `/app/`). */
export type Seccion =
  | 'mi-dia'
  | 'por-pasar'
  | 'seguimiento'
  | 'reparto'
  | 'pedidos'
  | 'tablero'
  | 'desempeno'
  | 'calculadora'
  | 'novedades'
  | 'logistica'
  | 'reporte'
  | 'dropi'
  | 'estados'
  | 'envios'
  | 'productos'
  | 'equipo'
  | 'ajustes'
  | 'plantillas'
  | 'etiquetas'
  | 'motivos'
  | 'auditoria'
  | 'plataforma';

interface Quien {
  conEmpresa: boolean;
  puede: (permiso: Permiso) => boolean;
  esAdministrador: boolean;
  superadministrador: boolean;
}

const vePedidos = (q: Quien) => q.puede('ver_pedidos') || q.puede('gestionar_pedidos');

/**
 * Quién ve cada sección. El menú y las rutas usan estas mismas reglas: así nadie llega, escribiendo la
 * dirección, a una pantalla que no es para su cuenta. La API, además, exige los permisos.
 */
const REGLAS: Record<Seccion, (q: Quien) => boolean> = {
  'mi-dia': (q) => q.conEmpresa && q.puede('gestionar_pedidos'),
  'por-pasar': (q) => q.conEmpresa && q.puede('gestionar_pedidos'),
  // Novedades y pedidos en oficina (fase 8).
  seguimiento: (q) => q.conEmpresa && q.puede('gestionar_seguimiento'),
  // Quién atiende cada cuenta y el reparto de los pendientes (fase 8).
  reparto: (q) => q.conEmpresa && q.esAdministrador,
  pedidos: (q) => q.conEmpresa && vePedidos(q),
  // El tablero pide `ver_pedidos` (quien solo gestiona tiene Mi día); el desempeño, `ver_desempeno`.
  tablero: (q) => q.conEmpresa && q.puede('ver_pedidos'),
  desempeno: (q) => q.conEmpresa && q.puede('ver_desempeno'),
  // La calculadora (fase 10), con el tablero: sus cifras reales piden `ver_pedidos` (el dinero, `ver_valores`).
  calculadora: (q) => q.conEmpresa && q.puede('ver_pedidos'),
  // El análisis de novedades (fase 12), con el tablero.
  novedades: (q) => q.conEmpresa && q.puede('ver_pedidos'),
  // La logística (fase 13), con el tablero.
  logistica: (q) => q.conEmpresa && q.puede('ver_pedidos'),
  // El reporte del periodo (fase 14), con el tablero: el dinero pide `ver_valores` y los costos, ser administrador.
  reporte: (q) => q.conEmpresa && q.puede('ver_pedidos'),
  dropi: (q) => q.conEmpresa && (vePedidos(q) || q.esAdministrador),
  estados: (q) => q.conEmpresa && q.esAdministrador,
  envios: (q) => q.conEmpresa,
  productos: (q) => q.conEmpresa && (q.puede('gestionar_pedidos') || q.puede('gestionar_productos')),
  equipo: (q) => q.conEmpresa && q.esAdministrador,
  ajustes: (q) => q.conEmpresa,
  plantillas: (q) => q.conEmpresa && q.esAdministrador,
  etiquetas: (q) => q.conEmpresa && q.esAdministrador,
  // Los motivos de cancelación (fase 8).
  motivos: (q) => q.conEmpresa && q.esAdministrador,
  auditoria: (q) => q.conEmpresa && q.esAdministrador,
  plataforma: (q) => q.superadministrador,
};

/** El menú, en orden. «Estados» no va: se llega desde Dropi. */
export const MENU: { seccion: Seccion; texto: string }[] = [
  { seccion: 'mi-dia', texto: 'Mi día' },
  { seccion: 'por-pasar', texto: 'Por pasar a Dropi' },
  { seccion: 'seguimiento', texto: 'Novedades y oficina' },
  { seccion: 'reparto', texto: 'Reparto' },
  { seccion: 'pedidos', texto: 'Pedidos' },
  { seccion: 'tablero', texto: 'Tablero' },
  { seccion: 'desempeno', texto: 'Desempeño' },
  { seccion: 'calculadora', texto: 'Calculadora' },
  { seccion: 'novedades', texto: 'Análisis de novedades' },
  { seccion: 'logistica', texto: 'Logística' },
  { seccion: 'reporte', texto: 'Reporte' },
  { seccion: 'dropi', texto: 'Dropi' },
  { seccion: 'envios', texto: 'Transportadoras y oficinas' },
  { seccion: 'productos', texto: 'Productos' },
  { seccion: 'equipo', texto: 'Equipo' },
  { seccion: 'ajustes', texto: 'Ajustes' },
  { seccion: 'plantillas', texto: 'Plantillas' },
  { seccion: 'etiquetas', texto: 'Etiquetas' },
  { seccion: 'motivos', texto: 'Motivos' },
  { seccion: 'auditoria', texto: 'Auditoría' },
  { seccion: 'plataforma', texto: 'Plataforma' },
];

/** Si quien entró puede ver una sección (con la empresa de trabajo de esta pestaña). */
export function usePuedeVer(): (seccion: Seccion) => boolean {
  const sesion = useSesion();
  const { empresa, puede, esAdministrador } = useEmpresa();
  const quien: Quien = {
    conEmpresa: empresa !== null,
    puede,
    esAdministrador,
    superadministrador: Boolean(sesion.data?.es_superadministrador),
  };
  return (seccion) => REGLAS[seccion](quien);
}

/** La pantalla de una sección, solo para quien puede verla; los demás ven un aviso y no se piden sus datos. */
export function Permitida({ seccion, children }: { seccion: Seccion; children: ReactNode }) {
  const puedeVer = usePuedeVer();
  if (puedeVer(seccion)) return <>{children}</>;
  return (
    <div className="vacio" role="status">
      Esta sección no está disponible para tu cuenta. <Link to="/app/">Ir al inicio</Link>
    </div>
  );
}
