import { useState, type ComponentType } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { dia } from '@compartido/formato/fecha';
import { useEnPausa } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';
import { TraerDeDropi } from '@modulos/dropi';

import { LARGO_MINIMO, useBusqueda, type Pedido } from './consultas';
import { FichaPedido } from './FichaPedido';
import { claseDeGrupo, textoDeGrupo } from './grupos';

/** La ficha de gestión (módulo `gestion`): la pone la app, así `pedidos` no depende de `gestion`. */
export type FichaDeGestion = ComponentType<{ id: number; numero: number; alCerrar: () => void }>;

/** PED-07 · Buscar un pedido por número, celular, nombre, producto, ciudad o guía, y abrir su ficha. Quien
 * gestiona pedidos abre también su gestión (notas, línea de tiempo, anticipo), aunque ya no esté pendiente.
 *
 * Sin búsqueda, quien gestiona pedidos ve debajo el apartado de los pendientes que pasaron del «Día 7» (ya no salen en
 * Mi día): `PendientesViejos`, del módulo `gestion`, que también pone la app. */
export function PaginaPedidos({ FichaDeGestion, PendientesViejos }: { FichaDeGestion?: FichaDeGestion; PendientesViejos?: ComponentType }) {
  const { puede } = useEmpresa();
  const [texto, setTexto] = useState('');
  const [abierto, setAbierto] = useState<Pedido | null>(null);
  const [gestion, setGestion] = useState<Pedido | null>(null);
  const buscado = useEnPausa(texto);
  const busqueda = useBusqueda(buscado);
  const corto = buscado.trim().length < LARGO_MINIMO;
  const pedidos = corto ? [] : (busqueda.data?.pedidos ?? []);

  return (
    <section aria-labelledby="titulo-pedidos">
      <div className="encabezado-seccion">
        <h2 id="titulo-pedidos">Pedidos</h2>
        <TraerDeDropi />
      </div>
      <div className="buscador">
        <input
          type="search"
          value={texto}
          onChange={(e) => setTexto(e.target.value)}
          placeholder="Número, celular, nombre, producto, ciudad o guía…"
          aria-label="Buscar pedido"
          autoComplete="off"
        />
        <button type="button" onClick={() => setTexto('')}>
          Borrar
        </button>
      </div>
      {corto && <p className="pequeno">Escribe al menos {LARGO_MINIMO} letras o números para buscar.</p>}
      {!corto && busqueda.isPending && <p className="cargando">Buscando…</p>}
      {busqueda.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(busqueda.error)}
        </div>
      )}
      {!corto && busqueda.data && (
        <p className="pequeno" aria-live="polite">
          {pedidos.length === 0
            ? 'Ningún pedido coincide.'
            : busqueda.data.hay_mas
              ? `Los ${pedidos.length} más recientes: escribe algo más preciso para ver los demás.`
              : `${pedidos.length} ${pedidos.length === 1 ? 'pedido' : 'pedidos'}.`}
        </p>
      )}
      <ul className="lista" aria-label="Pedidos encontrados">
        {pedidos.map((p) => (
          <li key={p.id} className="tarjeta" aria-label={`Pedido ${p.id_externo}`}>
            <div className="fila">
              <span className="nombre">#{p.id_externo}</span>
              <span className={claseDeGrupo(p.grupo)}>{textoDeGrupo(p.grupo)}</span>
              <span className="pequeno">{p.estado}</span>
            </div>
            <div className="pequeno">
              {dia(p.fecha)} · {p.ciudad}, {p.departamento} · {p.transportadora || 'Sin transportadora'}
              {p.guia && ` · Guía ${p.guia}`}
            </div>
            <div>{p.productos || 'Sin productos'}</div>
            {p.cliente && (
              <div className="pequeno">
                {p.cliente.nombre} · {p.cliente.telefono}
              </div>
            )}
            {p.valores && <div className="pequeno">Total {dinero(p.valores.total, p.valores.moneda)}</div>}
            <div className="acciones">
              <button type="button" className="boton" onClick={() => setAbierto(p)}>
                Ver ficha
              </button>
              {FichaDeGestion && puede('gestionar_pedidos') && (
                <button type="button" className="boton" onClick={() => setGestion(p)}>
                  Gestión y notas
                </button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {corto && PendientesViejos && puede('gestionar_pedidos') && <PendientesViejos />}
      {abierto && (
        <FichaPedido id={abierto.id} numero={abierto.id_externo} gestiona={puede('gestionar_pedidos')} alCerrar={() => setAbierto(null)} />
      )}
      {gestion && FichaDeGestion && <FichaDeGestion id={gestion.id} numero={gestion.id_externo} alCerrar={() => setGestion(null)} />}
    </section>
  );
}
