import { useMutation } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';

import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { aUnidadMenor, deUnidadMenor, dinero } from '@compartido/formato/dinero';
import { fechaYHora } from '@compartido/formato/fecha';
import { Campo, CampoLista, Mensaje } from '@compartido/ui';

import { anularAnticipo, registrarAnticipo, subirComprobante, useRecargarGestion, type Anticipo } from './consultas';
import { MEDIOS, textoDeMedio } from './textos';

/** Hasta cuánto pesa un comprobante (como el servidor). */
const TAMANO_MAXIMO = 10 * 1024 * 1024;
const TIPOS = 'image/jpeg,image/png,image/webp,application/pdf';

/** El comprobante: la imagen se ve en la ficha; el PDF se abre aparte. El enlace vence en una hora. */
function Comprobante({ comprobante }: { comprobante: NonNullable<Anticipo['comprobante']> }) {
  const nombre = comprobante.nombre ?? 'comprobante';
  if (comprobante.tipo.startsWith('image/'))
    return (
      <a href={comprobante.url} target="_blank" rel="noopener noreferrer" className="comprobante">
        <img src={comprobante.url} alt={`Comprobante: ${nombre}`} loading="lazy" />
      </a>
    );
  return (
    <a href={comprobante.url} target="_blank" rel="noopener noreferrer">
      📄 Ver el comprobante ({nombre})
    </a>
  );
}

/** GES-17 · El anticipo del pedido: el vigente con su comprobante, o el formulario para registrarlo (primero
 * se sube el archivo y luego se guarda el anticipo con él). */
export function SeccionAnticipo({
  pedido,
  moneda,
  anticipo,
  montoSugerido,
  gestiona,
  puedeAnular,
}: {
  pedido: number;
  moneda: string;
  anticipo: Anticipo | null;
  montoSugerido: number | null;
  gestiona: boolean;
  puedeAnular: (a: Anticipo) => boolean;
}) {
  const recargar = useRecargarGestion();
  const [abierto, setAbierto] = useState(false);
  const [monto, setMonto] = useState(montoSugerido != null ? String(deUnidadMenor(montoSugerido, moneda)) : '');
  const [medio, setMedio] = useState('nequi');
  const [referencia, setReferencia] = useState('');
  const [archivo, setArchivo] = useState<File | null>(null);
  const [errorArchivo, setErrorArchivo] = useState<string | null>(null);
  const registrar = useMutation({
    mutationFn: async () => {
      const comprobante = archivo ? await subirComprobante(archivo) : null;
      return registrarAnticipo(pedido, {
        monto: aUnidadMenor(Number(monto), moneda),
        medio,
        referencia: referencia.trim() || null,
        comprobante_id: comprobante?.id ?? null,
      });
    },
    onSuccess: () => {
      setAbierto(false);
      setArchivo(null);
      recargar();
    },
  });
  const anular = useMutation({ mutationFn: anularAnticipo, onSuccess: recargar });
  const de = (campo: string) => (registrar.error instanceof ErrorApi ? registrar.error.campo(campo) : undefined);
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    registrar.mutate();
  };
  const elegirArchivo = (lista: FileList | null) => {
    const elegido = lista?.[0] ?? null;
    if (elegido && elegido.size > TAMANO_MAXIMO) {
      setErrorArchivo('El comprobante pesa más de 10 MB: toma una captura de pantalla o súbelo más liviano.');
      setArchivo(null);
      return;
    }
    setErrorArchivo(null);
    setArchivo(elegido);
  };

  return (
    <section aria-labelledby={`anticipo-${pedido}`}>
      <h4 id={`anticipo-${pedido}`}>Anticipo</h4>
      {anticipo ? (
        <div className="anticipo">
          <div>
            💵 {anticipo.monto != null ? <strong>{dinero(anticipo.monto, moneda)}</strong> : 'Recibido'} por {textoDeMedio(anticipo.medio)}
            {anticipo.referencia && ` · ref. ${anticipo.referencia}`}
          </div>
          <div className="pequeno">
            Lo registró {anticipo.registrado_por} · {fechaYHora(anticipo.registrado_en)}
          </div>
          {anticipo.comprobante ? <Comprobante comprobante={anticipo.comprobante} /> : <div className="pequeno">Sin comprobante.</div>}
          {puedeAnular(anticipo) && (
            <div className="acciones">
              <button type="button" className="boton peligro" disabled={anular.isPending} onClick={() => anular.mutate(anticipo.id)}>
                Anular el anticipo
              </button>
            </div>
          )}
          {anular.error && (
            <p className="mensaje error" role="alert">
              {mensajeDeError(anular.error)}
            </p>
          )}
        </div>
      ) : (
        <p className="pequeno">Sin anticipo registrado.</p>
      )}
      {!anticipo && gestiona && !abierto && (
        <button type="button" className="boton" onClick={() => setAbierto(true)}>
          Registrar anticipo
        </button>
      )}
      {!anticipo && gestiona && abierto && (
        <form className="tarjeta" aria-label="Registrar anticipo" onSubmit={enviar}>
          <Campo etiqueta="Monto" type="number" min={1} inputMode="numeric" required value={monto} onChange={(e) => setMonto(e.target.value)} error={de('monto')} />
          <CampoLista etiqueta="Medio de pago" value={medio} onChange={(e) => setMedio(e.target.value)} error={de('medio')}>
            {MEDIOS.map((m) => (
              <option key={m.clave} value={m.clave}>
                {m.texto}
              </option>
            ))}
          </CampoLista>
          <Campo etiqueta="Referencia (opcional)" maxLength={80} value={referencia} onChange={(e) => setReferencia(e.target.value)} error={de('referencia')} />
          <Campo
            etiqueta="Comprobante (opcional)"
            ayuda="Foto, captura o PDF, hasta 10 MB."
            type="file"
            accept={TIPOS}
            onChange={(e) => elegirArchivo(e.target.files)}
            error={errorArchivo ?? de('comprobante_id')}
          />
          <div className="acciones">
            <button type="submit" className="boton primario" disabled={registrar.isPending || Boolean(errorArchivo)}>
              {registrar.isPending ? 'Guardando…' : 'Guardar anticipo'}
            </button>
            <button type="button" className="boton" onClick={() => setAbierto(false)}>
              Cancelar
            </button>
          </div>
          <Mensaje error={registrar.error} />
        </form>
      )}
    </section>
  );
}
