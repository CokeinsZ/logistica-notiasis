import { useMutation } from '@tanstack/react-query';
import { useState, type ReactNode } from 'react';
import { Link } from 'react-router';

import { mensajeDeError } from '@compartido/api/cliente';
import { useSesion } from '@modulos/acceso';

import { anularGestion, useRecargarGestion, useToma, type Tarjeta } from './consultas';
import { DialogoWhatsApp } from './DialogoWhatsApp';
import { FichaGestion } from './FichaGestion';
import type { Guardado } from './PanelGestion';
import { TarjetaPedido, type Marcado } from './TarjetaPedido';
import { textoDeResultado } from './textos';

/** Un grupo de tarjetas: un color de la ruta en Mi día, o todo el apartado de los viejos en Pedidos. */
export interface GrupoDeTarjetas {
  clave: string;
  /** El nombre de la lista (para los lectores de pantalla). */
  nombre: string;
  /** El título del grupo; sin él, solo la lista. */
  titulo?: { texto: ReactNode; clase: string };
  tarjetas: Tarjeta[];
}

/** Las tarjetas de los pendientes con todo lo que se abre desde ellas: el panel «Gestionado», el WhatsApp, la ficha y el
 * aviso de lo recién marcado con «Deshacer». Las usan Mi día y el apartado de los pendientes viejos de Pedidos.
 *
 * Fase 8 · Al abrir «Gestionado» o el WhatsApp de un pedido, quien lo abre lo toma (GES-15); si cierra el panel sin
 * guardar, lo suelta (guardar lo suelta en el servidor). */
export function TarjetasDeGestion({ hoy, resumen, grupos }: { hoy: string; resumen: ReactNode; grupos: GrupoDeTarjetas[] }) {
  const sesion = useSesion();
  const recargar = useRecargarGestion();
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

  const abrirPanel = (pedido: number, abrir: boolean) => {
    if (panel !== null && panel !== pedido) toma.soltar(panel);
    if (abrir) void toma.tomar(pedido);
    else toma.soltar(pedido);
    setPanel(abrir ? pedido : null);
  };
  // Quien tiene la sesión: los textos de cada tarjeta («Lo estás gestionando») son desde su punto de vista.
  const yo = sesion.data?.id ?? null;
  const alGuardar = (t: Tarjeta) => (g: Guardado) => {
    setPanel(null);
    toma.olvidar(t.pedido.id);
    if (g.whatsapp) setWhatsapp({ pedido: t.pedido.id, numero: t.pedido.id_externo, aviso: g.aviso, anticipo: g.anticipo });
  };
  const lista = (g: GrupoDeTarjetas) => (
    <ul className="lista" aria-label={g.nombre}>
      {g.tarjetas.map((t) => (
        <TarjetaPedido
          key={t.pedido.id}
          tarjeta={t}
          hoy={hoy}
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
  );

  return (
    <>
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

      {resumen}
      {grupos.map((g) =>
        g.titulo ? (
          <section key={g.clave} aria-labelledby={`grupo-${g.clave}`}>
            <h3 id={`grupo-${g.clave}`} className={g.titulo.clase}>
              {g.titulo.texto}
            </h3>
            {lista(g)}
          </section>
        ) : (
          <div key={g.clave}>{lista(g)}</div>
        ),
      )}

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
    </>
  );
}
