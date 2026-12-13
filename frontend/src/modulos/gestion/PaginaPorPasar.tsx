import { useMutation } from '@tanstack/react-query';
import { useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { duracion, fechaYHora } from '@compartido/formato/fecha';
import { Copiar } from '@compartido/ui';
import { useSesion } from '@modulos/acceso';
import { useEmpresa } from '@modulos/cascaron';
import { TraerDeDropi } from '@modulos/dropi';

import { anularGestion, usePorPasar, useRecargarGestion } from './consultas';
import { FichaGestion } from './FichaGestion';
import { textoDeResultado } from './textos';

/** GES-20 · «Por pasar a Dropi»: lo que se marcó como confirmado o cancelado y Dropi todavía muestra
 * pendiente, con el número para copiarlo y buscarlo en dropi.co. Sale solo cuando la sincronización trae el
 * cambio; pasada la espera de los ajustes, a quien marcó le llega un aviso. */
export function PaginaPorPasar() {
  const sesion = useSesion();
  const { esAdministrador } = useEmpresa();
  const recargar = useRecargarGestion();
  const bandeja = usePorPasar();
  const [ficha, setFicha] = useState<{ pedido: number; numero: number } | null>(null);
  const deshacer = useMutation({ mutationFn: anularGestion, onSuccess: recargar });
  const pedidos = bandeja.data?.pedidos ?? [];

  return (
    <section aria-labelledby="titulo-por-pasar">
      <div className="encabezado-seccion">
        <h2 id="titulo-por-pasar">Por pasar a Dropi</h2>
        <TraerDeDropi />
      </div>
      <p className="pequeno">
        Lo que marcaron como confirmado o cancelado y Dropi todavía muestra pendiente. Copia el número, búscalo en Dropi y
        cámbialo allá: sale de aquí solo cuando Dropi lo refleje.
      </p>
      {bandeja.isPending && <p className="cargando">Cargando…</p>}
      {bandeja.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(bandeja.error)}
        </div>
      )}
      {deshacer.error && (
        <p className="mensaje error" role="alert">
          {mensajeDeError(deshacer.error)}
        </p>
      )}
      {bandeja.data && pedidos.length === 0 && <p className="vacio">Nada por pasar: Dropi ya refleja todo lo marcado. 🎉</p>}
      <ul className="lista" aria-label="Pedidos por pasar a Dropi">
        {pedidos.map(({ pedido: p, marca, minutos, demorado }) => (
          <li key={p.id} className={`tarjeta por-pasar ${marca.resultado}`} aria-label={`Pedido #${p.id_externo}`}>
            <div className="fila">
              <span className="nombre">#{p.id_externo}</span>
              <Copiar texto={String(p.id_externo)} etiqueta={`Copiar el número ${p.id_externo}`} />
            </div>
            <div>
              <span className={marca.resultado === 'confirmado' ? 'insignia bien' : 'insignia mal'}>
                {marca.resultado === 'confirmado' ? '✓' : '✕'} {textoDeResultado(marca.resultado)}
              </span>{' '}
              {marca.motivo && `(${marca.motivo}) `}por {marca.usuario} · hace {duracion(minutos)}
            </div>
            <div className="pequeno">
              {p.nombre_cliente && `${p.nombre_cliente} · `}
              {p.ciudad} · {p.productos}
              {p.total != null && ` · ${dinero(p.total, p.moneda)}`}
            </div>
            <div className="pequeno">Marcado {fechaYHora(marca.registrada_en)} · en Dropi sigue en {p.estado}</div>
            {demorado && (
              <p className="aviso" role="note">
                ⚠ Lleva más de {duracion(bandeja.data?.minutos_espera ?? 0)} sin reflejarse: revísalo en Dropi.
              </p>
            )}
            <div className="acciones">
              <button type="button" className="boton" onClick={() => setFicha({ pedido: p.id, numero: p.id_externo })}>
                Ver ficha
              </button>
              {(esAdministrador || marca.usuario_id === sesion.data?.id) && (
                <button type="button" className="boton peligro" disabled={deshacer.isPending} onClick={() => deshacer.mutate(marca.id)}>
                  Deshacer la marca
                </button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {ficha && <FichaGestion id={ficha.pedido} numero={ficha.numero} alCerrar={() => setFicha(null)} />}
    </section>
  );
}
