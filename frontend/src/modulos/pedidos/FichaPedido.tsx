import { useMutation } from '@tanstack/react-query';

import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { dia, fechaYHora } from '@compartido/formato/fecha';
import { Dialogo, Mensaje } from '@compartido/ui';

import { actualizarDeDropi, useFicha } from './consultas';
import { claseDeGrupo, textoDeGrupo } from './grupos';
import { HistorialDelCliente } from './HistorialDelCliente';

/** PED-05 · La ficha de un pedido. «Actualizar de Dropi» (DRO-07) lo trae solo a él en la siguiente vuelta,
 * con una petición; los cambios llegan en vivo. */
export function FichaPedido({ id, numero, gestiona, alCerrar }: { id: number; numero: number; gestiona: boolean; alCerrar: () => void }) {
  const ficha = useFicha(id);
  const actualizar = useMutation({ mutationFn: () => actualizarDeDropi(id) });
  const f = ficha.data;
  const p = f?.pedido;

  return (
    <Dialogo titulo={`Pedido #${numero}`} alCerrar={alCerrar}>
      {ficha.isPending && <p className="cargando">Cargando…</p>}
      {ficha.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(ficha.error)}
        </div>
      )}
      {f && p && (
        <>
          <div className="fila">
            <span className={claseDeGrupo(p.grupo)}>{textoDeGrupo(p.grupo)}</span>
            <span className="pequeno">{p.estado}</span>
          </div>
          {f.retirado && (
            <p className="aviso" role="status">
              Dropi ya no tiene este pedido (se borró allá): no sale en listas ni búsquedas.
            </p>
          )}
          <dl className="datos">
            <dt>Creado en Dropi</dt>
            <dd>{fechaYHora(p.creado_en)}</dd>
            <dt>Cuenta</dt>
            <dd>
              {p.fuente}
              {f.tienda && ` · ${f.tienda}`}
            </dd>
            <dt>Envío</dt>
            <dd>
              {p.ciudad}, {p.departamento} · {p.transportadora || 'Sin transportadora'}
              {p.guia && ` · Guía ${p.guia}`}
            </dd>
            {p.cliente && (
              <>
                <dt>Cliente</dt>
                <dd>
                  {p.cliente.nombre} · {p.cliente.telefono}
                  <br />
                  {p.cliente.direccion}
                </dd>
                {p.cliente.notas && (
                  <>
                    <dt>Notas de Dropi</dt>
                    <dd>{p.cliente.notas}</dd>
                  </>
                )}
              </>
            )}
            {p.valores && (
              <>
                <dt>Valores</dt>
                <dd>
                  Total {dinero(p.valores.total, p.valores.moneda)} · Flete {dinero(p.valores.flete, p.valores.moneda)}
                </dd>
              </>
            )}
          </dl>
          <table className="tabla" aria-label="Productos del pedido">
            <thead>
              <tr>
                <th className="numero">Cant.</th>
                <th>Producto</th>
              </tr>
            </thead>
            <tbody>
              {f.lineas.map((l, i) => (
                <tr key={`${l.producto_id_externo ?? 'sin-id'}-${i}`}>
                  <td className="numero">{l.cantidad}</td>
                  <td>
                    {l.nombre}
                    {!l.producto && <span className="pequeno"> · sin catálogo</span>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <table className="tabla" aria-label="Historial de grupos">
            <thead>
              <tr>
                <th>Cuándo</th>
                <th>Estado en Dropi</th>
                <th>Grupo</th>
              </tr>
            </thead>
            <tbody>
              {f.historial.map((h) => (
                <tr key={`${h.ocurrido_en}-${h.grupo}`}>
                  <td>{fechaYHora(h.ocurrido_en)}</td>
                  <td>{h.estado}</td>
                  <td>
                    {h.grupo_anterior ? `${textoDeGrupo(h.grupo_anterior)} → ` : ''}
                    {textoDeGrupo(h.grupo)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {f.historial_del_cliente && <HistorialDelCliente historial={f.historial_del_cliente} />}
          <p className="pequeno">
            Día del pedido: {dia(p.fecha)} · Último cambio en Dropi: {fechaYHora(f.actualizado_en_origen)} · Último cambio
            traído: {fechaYHora(f.sincronizado_en)}
          </p>
        </>
      )}
      <div className="acciones">
        {gestiona && f && !f.retirado && (
          <button type="button" className="boton" disabled={actualizar.isPending} onClick={() => actualizar.mutate()}>
            Actualizar de Dropi
          </button>
        )}
        <button type="button" className="boton" onClick={alCerrar}>
          Cerrar
        </button>
      </div>
      <Mensaje
        error={actualizar.error}
        exito={actualizar.isSuccess ? 'Pedido a Dropi: si cambió algo, aparece aquí en unos segundos.' : null}
      />
    </Dialogo>
  );
}
