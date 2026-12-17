import { NavLink, Navigate, Outlet, useLocation } from 'react-router';

import { useTema } from '@compartido/tema';
import { useSesion } from '@modulos/acceso';

import { Avisos } from './Avisos';
import { useEmpresa } from './empresa';
import { EstadoApi } from './EstadoApi';
import { useEventosEnVivo } from './eventos';
import { AvisoDePausa, PantallaDePausa, usePausaActiva } from './Pausa';
import { MENU, usePuedeVer } from './secciones';

/** La pantalla de entrada: Mi día para quien gestiona pedidos (el trabajo del día); para quien solo sigue novedades
 * y oficina, ese seguimiento; si no, envíos. */
export function Inicio() {
  const puedeVer = usePuedeVer();
  const inicio = puedeVer('mi-dia') ? '/app/mi-dia' : puedeVer('seguimiento') ? '/app/seguimiento' : '/app/envios';
  return <Navigate to={inicio} replace />;
}

/** Rutas que se pueden ver sin una empresa elegida. */
const SIN_EMPRESA = ['/app/elegir-empresa', '/app/cuenta', '/app/plataforma'];

export function Cascaron() {
  const { tema, alternar } = useTema();
  const sesion = useSesion();
  const { empresa, empresas, cargando, elegir, puede } = useEmpresa();
  const puedeVer = usePuedeVer();
  const { pathname } = useLocation();
  // EMP-21 · Durante una pausa activa, la empresa no le responde: ni pantallas ni cambios en vivo.
  const pausa = usePausaActiva(empresa);
  const enPausa = pausa.tipo === 'en-curso';
  useEventosEnVivo(enPausa ? null : (empresa?.id ?? null));

  const superadministrador = Boolean(sesion.data?.es_superadministrador);
  // Hasta saber con qué empresa se trabaja, las pantallas no piden datos (irían sin X-Notiasis-Empresa).
  if (cargando) return <p className="cargando">Cargando…</p>;
  const necesitaEmpresa = !SIN_EMPRESA.some((ruta) => pathname.startsWith(ruta));
  if (!empresa && necesitaEmpresa) {
    const sinEmpresas = empresas.length === 0 && superadministrador;
    return <Navigate to={sinEmpresas ? '/app/plataforma' : '/app/elegir-empresa'} replace />;
  }
  const disponibles = empresas.filter((e) => e.disponible);
  return (
    <>
      <header className="encabezado">
        <div className="encabezado-interior">
          <div className="encabezado-fila">
            <h1>Logistica Notiasis</h1>
            <div className="encabezado-acciones">
              <EstadoApi />
              {disponibles.length > 1 && empresa ? (
                <span className="persona">
                  <label className="oculto" htmlFor="selector-empresa">
                    Empresa
                  </label>
                  <select id="selector-empresa" value={empresa.id} onChange={(e) => elegir(Number(e.target.value))}>
                    {disponibles.map((e) => (
                      <option key={e.id} value={e.id}>
                        {e.nombre}
                      </option>
                    ))}
                  </select>
                </span>
              ) : (
                empresa && <span className="persona">{empresa.nombre}</span>
              )}
              <Avisos empresa={empresa?.id ?? null} />
              <NavLink className="boton-claro" to="/app/cuenta" aria-label={`Mi cuenta (${sesion.data?.nombre ?? ''})`}>
                👤
              </NavLink>
              <button
                type="button"
                className="boton-claro"
                onClick={alternar}
                title="Cambiar modo claro / oscuro"
                aria-label={tema === 'dark' ? 'Usar modo claro' : 'Usar modo oscuro'}
              >
                {tema === 'dark' ? '☀️' : '🌙'}
              </button>
            </div>
          </div>
          {!enPausa && (
            <nav className="pestanas" aria-label="Secciones">
              {MENU.filter((m) => puedeVer(m.seccion)).map((m) => (
                <NavLink key={m.seccion} to={`/app/${m.seccion}`}>
                  {m.texto}
                </NavLink>
              ))}
              {empresas.length > 1 && <NavLink to="/app/elegir-empresa">Empresas</NavLink>}
            </nav>
          )}
        </div>
      </header>
      <main className="principal">
        {pausa.tipo === 'en-curso' && empresa ? (
          <PantallaDePausa fin={pausa.fin} ahora={pausa.ahora} empresa={empresa.nombre} otras={disponibles.length > 1} />
        ) : (
          <>
            {pausa.tipo === 'proxima' && <AvisoDePausa inicio={pausa.inicio} fin={pausa.fin} ahora={pausa.ahora} />}
            {/* Al cambiar de empresa, las pantallas se montan de nuevo y piden todo con la nueva. */}
            <Outlet key={empresa?.id ?? 'sin-empresa'} context={{ puede }} />
          </>
        )}
      </main>
    </>
  );
}
