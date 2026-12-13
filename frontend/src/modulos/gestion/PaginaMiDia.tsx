import { useMutation } from '@tanstack/react-query';
import { useState } from 'react';
import { Link, useSearchParams } from 'react-router';

import { mensajeDeError } from '@compartido/api/cliente';
import { useEnPausa } from '@compartido/ui';
import { useSesion } from '@modulos/acceso';
import { useEmpresa } from '@modulos/cascaron';
import { TraerDeDropi } from '@modulos/dropi';

import {
  anularGestion,
  useMiDia,
  useRecargarGestion,
  useToma,
  type ColorRuta,
  type ConsultaMiDia,
  type Filtro,
  type MiDia,
  type Tarjeta,
} from './consultas';
import { DialogoWhatsApp } from './DialogoWhatsApp';
import { FichaGestion } from './FichaGestion';
import type { Guardado } from './PanelGestion';
import { TarjetaPedido, type Marcado } from './TarjetaPedido';
import { FILTROS, RUTA, textoDeResultado } from './textos';

function saludo(): string {
  const hora = new Date().getHours();
  return hora < 12 ? 'Buenos días' : hora < 19 ? 'Buenas tardes' : 'Buenas noches';
}

const FILTROS_VALIDOS = new Set<string>(FILTROS.map((f) => f.clave));
const COLORES_VALIDOS = new Set<string>(RUTA.map((r) => r.color));

function Resultados({ dia, titulo }: { dia: MiDia; titulo: string }) {
  const { hoy_resultados: h, progreso } = dia;
  const porcentaje = progreso.total ? Math.min(100, Math.round((progreso.hechos * 100) / progreso.total)) : 0;
  return (
    <section className="tarjeta resultados" aria-label={titulo}>
      <div className="fila">
        <span>
          Trabajados hoy: <strong>{progreso.hechos}</strong> de {progreso.total}
        </span>
        <span>{porcentaje}%</span>
      </div>
      <progress max={Math.max(1, progreso.total)} value={progreso.hechos} aria-label="Trabajados hoy" />
      <h3 className="sub">{titulo}</h3>
      <div className="cifras">
        <div>
          <span>Gestionados</span>
          <strong>{h.gestionados}</strong>
        </div>
        <div>
          <span>Confirmados</span>
          <strong className="texto-bien">{h.confirmados}</strong>
        </div>
        <div>
          <span>Cancelados</span>
          <strong className="texto-mal">{h.cancelados}</strong>
        </div>
      </div>
    </section>
  );
}

/** GES-01 a GES-04 y GES-12 · Mi día: la ruta del día del más viejo al más nuevo (primero lo que no tiene
 * gestión), el progreso y el resultado de hoy, filtros, búsqueda y «Ver a» (administradores). Los
 * filtros quedan en la dirección: un aviso de programados abre `?filtro=programados`.
 *
 * Fase 8 · Con carteras, cada persona ve las cuentas que atiende; al abrir «Gestionado» o el WhatsApp de un pedido,
 * lo toma (GES-15) y las demás lo ven al final de su color, con quién lo tiene. */
