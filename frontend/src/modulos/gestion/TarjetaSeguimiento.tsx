import { dinero } from '@compartido/formato/dinero';
import { fechaYHora } from '@compartido/formato/fecha';
import { Copiar } from '@compartido/ui';

import type { EnSeguimiento, Proceso } from './consultas';
import { PanelSeguimiento, type SeguimientoGuardado } from './PanelSeguimiento';
import { diasTexto, insigniasDeSeguimiento, PROCESOS, resumenDeSeguimiento } from './textos';

/** GES-18 y GES-19 · Un pedido en novedad o en oficina: los días que lleva en el grupo, lo que dice la transportadora,
 * los datos del cliente y del envío, la última gestión desde que entró y los botones para seguirlo. */
export function TarjetaSeguimiento({
  item,
  proceso,
  hoy,
  abierta,
  alAbrirPanel,
  alGuardar,
  alWhatsApp,
  alVerFicha,
}: {
  item: EnSeguimiento;
  proceso: Proceso;
  hoy: string;
  abierta: boolean;
  alAbrirPanel: (abrir: boolean) => void;
  alGuardar: (guardado: SeguimientoGuardado) => void;
  alWhatsApp: () => void;
  alVerFicha: () => void;
}) {
  const { pedido: p, seguimiento: s } = item;
  const en = PROCESOS.find((x) => x.clave === proceso)?.en ?? '';
  const ultima = s.estado.ultima;

  return (
    <li className={`tarjeta pedido ${s.color}`} aria-label={`Pedido #${p.id_externo}`}>
      <div className="fila">
        <span>
          <span className={`semaforo ${s.color}`}>
            ● {diasTexto(s.dias)} {en}
          </span>{' '}
          <span className="nombre">#{p.id_externo}</span> <span className="pequeno">{p.estado}</span>
        </span>
        <span className="insignias">
          {insigniasDeSeguimiento(s, hoy).map((i) => (
            <span key={i.texto} className={i.clase}>
              {i.texto}
            </span>
          ))}
        </span>
      </div>
      {p.novedad && (
        <p className="aviso novedad" role="note">
          🚚 {p.novedad}
        </p>
      )}
      <div>
        <strong>{p.nombre_cliente ?? 'Cliente'}</strong>
        {p.telefono && ` · ${p.telefono}`} · {p.ciudad} ({p.departamento})
      </div>
      <div>
        {p.transportadora || 'Sin transportadora'}
        {p.guia && ` · Guía ${p.guia}`}
      </div>
      <div>
        {p.productos || 'Sin productos'}
        {p.total != null && (
          <>
            {' · '}
            <strong>{dinero(p.total, p.moneda)}</strong>
          </>
        )}
      </div>
      {p.direccion && <div className="pequeno">{p.direccion}</div>}
      <div className="pequeno ultima">
        🕘 {ultima ? resumenDeSeguimiento(ultima, hoy) : `Sin gestión desde que entró (${fechaYHora(s.desde)})`}
      </div>
      <div className="botones-gestion">
        <button type="button" className="boton gestionado" aria-expanded={abierta} onClick={() => alAbrirPanel(!abierta)}>
          📞 Registrar {abierta ? '▴' : '▾'}
        </button>
      </div>
      {abierta && (
        <PanelSeguimiento
          pedido={p.id}
          numero={p.id_externo}
          proceso={proceso}
          estado={s.estado}
          hoy={hoy}
          alGuardar={alGuardar}
          alCerrar={() => alAbrirPanel(false)}
        />
      )}
      <div className="acciones">
        <button type="button" className="boton whatsapp" onClick={alWhatsApp}>
          💬 WhatsApp
        </button>
        <button type="button" className="boton" onClick={alVerFicha}>
          📝 Ficha y oficinas
        </button>
        {p.guia && <Copiar texto={p.guia} etiqueta={`Copiar la guía ${p.guia}`} />}
      </div>
    </li>
  );
}
