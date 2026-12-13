import { useMutation } from '@tanstack/react-query';
import { useId, useState, type SubmitEvent } from 'react';

import { ErrorApi } from '@compartido/api/cliente';
import { sumarDias } from '@compartido/formato/fecha';
import { Campo, Mensaje } from '@compartido/ui';

import { registrarGestion, useRecargarGestion, type EstadoGestion, type Gestion } from './consultas';

type Aviso = 'aviso_1' | 'aviso_2' | 'programado';

const OPCIONES: { clave: Aviso; texto: string }[] = [
  { clave: 'aviso_1', texto: 'Aviso 1' },
  { clave: 'aviso_2', texto: 'Aviso 2' },
  { clave: 'programado', texto: 'Programado' },
];

/** Lo que se guardó, para abrir el WhatsApp con la plantilla de ese aviso (NOT-03). */
export interface Guardado {
  gestion: Gestion;
  whatsapp: boolean;
  aviso?: number;
  anticipo: boolean;
}

/** GES-05 · Registrar el aviso 1, el aviso 2 o un programado, con «esperando anticipo» y una nota. «Guardar y
 * abrir WhatsApp» abre después el mensaje del aviso. */
export function PanelGestion({
  pedido,
  numero,
  estado,
  hoy,
  alGuardar,
  alCerrar,
}: {
  pedido: number;
  numero: number;
  estado: EstadoGestion;
  hoy: string;
  alGuardar: (guardado: Guardado) => void;
  alCerrar: () => void;
}) {
  const recargar = useRecargarGestion();
  const id = useId();
  const [aviso, setAviso] = useState<Aviso | null>((estado.siguiente_aviso as Aviso | null | undefined) ?? null);
  const [fecha, setFecha] = useState('');
  const [anticipo, setAnticipo] = useState(estado.esperando_anticipo);
  const [nota, setNota] = useState('');
  const [falta, setFalta] = useState<string | null>(null);
  const guardar = useMutation({
    mutationFn: (whatsapp: boolean) =>
      registrarGestion(pedido, {
        resultado: aviso ?? '',
        programada_para: aviso === 'programado' ? fecha : null,
        esperando_anticipo: anticipo,
        nota: nota.trim() || null,
      }).then((r) => ({ r, whatsapp })),
    onSuccess: ({ r, whatsapp }) => {
      recargar();
      alGuardar({
        gestion: r.gestion,
        whatsapp,
        aviso: aviso === 'aviso_1' ? 1 : aviso === 'aviso_2' ? 2 : undefined,
        anticipo,
      });
    },
  });
  const enviar = (whatsapp: boolean) => {
    if (!aviso) return setFalta('Escoge Aviso 1, Aviso 2 o Programado.');
    if (aviso === 'programado' && !fecha) return setFalta('Escoge la fecha para la que queda programado.');
    setFalta(null);
    guardar.mutate(whatsapp);
  };
  const alEnviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    enviar(false);
  };
  const de = (campo: string) => (guardar.error instanceof ErrorApi ? guardar.error.campo(campo) : undefined);

  return (
    <form className="panel-gestion" aria-label={`Registrar gestión del pedido #${numero}`} onSubmit={alEnviar}>
      <fieldset className="opciones">
        <legend>¿Qué aviso le mandaste?</legend>
        {OPCIONES.map((o) => (
          <label key={o.clave}>
            <input type="radio" name={`${id}-aviso`} checked={aviso === o.clave} onChange={() => setAviso(o.clave)} />
            <span>
              {o.texto}
              {o.clave === estado.siguiente_aviso && ' · sigue'}
            </span>
          </label>
        ))}
      </fieldset>
      {de('resultado') && <p className="mensaje error">{de('resultado')}</p>}
      {aviso === 'programado' && (
        <Campo
          etiqueta="¿Para qué fecha?"
          type="date"
          min={sumarDias(hoy, 1)}
          max={sumarDias(hoy, 90)}
          value={fecha}
          onChange={(e) => setFecha(e.target.value)}
          error={de('programada_para')}
        />
      )}
      <label className="casilla">
        <input type="checkbox" checked={anticipo} onChange={(e) => setAnticipo(e.target.checked)} />
        Esperando anticipo (le pedí el anticipo)
      </label>
      <Campo
        etiqueta="Nota (opcional)"
        maxLength={1000}
        placeholder="No contestó la llamada, le escribí por WhatsApp"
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
