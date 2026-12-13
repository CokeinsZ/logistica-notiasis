import { useMutation } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';

import { ErrorApi } from '@compartido/api/cliente';
import { CampoArea, Mensaje } from '@compartido/ui';

import { agregarNota, useEtiquetas, useRecargarGestion } from './consultas';

/** GES-10 · Una nota con texto, etiquetas o ambos. */
export function NuevaNota({ pedido }: { pedido: number }) {
  const recargar = useRecargarGestion();
  const etiquetas = useEtiquetas();
  const activas = (etiquetas.data ?? []).filter((e) => e.activa);
  const [texto, setTexto] = useState('');
  const [elegidas, setElegidas] = useState<number[]>([]);
  const guardar = useMutation({
    mutationFn: () => agregarNota(pedido, texto.trim() || null, elegidas),
    onSuccess: () => {
      setTexto('');
      setElegidas([]);
      recargar();
    },
  });
  const de = (campo: string) => (guardar.error instanceof ErrorApi ? guardar.error.campo(campo) : undefined);
  const alternar = (id: number) => setElegidas((antes) => (antes.includes(id) ? antes.filter((e) => e !== id) : [...antes, id]));
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    guardar.mutate();
  };
  const vacia = !texto.trim() && elegidas.length === 0;

  return (
    <form aria-label="Agregar nota" onSubmit={enviar}>
      <CampoArea etiqueta="Nota" maxLength={1000} value={texto} onChange={(e) => setTexto(e.target.value)} error={de('texto')} />
      {activas.length > 0 && (
        <fieldset className="permisos" aria-label="Etiquetas de la nota">
          {activas.map((e) => (
            <label key={e.id}>
              <input type="checkbox" checked={elegidas.includes(e.id)} onChange={() => alternar(e.id)} />
              {e.nombre}
            </label>
          ))}
        </fieldset>
      )}
      {de('etiquetas') && <p className="mensaje error">{de('etiquetas')}</p>}
      <div className="acciones">
        <button type="submit" className="boton primario" disabled={guardar.isPending || vacia}>
          Agregar nota
        </button>
      </div>
      <Mensaje error={guardar.error} exito={guardar.isSuccess ? 'Nota agregada.' : null} />
    </form>
  );
}
