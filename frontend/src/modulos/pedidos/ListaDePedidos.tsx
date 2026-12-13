import { useMutation } from '@tanstack/react-query';
import { useState } from 'react';

import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { dia } from '@compartido/formato/fecha';
import { Desplazable, Dialogo, useEnPausa } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import { descargarLista, LARGO_MINIMO, useListaDePedidos, type FiltroDeLista, type Pedido } from './consultas';
import { FichaPedido } from './FichaPedido';
import { claseDeGrupo, textoDeGrupo } from './grupos';

const numero = new Intl.NumberFormat('es-CO');

/** Qué decir cuando una descarga no sale. */
function errorDeDescarga(error: unknown): string {
  if (error instanceof ErrorApi && error.codigo === 'demasiados_pedidos') {
    return `${error.message} Elige menos días o busca algo más preciso.`;
  }
  return mensajeDeError(error);
}

/** PED-10, PED-11 · Los pedidos de una tarjeta del tablero: del más nuevo al más viejo, de 100 en 100, con
 * búsqueda y, con el permiso `exportar`, la descarga en Excel o CSV de toda la lista (con lo buscado). Los datos
 * de los clientes y los valores salen según permiso, como en el resto de la app. */
export function ListaDePedidos({ titulo, filtro, alCerrar }: { titulo: string; filtro: FiltroDeLista; alCerrar: () => void }) {
  const { puede } = useEmpresa();
  const [texto, setTexto] = useState('');
  const [abierto, setAbierto] = useState<Pedido | null>(null);
  const buscado = useEnPausa(texto);
  const lista = useListaDePedidos(filtro, buscado);
  const descarga = useMutation({
    mutationFn: (formato: 'csv' | 'xlsx') => descargarLista(filtro, buscado, formato),
  });

  const paginas = lista.data?.pages ?? [];
  const pedidos = paginas.flatMap((p) => p.pedidos);
  const total = paginas[0]?.total ?? pedidos.length;
  const clientes = puede('ver_clientes');
  const valores = puede('ver_valores');
  const corto = buscado.trim().length > 0 && buscado.trim().length < LARGO_MINIMO;

  return (
    <Dialogo titulo={titulo} alCerrar={alCerrar} ancho>
      <div className="lista-cabecera">
        <div className="buscador">
          <input
            type="search"
            value={texto}
            onChange={(e) => setTexto(e.target.value)}
            placeholder="Buscar nombre, celular, ciudad, producto o guía…"
            aria-label="Buscar en la lista"
            autoComplete="off"
          />
        </div>
        <div className="acciones">
          {puede('exportar') && (
            <>
              <button type="button" className="boton primario" disabled={descarga.isPending || total === 0} onClick={() => descarga.mutate('xlsx')}>
                Descargar Excel
              </button>
              <button type="button" className="boton" disabled={descarga.isPending || total === 0} onClick={() => descarga.mutate('csv')}>
                Descargar CSV
              </button>
            </>
          )}
          <button type="button" className="boton" onClick={alCerrar}>
            Cerrar
          </button>
        </div>
      </div>
      <p className="pequeno" aria-live="polite">
        {descarga.isPending
          ? 'Preparando la descarga…'
          : lista.isPending
            ? 'Cargando pedidos…'
            : `${numero.format(total)} ${total === 1 ? 'pedido' : 'pedidos'}` +
              (pedidos.length < total ? ` · mostrando los ${numero.format(pedidos.length)} más recientes` : '') +
              (clientes ? '.' : '. No tienes permiso para ver los datos de los clientes.')}
        {corto && ` Escribe al menos ${LARGO_MINIMO} letras o números para buscar.`}
      </p>
      {descarga.error && (
        <div className="aviso" role="alert">
          {errorDeDescarga(descarga.error)}
        </div>
      )}
      {lista.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(lista.error)}
        </div>
      )}
      {lista.data && pedidos.length === 0 && <p className="vacio">No hay pedidos.</p>}
      {pedidos.length > 0 && (
        <Desplazable etiqueta="Pedidos de la lista" clase={lista.isPlaceholderData ? 'recargando' : undefined}>
          <table className="tabla lista-pedidos">
            <thead>
              <tr>
                <th scope="col">Pedido</th>
                <th scope="col">Fecha</th>
                {clientes && <th scope="col">Cliente</th>}
                {clientes && <th scope="col">Celular</th>}
                <th scope="col">Ciudad</th>
                {clientes && <th scope="col">Dirección</th>}
                <th scope="col">Producto</th>
                <th scope="col" className="numero">
                  Cant.
                </th>
                {valores && (
                  <th scope="col" className="numero">
                    Valor
                  </th>
                )}
                <th scope="col">Transportadora · guía</th>
                <th scope="col">Estado</th>
              </tr>
            </thead>
            <tbody>
              {pedidos.map((p) => (
                <tr key={p.id}>
                  <td className="sin-salto">
                    <button type="button" className="enlace" onClick={() => setAbierto(p)} aria-label={`Ver la ficha del pedido ${p.id_externo}`}>
                      #{p.id_externo}
                    </button>
                  </td>
                  <td className="sin-salto">{dia(p.fecha)}</td>
                  {clientes && <td>{p.cliente?.nombre || '—'}</td>}
                  {clientes && <td className="sin-salto">{p.cliente?.telefono || '—'}</td>}
                  <td>
                    {p.ciudad}
                    <div className="pequeno">{p.departamento}</div>
                  </td>
                  {clientes && (
                    <td className="ancha">
                      {p.cliente?.direccion || '—'}
                      {p.cliente?.notas && <div className="pequeno">Nota: {p.cliente.notas}</div>}
                    </td>
                  )}
                  <td className="ancha">{p.productos || '—'}</td>
                  <td className="numero">{p.unidades || ''}</td>
                  {valores && <td className="numero sin-salto">{p.valores ? dinero(p.valores.total, p.valores.moneda) : '—'}</td>}
                  <td>
                    {p.transportadora || 'Sin transportadora'}
                    {p.guia && <div className="pequeno">{p.guia}</div>}
                  </td>
                  <td>
                    <span className={claseDeGrupo(p.grupo)}>{textoDeGrupo(p.grupo)}</span>
                    <div className="pequeno">{p.estado}</div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </Desplazable>
      )}
      {lista.hasNextPage && (
        <div className="acciones">
          <button type="button" className="boton" disabled={lista.isFetchingNextPage} onClick={() => void lista.fetchNextPage()}>
            {lista.isFetchingNextPage ? 'Cargando…' : 'Cargar 100 más'}
          </button>
        </div>
      )}
      {abierto && (
        <FichaPedido id={abierto.id} numero={abierto.id_externo} gestiona={puede('gestionar_pedidos')} alCerrar={() => setAbierto(null)} />
      )}
    </Dialogo>
  );
}
