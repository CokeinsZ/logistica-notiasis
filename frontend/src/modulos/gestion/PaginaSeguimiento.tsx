import { useMutation } from '@tanstack/react-query';
import { useState } from 'react';
import { useSearchParams } from 'react-router';

import { mensajeDeError } from '@compartido/api/cliente';
import { useEnPausa } from '@compartido/ui';
import { TraerDeDropi } from '@modulos/dropi';

import { anularGestion, useRecargarGestion, useSeguimiento, type GestionSeguimiento, type Proceso, type Turno } from './consultas';
import { DialogoWhatsApp } from './DialogoWhatsApp';
import { FichaGestion } from './FichaGestion';
import type { SeguimientoGuardado } from './PanelSeguimiento';
import { TarjetaSeguimiento } from './TarjetaSeguimiento';
import { deProceso, PROCESOS, SE_HACEN_EN_DROPI, textoDeResultado, TURNOS } from './textos';

/** Los conteos de un proceso por turno (las claves de la API). */
const CONTEO: Record<Turno, 'por_seguir' | 'seguidos_hoy' | 'programados' | 'cerrados'> = {
  por_seguir: 'por_seguir',
  seguido_hoy: 'seguidos_hoy',
  programado: 'programados',
  cerrado: 'cerrados',
};

/** GES-18 y GES-19 · Novedades y oficina: los pedidos que Dropi tiene en novedad o esperando en una oficina, en su
 * turno (primero lo que nadie ha seguido hoy, del que lleva más días al más nuevo), con lo que dice la
 * transportadora. Se registra cada contacto o aviso, se abre el WhatsApp con las plantillas del proceso (en oficina,
 * con la oficina de la ciudad del cliente) y la ficha con las oficinas para copiar en Dropi (ENV-08). Solucionado y
 * devolución pedida se hacen además en dropi.co: el pedido sale de aquí cuando Dropi lo cambia. El proceso, el
 * turno y la búsqueda quedan en la dirección. */
