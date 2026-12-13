import { useState } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { mensajeDeError } from '@compartido/api/cliente';
import { fechaYHora } from '@compartido/formato/fecha';
import { Mensaje } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import { asignarGrupo, useEstadosDropi, type EstadoDropi, type GrupoEstado } from './consultas';
import { GRUPOS, claseDeGrupo, textoDeGrupo } from './grupos';

/** El valor de la lista: vacío es «el sugerido». */
const SUGERIDO = '';

/** PED-04 · Cada estado de Dropi pertenece a un grupo (lo que la plataforma entiende de él). Un estado
 * nuevo llega con el grupo que sugieren las reglas, o «Sin clasificar»; el administrador puede cambiarlo y
 * sus pedidos pasan al grupo nuevo. */
export function PaginaEstados() {
  const { esAdministrador } = useEmpresa();
  const estados = useEstadosDropi();
  const guardado = useCambio(asignarGrupo, ['estados-dropi', 'pedidos']);
  const [cambiado, setCambiado] = useState<string | null>(null);

  if (!esAdministrador) {
    return <p className="aviso">Solo los administradores ven y cambian los estados de Dropi.</p>;
  }
  const elegir = (estado: EstadoDropi, valor: string) => {
    const grupo = valor === SUGERIDO ? null : (valor as GrupoEstado);
    setCambiado(null);
    guardado.mutate(
      { id: estado.id, version: estado.version, grupo },
      { onSuccess: (r) => setCambiado(`«${r.nombre}» quedó en ${textoDeGrupo(r.grupo)}.`) },
    );
  };
  const sinClasificar = (estados.data ?? []).filter((e) => e.grupo === 'sin_estado').length;

  return (
    <section aria-labelledby="titulo-estados">
      <h2 id="titulo-estados">Estados de Dropi</h2>
      <p className="pequeno">
        Dropi escribe sus estados a su manera; aquí se dice a qué grupo pertenece cada uno (Mi día, listas y tablero
        trabajan con los grupos). Los estados nuevos llegan solos y avisan.
      </p>
      {estados.isPending && <p className="cargando">Cargando estados…</p>}
      {estados.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(estados.error)}
        </div>
      )}
      {estados.data && estados.data.length === 0 && (
        <p className="vacio">Todavía no llega ningún estado: aparecen con la primera sincronización de Dropi.</p>
      )}
      {sinClasificar > 0 && (
        <p className="aviso" role="status">
          {sinClasificar === 1 ? 'Hay 1 estado sin clasificar.' : `Hay ${sinClasificar} estados sin clasificar.`} Elige su
          grupo.
        </p>
      )}
      <Mensaje error={guardado.error} exito={cambiado} />
      {estados.data && estados.data.length > 0 && (
        <table className="tabla" aria-label="Estados de Dropi">
          <thead>
            <tr>
              <th>Estado</th>
              <th className="numero">Pedidos</th>
              <th>Grupo</th>
            </tr>
          </thead>
          <tbody>
            {estados.data.map((e) => (
              <tr key={e.id}>
                <td>
                  {e.nombre}
                  <div className="pequeno">
                    {e.pais} · desde {fechaYHora(e.visto_primera_vez_en)}
                  </div>
                </td>
                <td className="numero">{e.pedidos}</td>
                <td>
                  <label className="oculto" htmlFor={`grupo-${e.id}`}>
                    Grupo de {e.nombre}
                  </label>
                  <select
                    id={`grupo-${e.id}`}
                    value={e.grupo_asignado ?? SUGERIDO}
                    disabled={guardado.isPending}
                    onChange={(evento) => elegir(e, evento.target.value)}
                  >
                    <option value={SUGERIDO}>Sugerido: {textoDeGrupo(e.grupo_sugerido)}</option>
                    {GRUPOS.map((g) => (
                      <option key={g.clave} value={g.clave}>
                        {g.texto}
                      </option>
                    ))}
                  </select>{' '}
                  <span className={claseDeGrupo(e.grupo)}>{textoDeGrupo(e.grupo)}</span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}
