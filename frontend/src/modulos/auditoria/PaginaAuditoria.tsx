import { useInfiniteQuery } from '@tanstack/react-query';

import { api, datos, empresaElegida } from '@compartido/api/cliente';
import { fechaYHora } from '@compartido/formato/fecha';
import { useMiembros } from '@modulos/equipo';

/** Textos de las acciones (docs/diseno/acceso-y-empresas.md §5). */
const ACCIONES: Record<string, string> = {
  'empresa.creada': 'creó la empresa',
  'empresa.suspendida': 'inhabilitó la empresa',
  'empresa.reactivada': 'habilitó la empresa',
  'empresa.cerrada': 'cerró la empresa',
  'empresa.editada': 'editó los datos de la empresa',
  'empresa.propiedad_transferida': 'transfirió la propiedad',
  'empresa.exportada': 'descargó todos los datos de la empresa',
  'miembro.unido': 'se unió al equipo',
  'miembro.aprobado': 'aprobó a',
  'miembro.bloqueado': 'bloqueó a',
  'miembro.reactivado': 'reactivó a',
  'miembro.rol_cambiado': 'cambió el rol de',
  'miembro.permisos_cambiados': 'cambió los permisos de',
  'miembro.nombre_cambiado': 'cambió el nombre visible de',
  'miembro.salio': 'salió de la empresa',
  'invitacion.creada': 'creó una invitación',
  'invitacion.revocada': 'revocó una invitación',
  'perfil.creado': 'creó un perfil',
  'perfil.editado': 'editó un perfil',
  'perfil.borrado': 'borró un perfil',
  'ajustes.cambiados': 'cambió los ajustes',
  'cuenta.enlace_generado': 'generó un enlace de acceso para',
};

/** AUD-02 · Auditoría de la empresa (administradores), de lo más reciente a lo más viejo. */
export function PaginaAuditoria() {
  const miembros = useMiembros();
  const registros = useInfiniteQuery({
    queryKey: ['auditoria', empresaElegida()],
    initialPageParam: undefined as number | undefined,
    queryFn: async ({ pageParam }) =>
      datos(await api.GET('/api/v1/auditoria', { params: { query: { antes_de: pageParam, limite: 50 } } })),
    getNextPageParam: (pagina) => (pagina.length === 50 ? pagina[pagina.length - 1]?.id : undefined),
  });
  const nombre = (id: number | null | undefined) =>
    id ? (miembros.data?.find((m) => m.usuario_id === id)?.nombre_visible ?? `Cuenta ${id}`) : 'El sistema';
  const lista = registros.data?.pages.flat() ?? [];
  return (
    <section aria-labelledby="titulo-auditoria">
      <h2 id="titulo-auditoria">Auditoría</h2>
      {registros.isPending && <p className="cargando">Cargando…</p>}
      <ul className="lista tarjeta" aria-label="Registros de auditoría">
        {lista.map((r) => (
          <li key={r.id} className="registro">
            <strong>{nombre(r.usuario_id)}</strong> {ACCIONES[r.accion] ?? r.accion}
            {r.entidad === 'miembro' && r.accion !== 'miembro.unido' && r.accion !== 'miembro.salio' && ` ${nombre(Number(r.entidad_id))}`}
            <div className="pequeno">
              {fechaYHora(r.ocurrido_en)}
              {r.ip && ` · ${r.ip}`}
            </div>
          </li>
        ))}
      </ul>
      {registros.hasNextPage && (
        <button type="button" className="boton" onClick={() => void registros.fetchNextPage()} disabled={registros.isFetchingNextPage}>
          Ver más
        </button>
      )}
    </section>
  );
}
