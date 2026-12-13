import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { fechaYHora } from '@compartido/formato/fecha';

import { Alertas } from './Alertas';
import { textoDeAsignacion, useMarcar, useRecargarGestion, type Gestion, type Tarjeta } from './consultas';
import { ElegirMotivo } from './ElegirMotivo';
import { PanelGestion, type Guardado } from './PanelGestion';
import { diasTexto, insignias, resumenDeGestion } from './textos';

/** Una marca recién hecha: la página la muestra con «Deshacer». */
export interface Marcado {
  numero: number;
  gestion: Gestion;
}

/** Un pedido pendiente en Mi día (GES-01): semáforo, datos, última gestión y nota, quién lo tiene (fase 8) y los
 * botones para trabajarlo. Confirmado y cancelado son marcas: el pedido pasa a «Por pasar a Dropi». Con motivos de
 * cancelación, «Cancelado» pregunta por qué (GES-06). */
export function TarjetaPedido({
  tarjeta,
  hoy,
  yo,
  avisoDeToma,
  abierta,
  alAbrirPanel,
  alGuardar,
  alMarcar,
  alWhatsApp,
  alVerFicha,
}: {
  tarjeta: Tarjeta;
  hoy: string;
  /** Quien mira su propio Mi día (para decir «te lo asignaron»); `null` si mira el equipo u otra persona. */
  yo: number | null;
  /** Otra persona lo tiene: se avisa al abrirlo (no impide gestionarlo). */
  avisoDeToma?: string;
  abierta: boolean;
  alAbrirPanel: (abrir: boolean) => void;
  alGuardar: (guardado: Guardado) => void;
  alMarcar: (marcado: Marcado) => void;
  alWhatsApp: () => void;
  alVerFicha: () => void;
}) {
  const { pedido: p, estado } = tarjeta;
  const recargar = useRecargarGestion();
  const { marcar, activos, eligiendo, confirmar, cancelar, elegir, volver } = useMarcar(p.id, (gestion) => {
    recargar();
    alMarcar({ numero: p.id_externo, gestion });
  });
  const ultima = estado.ultima;
  const nota = tarjeta.notas?.ultima;

  return (
    <li className={`tarjeta pedido ${tarjeta.color}`} aria-label={`Pedido #${p.id_externo}`}>
      <div className="fila">
        <span>
          <span className={`semaforo ${tarjeta.color}`}>● {diasTexto(tarjeta.dias)}</span> <span className="nombre">#{p.id_externo}</span>{' '}
          <span className="pequeno">{fechaYHora(p.creado_en)}</span>
        </span>
        <span className="insignias">
          {insignias(estado, hoy).map((i) => (
            <span key={i.texto} className={i.clase}>
              {i.texto}
            </span>
          ))}
        </span>
      </div>
      <div>
        <strong>{p.nombre_cliente ?? 'Cliente'}</strong>
        {p.telefono && ` · ${p.telefono}`} · {p.ciudad} ({p.departamento})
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
      {tarjeta.alerta_precio && (
        <p className="aviso alerta-precio" role="note">
          ⚠ {tarjeta.alerta_precio.detalle}
        </p>
      )}
      <Alertas alertas={tarjeta.alertas} />
      <div className="pequeno ultima">🕘 {ultima ? resumenDeGestion(ultima, hoy) : 'Sin ninguna gestión'}</div>
      {nota && nota.texto && (
        <div className="pequeno">
          📝 {nota.usuario}: {nota.texto}
        </div>
      )}
      {tarjeta.asignacion && (
        <div className={`pequeno asignacion${tarjeta.tomado_por_otra ? ' tomado' : ''}`}>👤 {textoDeAsignacion(tarjeta.asignacion, yo)}</div>
      )}
      {avisoDeToma && (
        <p className="aviso" role="status">
          {avisoDeToma}
        </p>
      )}
      <div className="botones-gestion">
        <button type="button" className="boton gestionado" aria-expanded={abierta} onClick={() => alAbrirPanel(!abierta)}>
          📞 Gestionado {abierta ? '▴' : '▾'}
        </button>
        <button type="button" className="boton confirmar" disabled={marcar.isPending} onClick={confirmar}>
          ✓ Confirmado
        </button>
        <button type="button" className="boton cancelar" aria-expanded={eligiendo} disabled={marcar.isPending} onClick={cancelar}>
          ✕ Cancelado
        </button>
      </div>
      {eligiendo && <ElegirMotivo motivos={activos} ocupado={marcar.isPending} alElegir={elegir} alVolver={volver} />}
      {marcar.error && (
        <p className="mensaje error" role="alert">
          {mensajeDeError(marcar.error)}
        </p>
      )}
      {abierta && (
        <PanelGestion pedido={p.id} numero={p.id_externo} estado={estado} hoy={hoy} alGuardar={alGuardar} alCerrar={() => alAbrirPanel(false)} />
      )}
      <div className="acciones">
        <button type="button" className="boton whatsapp" onClick={alWhatsApp}>
          💬 WhatsApp
        </button>
        <button type="button" className="boton" onClick={alVerFicha}>
          📝 Ficha y notas{tarjeta.notas ? ` (${tarjeta.notas.cuantas})` : ''}
        </button>
      </div>
    </li>
  );
}