export function PaginaSeguimiento() {
  const recargar = useRecargarGestion();
  const [parametros, setParametros] = useSearchParams();
  const proceso: Proceso = parametros.get('proceso') === 'oficina' ? 'oficina' : 'novedad';
  const turno = TURNOS.find((t) => t.clave === parametros.get('turno'))?.clave;
  const [texto, setTexto] = useState(parametros.get('q') ?? '');
  const q = useEnPausa(texto).trim();
  const seguimiento = useSeguimiento(proceso, q || undefined);
  const [panel, setPanel] = useState<number | null>(null);
  const [whatsapp, setWhatsapp] = useState<{ pedido: number; numero: number; aviso?: number } | null>(null);
  const [ficha, setFicha] = useState<{ pedido: number; numero: number } | null>(null);
  const [guardado, setGuardado] = useState<{ numero: number; gestion: GestionSeguimiento } | null>(null);
  const deshacer = useMutation({
    mutationFn: (id: number) => anularGestion(id),
    onSuccess: () => {
      setGuardado(null);
      recargar();
    },
  });

  const cambiar = (cambios: Record<string, string | undefined>) =>
    setParametros(
      (antes) => {
        const nuevos = new URLSearchParams(antes);
        for (const [clave, valor] of Object.entries(cambios)) {
          if (valor) nuevos.set(clave, valor);
          else nuevos.delete(clave);
        }
        return nuevos;
      },
      { replace: true },
    );

  if (seguimiento.isPending) return <p className="cargando">Cargando novedades y oficina…</p>;
  if (seguimiento.error && !seguimiento.data)
    return (
      <div className="aviso" role="alert">
        {mensajeDeError(seguimiento.error)}
      </div>
    );
  const s = seguimiento.data;
  if (!s) return null;
  const conteo = proceso === 'novedad' ? s.novedades : s.en_oficina;
  const delProceso = deProceso(proceso);
  const grupos = TURNOS.filter((t) => !turno || t.clave === turno)
    .map((t) => ({ ...t, pedidos: s.pedidos.filter((x) => x.seguimiento.turno === t.clave) }))
    .filter((g) => g.pedidos.length > 0);
  const alGuardar = (pedido: number, numero: number) => (g: SeguimientoGuardado) => {
    setPanel(null);
    setGuardado({ numero, gestion: g.gestion });
    if (g.whatsapp) setWhatsapp({ pedido, numero, aviso: g.aviso });
  };

  return (
    <section aria-labelledby="titulo-seguimiento" className="mi-dia seguimiento">
      <div className="encabezado-seccion">
        <h2 id="titulo-seguimiento">Novedades y oficina</h2>
        <TraerDeDropi />
      </div>
      <p className="pequeno">
        Los pedidos que Dropi tiene en novedad o esperando en una oficina. Lo que registras aquí queda para el equipo: solucionar
        la novedad o pedir la devolución se hace además en dropi.co.
      </p>
      {s.atiende && (
        <p className="pequeno">
          {s.atiende.length === 0
            ? 'No tienes cuentas a cargo: no ves pedidos de ninguna cuenta.'
            : `Atiendes: ${s.atiende.map((c) => `${c.nombre} (${c.pais})`).join(', ')}.`}
        </p>
      )}

      <div className="chips pestanas" role="group" aria-label="Proceso">
        {PROCESOS.map((x) => {
          const c = x.clave === 'novedad' ? s.novedades : s.en_oficina;
          return (
            <button
              key={x.clave}
              type="button"
              className="chip"
              aria-pressed={proceso === x.clave}
              onClick={() => {
                setPanel(null);
                cambiar({ proceso: x.clave === 'novedad' ? undefined : x.clave, turno: undefined });
              }}
            >
              {x.titulo} {c.total}
              {c.por_seguir > 0 && <span className="insignia alerta">{c.por_seguir} por seguir</span>}
            </button>
          );
        })}
      </div>

      <div className="chips filtros" role="group" aria-label={`Filtrar ${delProceso.titulo.toLowerCase()}`}>
        <button type="button" className="chip" aria-pressed={!turno} onClick={() => cambiar({ turno: undefined })}>
          Todos {conteo.total}
        </button>
        {TURNOS.map((t) => (
          <button key={t.clave} type="button" className="chip" aria-pressed={turno === t.clave} onClick={() => cambiar({ turno: turno === t.clave ? undefined : t.clave })}>
            {t.titulo} {conteo[CONTEO[t.clave]]}
          </button>
        ))}
      </div>
      <div className="buscador">
        <input
          type="search"
          value={texto}
          onChange={(e) => setTexto(e.target.value)}
          placeholder="Número, nombre, ciudad, guía, novedad o celular…"
          aria-label={`Buscar ${delProceso.titulo.toLowerCase()}`}
          autoComplete="off"
        />
        <button type="button" onClick={() => setTexto('')}>
          Borrar
        </button>
      </div>

      {guardado && (
        <div className="aviso marcado" role="status">
          #{guardado.numero}: <strong>{textoDeResultado(guardado.gestion.resultado).toLowerCase()}</strong>
          {SE_HACEN_EN_DROPI.has(guardado.gestion.resultado)
            ? '. Hazlo también en dropi.co: sale de aquí cuando Dropi lo cambie.'
            : ' guardado.'}{' '}
          <button type="button" className="enlace" disabled={deshacer.isPending} onClick={() => deshacer.mutate(guardado.gestion.id)}>
            Deshacer
          </button>
          {deshacer.error && <span> · {mensajeDeError(deshacer.error)}</span>}
        </div>
      )}

      <p className="pequeno" aria-live="polite">
        {s.coinciden === 0
          ? q
            ? 'Ningún pedido coincide con la búsqueda.'
            : `No hay pedidos ${delProceso.en}. ¡Todo al día! 🎉`
          : s.coinciden > s.pedidos.length
            ? `Los primeros ${s.pedidos.length} de ${s.coinciden}: busca para ver los demás.`
            : `${s.coinciden} ${s.coinciden === 1 ? 'pedido' : 'pedidos'} ${delProceso.en}.`}
      </p>
      {grupos.map((g) => (
        <section key={g.clave} aria-labelledby={`turno-${g.clave}`}>
          <h3 id={`turno-${g.clave}`} className="grupo-ruta">
            {g.titulo} · {g.pedidos.length}
            <span className="pequeno"> · {g.explicacion.toLowerCase()}</span>
          </h3>
          <ul className="lista" aria-label={g.titulo}>
            {g.pedidos.map((x) => (
              <TarjetaSeguimiento
                key={x.pedido.id}
                item={x}
                proceso={proceso}
                hoy={s.hoy}
                abierta={panel === x.pedido.id}
                alAbrirPanel={(abrir) => setPanel(abrir ? x.pedido.id : null)}
                alGuardar={alGuardar(x.pedido.id, x.pedido.id_externo)}
                alWhatsApp={() => setWhatsapp({ pedido: x.pedido.id, numero: x.pedido.id_externo })}
                alVerFicha={() => setFicha({ pedido: x.pedido.id, numero: x.pedido.id_externo })}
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
          proceso={proceso}
          alCerrar={() => setWhatsapp(null)}
        />
      )}
      {ficha && <FichaGestion id={ficha.pedido} numero={ficha.numero} alCerrar={() => setFicha(null)} />}
    </section>
  );
}
