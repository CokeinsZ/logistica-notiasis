import { useSesion } from '@modulos/acceso';
import { useEmpresa } from '@modulos/cascaron';

import { useMiembros, usePerfiles } from './consultas';
import { Invitaciones } from './Invitaciones';
import { Miembros } from './Miembros';
import { PausasActivas } from './PausasActivas';
import { Perfiles } from './Perfiles';

/** El equipo de la empresa (administradores): miembros, pausas activas, invitaciones y perfiles. Reemplaza la
 * pestaña «Administrador» de hoy. */
export function PaginaEquipo() {
  const sesion = useSesion();
  const { empresa } = useEmpresa();
  const miembros = useMiembros();
  const perfiles = usePerfiles();
  const pendientes = miembros.data?.filter((m) => m.estado === 'pendiente').length ?? 0;
  return (
    <section aria-labelledby="titulo-equipo">
      <h2 id="titulo-equipo">
        Equipo {miembros.data ? `(${miembros.data.length})` : ''}
        {pendientes > 0 && <span className="insignia alerta"> {pendientes} pendiente(s)</span>}
      </h2>
      {miembros.isPending && <p className="cargando">Cargando el equipo…</p>}
      {miembros.data && (
        <Miembros
          miembros={miembros.data}
          perfiles={perfiles.data ?? []}
          yo={sesion.data?.id ?? 0}
          soyPropietario={Boolean(empresa?.es_propietario)}
        />
      )}
      <h2>Pausas activas</h2>
      <PausasActivas miembros={miembros.data ?? []} />
      <h2>Invitar</h2>
      <Invitaciones perfiles={perfiles.data ?? []} />
      <h2>Perfiles de permisos</h2>
      <Perfiles perfiles={perfiles.data ?? []} />
    </section>
  );
}
