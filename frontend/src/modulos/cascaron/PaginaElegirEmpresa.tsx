import { useNavigate } from 'react-router';

import { useEmpresa, type MiEmpresa } from './empresa';

const ESTADOS: Record<string, string> = {
  pendiente: 'Pendiente',
  suspendida: 'Inhabilitada: habla con el dueño de la empresa',
  cerrada: 'Cerrada',
};

/** Por qué no se puede entrar. Al propietario de una inhabilitada se le dice el motivo y con quién hablar. */
function motivoDe(e: MiEmpresa): string | null {
  if (e.estado_empresa === 'suspendida' && e.es_propietario) {
    const motivo = e.motivo_suspension?.trim();
    return `Inhabilitada por la plataforma${motivo ? `: ${motivo}` : ''}. Para habilitarla, habla con el equipo de Logistica Notiasis.`;
  }
  return (
    ESTADOS[e.estado_empresa] ??
    (e.estado_miembro === 'pendiente'
      ? 'Un administrador debe aprobarte'
      : e.estado_miembro === 'bloqueado'
        ? 'Tu acceso está bloqueado'
        : null)
  );
}

/** EMP-05 · Elegir con qué empresa trabajar. Explica por qué no se puede entrar a alguna. */
export function PaginaElegirEmpresa() {
  const { empresas, elegir, empresa: actual } = useEmpresa();
  const navegar = useNavigate();
  return (
    <section aria-labelledby="titulo-empresas">
      <h2 id="titulo-empresas">Tus empresas</h2>
      {empresas.length === 0 && (
        <p className="vacio">
          Aún no trabajas con ninguna empresa. Pide a tu equipo su enlace para unirte.
        </p>
      )}
      <ul className="lista" aria-label="Empresas">
        {empresas.map((e) => {
          const motivo = motivoDe(e);
          return (
            <li key={e.id} className="tarjeta fila">
              <span>
                <span className="nombre">{e.nombre}</span>{' '}
                <span className="insignia">{e.rol === 'administrador' ? 'Administrador' : 'Confirmador'}</span>
                {e.es_propietario && <span className="insignia bien"> Propietario</span>}
                {motivo && <div className="pequeno">{motivo}</div>}
              </span>
              {e.disponible && (
                <button
                  type="button"
                  className="boton primario"
                  onClick={() => {
                    elegir(e.id);
                    void navegar('/app/');
                  }}
                  aria-pressed={actual?.id === e.id}
                >
                  {actual?.id === e.id ? 'Trabajando aquí' : 'Trabajar aquí'}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