export function PaginaMiDia() {
  const sesion = useSesion();
  const { esAdministrador } = useEmpresa();
  const recargar = useRecargarGestion();
  const [parametros, setParametros] = useSearchParams();
  const filtroUrl = parametros.get('filtro') ?? 'todos';
  const filtro = (FILTROS_VALIDOS.has(filtroUrl) ? filtroUrl : 'todos') as Filtro;
  const colorUrl = parametros.get('color') ?? '';
  const color = COLORES_VALIDOS.has(colorUrl) ? (colorUrl as ColorRuta) : undefined;
  const producto = parametros.get('producto') ?? '';
  const ver = parametros.get('ver') ?? undefined;
  const [texto, setTexto] = useState(parametros.get('q') ?? '');
  const q = useEnPausa(texto).trim();
  const consulta: ConsultaMiDia = {
    ver,
    filtro: filtro === 'todos' ? undefined : filtro,
    color,
    producto: producto || undefined,
    q: q || undefined,
  };
  const dia = useMiDia(consulta);
  const [panel, setPanel] = useState<number | null>(null);
  const [whatsapp, setWhatsapp] = useState<{ pedido: number; numero: number; aviso?: number; anticipo?: boolean } | null>(null);
  const [ficha, setFicha] = useState<{ pedido: number; numero: number } | null>(null);
  const [marcado, setMarcado] = useState<Marcado | null>(null);
  const toma = useToma();
  const deshacer = useMutation({
    mutationFn: (id: number) => anularGestion(id),
    onSuccess: () => {
      setMarcado(null);
      recargar();
    },
  });

  const cambiar = (clave: string, valor: string | undefined) =>
    setParametros(
      (antes) => {
        const nuevos = new URLSearchParams(antes);
        if (valor) nuevos.set(clave, valor);
        else nuevos.delete(clave);
        return nuevos;
      },
      { replace: true },
    );

  if (dia.isPending) return <p className="cargando">Cargando Mi día…</p>;
  if (dia.error && !dia.data)
    return (
      <div className="aviso" role="alert">
        {mensajeDeError(dia.error)}
      </div>
    );
  const d = dia.data;
  if (!d) return null;
  const { conteos } = d;
  const personaVista = d.personas.find((p) => p.id === d.ver);
  const titulo = !esAdministrador ? 'Tu resultado hoy' : personaVista ? `Resultado de ${personaVista.nombre} hoy` : 'Resultado del equipo hoy';
  // Quien abre «Gestionado» toma el pedido; si lo cierra sin guardar, lo suelta (guardar lo suelta en el servidor).
  const abrirPanel = (pedido: number, abrir: boolean) => {
    if (panel !== null && panel !== pedido) toma.soltar(panel);
    if (abrir) void toma.tomar(pedido);
    else toma.soltar(pedido);
    setPanel(abrir ? pedido : null);
  };
  // Quien tiene la sesión: los textos de cada tarjeta («Lo estás gestionando») son desde su punto de vista.
  const yo = sesion.data?.id ?? null;
  const esSuDia = d.ver != null && d.ver === yo;
  const alGuardar = (t: Tarjeta) => (g: Guardado) => {
    setPanel(null);
    toma.olvidar(t.pedido.id);
    if (g.whatsapp) setWhatsapp({ pedido: t.pedido.id, numero: t.pedido.id_externo, aviso: g.aviso, anticipo: g.anticipo });
  };
  const porColor = RUTA.map((r) => ({ ...r, tarjetas: d.tarjetas.filter((t) => t.color === r.color) })).filter((g) => g.tarjetas.length > 0);

  return (
    <section aria-labelledby="titulo-mi-dia" className="mi-dia">
      <div className="encabezado-seccion">
        <h2 id="titulo-mi-dia">Mi día</h2>
        <TraerDeDropi />
      </div>
      <p className="saludo">
        {saludo()}, {sesion.data?.nombre ?? ''} 👋
      </p>
      {d.atiende && (
        <p className="pequeno">
          {d.atiende.length === 0
            ? esSuDia
              ? 'No tienes cuentas a cargo: ves solo lo que te asignen.'
              : 'No tiene cuentas a cargo: ve solo lo que le asignen.'
            : `${esSuDia ? 'Atiendes' : 'Atiende'}: ${d.atiende.map((c) => `${c.nombre} (${c.pais})`).join(', ')}.`}
        </p>
      )}
      <p className="pequeno">
        {conteos.todos === 0 && conteos.programados === 0
          ? 'No hay pedidos pendientes de confirmar. ¡Todo al día! 🎉'
          : `${conteos.todos} pendientes en la ruta${conteos.programados_hoy ? ` · ${conteos.programados_hoy} programados para hoy` : ''}`}
        {conteos.por_pasar_a_dropi > 0 && (
          <>
            {' · '}
            <Link to="/app/por-pasar">{conteos.por_pasar_a_dropi} por pasar a Dropi</Link>
          </>
        )}
      </p>

      {esAdministrador && (
        <p className="pequeno">
          <Link to="/app/reparto">Reparto: quién atiende cada cuenta y repartir los pendientes</Link>
        </p>
      )}
      {d.personas.length > 0 && (
        <div className="chips" role="group" aria-label="Ver a">
          <button type="button" className="chip" aria-pressed={d.ver == null} onClick={() => cambiar('ver', undefined)}>
            Equipo
          </button>
          {d.personas.map((p) => (
            <button key={p.id} type="button" className="chip" aria-pressed={d.ver === p.id} onClick={() => cambiar('ver', String(p.id))}>
              {p.nombre}
            </button>
          ))}
        </div>
      )}

      <Resultados dia={d} titulo={titulo} />

      <ol className="ruta" aria-label="Ruta del día">
        {RUTA.map((r, i) => {
          const paso = d.ruta.find((p) => p.color === r.color);
          const total = paso?.total ?? 0;
          return (
            <li key={r.color}>
              <button
                type="button"
                className={`paso ${r.color}`}
                aria-pressed={color === r.color}
                onClick={() => cambiar('color', color === r.color ? undefined : r.color)}
              >
                <span className="paso-titulo">
                  {i + 1}. {r.titulo}
                </span>
                <strong className="paso-total">{total}</strong>
                <span className="pequeno">{r.explicacion}</span>
                <span className="pequeno">
                  <strong>{paso?.sin_gestion ?? 0}</strong> sin ninguna gestión · {paso?.hechos_hoy ?? 0} de {total} hechos hoy
                </span>
              </button>
            </li>
          );
        })}
      </ol>

      <div className="chips filtros" role="group" aria-label="Filtrar pendientes">
        {FILTROS.map((f) => (
          <button
            key={f.clave}
            type="button"
            className="chip"
            aria-pressed={filtro === f.clave}
            onClick={() => cambiar('filtro', f.clave === 'todos' ? undefined : f.clave)}
          >
            {f.texto} {conteos[f.clave]}
          </button>
        ))}
      </div>
      <div className="buscador">
        <input
          type="search"
          value={texto}
          onChange={(e) => setTexto(e.target.value)}
          placeholder="Número, nombre, ciudad, producto o celular…"
          aria-label="Buscar en los pendientes"
          autoComplete="off"
        />
        <button type="button" onClick={() => setTexto('')}>
          Borrar
        </button>
      </div>
      {d.productos.length > 1 && (
        <div className="campo">
          <label htmlFor="producto-mi-dia">Producto</label>
          <select id="producto-mi-dia" value={producto} onChange={(e) => cambiar('producto', e.target.value || undefined)}>
            <option value="">Todos los productos</option>
            {d.productos.map((p) => (
              <option key={p.nombre} value={p.nombre}>
                {p.nombre} ({p.pedidos})
              </option>
            ))}
          </select>
        </div>
      )}

      {marcado && (
        <div className="aviso marcado" role="status">
          #{marcado.numero} quedó <strong>{textoDeResultado(marcado.gestion.resultado).toLowerCase()}</strong>
          {marcado.gestion.motivo && ` (${marcado.gestion.motivo})`}: pásalo en Dropi; queda en{' '}
          <Link to="/app/por-pasar">«Por pasar a Dropi»</Link> hasta que Dropi lo refleje.{' '}
          <button type="button" className="enlace" disabled={deshacer.isPending} onClick={() => deshacer.mutate(marcado.gestion.id)}>
            Deshacer
          </button>
          {deshacer.error && <span> · {mensajeDeError(deshacer.error)}</span>}
        </div>
      )}

      <p className="pequeno" aria-live="polite">
        {d.coinciden === 0
          ? 'No hay pedidos con estos filtros.'
          : d.coinciden > d.tarjetas.length
            ? `Los primeros ${d.tarjetas.length} de ${d.coinciden}: usa los filtros para ver los demás.`
            : `${d.coinciden} ${d.coinciden === 1 ? 'pedido' : 'pedidos'}, del más viejo al más nuevo.`}
      </p>
      {porColor.map((g, i) => (
        <section key={g.color} aria-labelledby={`grupo-${g.color}`}>
          <h3 id={`grupo-${g.color}`} className={`grupo-ruta ${g.color}`}>
            {RUTA.findIndex((r) => r.color === g.color) + 1}. {g.titulo} · {g.tarjetas.length}
            <span className="pequeno"> · {i === 0 && g.color === 'dia_3' ? 'primero los que no tienen ninguna gestión' : g.explicacion.toLowerCase()}</span>
          </h3>
          <ul className="lista" aria-label={g.titulo}>
            {g.tarjetas.map((t) => (
              <TarjetaPedido
                key={t.pedido.id}
                tarjeta={t}
                hoy={d.hoy}
                yo={yo}
                avisoDeToma={toma.avisos[t.pedido.id]}
                abierta={panel === t.pedido.id}
                alAbrirPanel={(abrir) => abrirPanel(t.pedido.id, abrir)}
                alGuardar={alGuardar(t)}
                alMarcar={setMarcado}
                alWhatsApp={() => {
                  void toma.tomar(t.pedido.id);
                  setWhatsapp({ pedido: t.pedido.id, numero: t.pedido.id_externo });
                }}
                alVerFicha={() => setFicha({ pedido: t.pedido.id, numero: t.pedido.id_externo })}
              />
            ))}
          </ul>
        </section>
      ))}

      {whatsapp && (
        <DialogoWhatsApp
          pedido={whatsapp.pedido}
          numero={whatsapp.numero}
          aviso={whatsapp.aviso}
          anticipo={whatsapp.anticipo}
          avisoDeToma={toma.avisos[whatsapp.pedido]}
          alCerrar={() => setWhatsapp(null)}
        />
      )}
      {ficha && <FichaGestion id={ficha.pedido} numero={ficha.numero} alCerrar={() => setFicha(null)} />}
    </section>
  );
}
