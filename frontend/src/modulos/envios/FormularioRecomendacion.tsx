import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi } from '@compartido/api/cliente';
import { Campo, CampoLista, Dialogo, Mensaje } from '@compartido/ui';

import { borrarRecomendacion, guardarRecomendacion, type Recomendacion, type TransportadoraDeEmpresa } from './consultas';
import { disponibles, notaDe, OpcionesDeTransportadoras } from './OpcionesDeTransportadoras';

/** ENV-02 · Agregar, editar o borrar la recomendación de una ciudad. Se eligen las transportadoras de la lista
 * de la empresa. */
export function FormularioRecomendacion({
  recomendacion,
  deLaEmpresa,
  alCerrar,
}: {
  recomendacion: Recomendacion | null;
  deLaEmpresa: TransportadoraDeEmpresa[];
  alCerrar: () => void;
}) {
  const [ciudad, setCiudad] = useState(recomendacion?.ciudad ?? '');
  const [principal, setPrincipal] = useState(recomendacion?.transportadora.id ?? 0);
  const [alterna, setAlterna] = useState(recomendacion?.alterna?.id ?? 0);
  const [nota, setNota] = useState(recomendacion?.nota ?? '');
  const guardado = useCambio(guardarRecomendacion, ['envios']);
  const borrado = useCambio(borrarRecomendacion, ['envios']);
  const de = (campo: string) => (guardado.error instanceof ErrorApi ? guardado.error.campo(campo) : undefined);

  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    const datos = { ciudad, transportadora_id: principal, alterna_id: alterna || null, nota: nota || null };
    guardado.mutate(
      { id: recomendacion?.id ?? null, version: recomendacion?.version ?? 0, datos },
      { onSuccess: alCerrar },
    );
  };
  const borrar = () => {
    if (recomendacion && window.confirm(`¿Borrar la recomendación de ${recomendacion.ciudad}?`)) {
      borrado.mutate(recomendacion.id, { onSuccess: alCerrar });
    }
  };

  return (
    <Dialogo titulo={recomendacion ? `Editar ${recomendacion.ciudad}` : 'Agregar ciudad'} alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Transportadora por ciudad">
        {disponibles(deLaEmpresa).length === 0 && (
          <p className="aviso" role="status">
            La lista de la empresa no tiene transportadoras de Colombia. Agrégalas en «Transportadoras de la empresa».
          </p>
        )}
        <Campo etiqueta="Ciudad" ayuda="Como llega en los pedidos (ej: Bello)." value={ciudad} required maxLength={80}
          onChange={(e) => setCiudad(e.target.value)} error={de('ciudad')} />
        <CampoLista etiqueta="Transportadora" value={principal} required onChange={(e) => setPrincipal(Number(e.target.value))}
          ayuda={notaDe(deLaEmpresa, principal)} error={de('transportadora_id')}>
          <option value={0} disabled>
            Elige la transportadora
          </option>
          <OpcionesDeTransportadoras deLaEmpresa={deLaEmpresa} elegida={recomendacion?.transportadora} />
        </CampoLista>
        <CampoLista etiqueta="Alterna (opcional)" value={alterna} onChange={(e) => setAlterna(Number(e.target.value))}
          ayuda={notaDe(deLaEmpresa, alterna)} error={de('alterna_id')}>
          <option value={0}>Ninguna</option>
          <OpcionesDeTransportadoras deLaEmpresa={deLaEmpresa} elegida={recomendacion?.alterna} />
        </CampoLista>
        <Campo etiqueta="Nota (opcional)" ayuda="Ej: solo si la bodega es de Bogotá." value={nota} maxLength={300}
          onChange={(e) => setNota(e.target.value)} error={de('nota')} />
        <div className="acciones">
          <button type="submit" className="boton primario" disabled={guardado.isPending || !principal}>
            Guardar
          </button>
          <button type="button" className="boton" onClick={alCerrar}>
            Cancelar
          </button>
          {recomendacion && (
            <button type="button" className="boton peligro" onClick={borrar} disabled={borrado.isPending}>
              Borrar
            </button>
          )}
        </div>
        <Mensaje error={guardado.error ?? borrado.error} />
      </form>
    </Dialogo>
  );
}
