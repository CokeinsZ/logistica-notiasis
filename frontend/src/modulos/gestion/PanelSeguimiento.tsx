import { useMutation } from '@tanstack/react-query';
import { useId, useState, type SubmitEvent } from 'react';

import { ErrorApi } from '@compartido/api/cliente';
import { sumarDias } from '@compartido/formato/fecha';
import { Campo, Mensaje } from '@compartido/ui';

import { registrarSeguimiento, useRecargarGestion, type EstadoSeguimiento, type GestionSeguimiento, type Proceso } from './consultas';
import { RESULTADOS_DEL_PROCESO, SE_HACEN_EN_DROPI, textoDeResultado } from './textos';

/** Lo que se guardó: para abrir el WhatsApp (en oficina, con la plantilla de ese aviso) o recordar que se hace
 * también en Dropi. */
export interface SeguimientoGuardado {
  gestion: GestionSeguimiento;
  whatsapp: boolean;
  aviso?: number;
}

const AYUDAS: Record<string, string> = {
  programado: 'El cliente pidió que se lo lleven otro día.',
  solucionado: 'Lo arreglaste con el cliente: pásalo también en dropi.co (desde aquí no se cambia en Dropi).',
  devolucion_pedida: 'El cliente no lo quiere o no lo va a recoger: pide la devolución también en dropi.co.',
};

/** GES-18 y GES-19 · Registrar el seguimiento de un pedido en novedad (contactado, sin respuesta, programado,
 * solucionado o devolución pedida) o en oficina (aviso 1 o 2, contactado, sin respuesta o devolución pedida), con
 * una nota. En oficina viene escogido el aviso que sigue. «Guardar y abrir WhatsApp» abre después el mensaje. */
export function PanelSeguimiento({
  pedido,
  numero,
  proceso,
  estado,
  hoy,
  alGuardar,
  alCerrar,
}: {
  pedido: number;
  numero: number;
  proceso: Proceso;
  estado: EstadoSeguimiento;
  hoy: string;
  alGuardar: (guardado: SeguimientoGuardado) => void;
  alCerrar: () => void;
}) {
  const recargar = useRecargarGestion();
  const id = useId();
  const [resultado, setResultado] = useState<string | null>(proceso === 'oficina' ? (estado.siguiente_aviso ?? null) : null);
  const [fecha, setFecha] = useState('');
  const [nota, setNota] = useState('');
  const [falta, setFalta] = useState<string | null>(null);
  const guardar = useMutation({
    mutationFn: (whatsapp: boolean) =>
      registrarSeguimiento(pedido, {
        proceso,
        resultado: resultado ?? '',
        programada_para: resultado === 'programado' ? fecha : null,
        nota: nota.trim() || null,
      }).then((r) => ({ r, whatsapp })),
    onSuccess: ({ r, whatsapp }) => {
      recargar();
      alGuardar({ gestion: r.gestion, whatsapp, aviso: resultado === 'aviso_1' ? 1 : resultado === 'aviso_2' ? 2 : undefined });
    },
    // Dropi ya lo cambió de grupo: la lista se recarga y el pedido sale.
    onError: (error) => {
      if (error instanceof ErrorApi && error.estado === 409) recargar();
    },
  });
  const opciones = RESULTADOS_DEL_PROCESO[proceso];
  const enviar = (whatsapp: boolean) => {
    if (!resultado) return setFalta(`Escoge ${opciones.map(textoDeResultado).join(', ').toLowerCase()}.`);
    if (resultado === 'programado' && !fecha) return setFalta('Escoge el día que pidió el cliente.');
    setFalta(null);
    guardar.mutate(whatsapp);
  };
  const alEnviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    enviar(false);
  };
  const de = (campo: string) => (guardar.error instanceof ErrorApi ? guardar.error.campo(campo) : undefined);
  const ayuda = resultado ? AYUDAS[resultado] : undefined;

  return (
    <form className="panel-gestion" aria-label={`Registrar seguimiento del pedido #${numero}`} onSubmit={alEnviar}>
      <fieldset className="opciones">
        <legend>{proceso === 'novedad' ? '¿Qué pasó con la novedad?' : '¿Qué hiciste?'}</legend>
        {opciones.map((clave) => (
          <label key={clave}>
            <input type="radio" name={`${id}-resultado`} checked={resultado === clave} onChange={() => setResultado(clave)} />
            <span>
              {textoDeResultado(clave)}
              {clave === estado.siguiente_aviso && ' · sigue'}
            </span>
          </label>
        ))}
      </fieldset>
      {de('resultado') && <p className="mensaje error">{de('resultado')}</p>}
      {ayuda && (
        <p className={`pequeno${resultado && SE_HACEN_EN_DROPI.has(resultado) ? ' aviso' : ''}`} role="note">
          {ayuda}
        </p>
      )}
      {resultado === 'programado' && (
        <Campo
          etiqueta="¿Para qué día?"
          type="date"
          min={sumarDias(hoy, 1)}
          max={sumarDias(hoy, 90)}
          value={fecha}
          onChange={(e) => setFecha(e.target.value)}
          error={de('programada_para')}
        />
      )}
      <Campo
        etiqueta="Nota (opcional)"
        maxLength={1000}
        placeholder={proceso === 'novedad' ? 'Dio otra dirección: Calle 12 # 3-45, casa azul' : 'Dice que pasa el sábado por la mañana'}
        value={nota}
        onChange={(e) => setNota(e.target.value)}
        error={de('nota')}
      />
      {falta && (
        <p className="mensaje error" role="alert">
          {falta}
        </p>
      )}
      <div className="acciones">
        <button type="submit" className="boton primario" disabled={guardar.isPending}>
          Guardar
        </button>
        <button type="button" className="boton whatsapp" disabled={guardar.isPending} onClick={() => enviar(true)}>
          Guardar y abrir WhatsApp
        </button>
        <button type="button" className="boton" onClick={alCerrar}>
          Cerrar
        </button>
      </div>
      <Mensaje error={guardar.error} />
    </form>
  );
}
