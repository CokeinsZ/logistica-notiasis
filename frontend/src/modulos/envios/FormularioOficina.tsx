import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi } from '@compartido/api/cliente';
import { Campo, CampoLista, Dialogo, Mensaje } from '@compartido/ui';

import { guardarOficina, type Oficina, type Propuesta, type TransportadoraDeEmpresa } from './consultas';
import { disponibles, notaDe, OpcionesDeTransportadoras } from './OpcionesDeTransportadoras';
import { lugarDePropuesta } from './PropuestasDeOficinas';

/** ENV-04 · Agregar o editar una oficina. No se borran: se desactivan. La transportadora se elige de la lista
 * de la empresa. ENV-09: agregar una propuesta abre el formulario con sus datos. */
export function FormularioOficina({
  oficina,
  propuesta = null,
  deLaEmpresa,
  alCerrar,
}: {
  oficina: Oficina | null;
  propuesta?: Propuesta | null;
  deLaEmpresa: TransportadoraDeEmpresa[];
  alCerrar: () => void;
}) {
  const lugar = propuesta ? lugarDePropuesta(propuesta) : null;
  // La de la propuesta, si se puede elegir (de la lista de la empresa y activa).
  const deLaPropuesta = disponibles(deLaEmpresa).find((t) => t.id === propuesta?.transportadora?.id)?.id ?? 0;
  const [departamento, setDepartamento] = useState(oficina?.departamento ?? lugar?.departamento ?? '');
  const [ciudad, setCiudad] = useState(oficina?.ciudad ?? lugar?.ciudad ?? '');
  const [direccion, setDireccion] = useState(oficina?.direccion ?? propuesta?.direccion ?? '');
  const [transportadora, setTransportadora] = useState(oficina?.transportadora?.id ?? deLaPropuesta);
  const [nota, setNota] = useState(oficina?.nota ?? '');
  const [activa, setActiva] = useState(oficina?.activa ?? true);
  const guardado = useCambio(guardarOficina, ['envios']);
  const de = (campo: string) => (guardado.error instanceof ErrorApi ? guardado.error.campo(campo) : undefined);

  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    const datos = {
      departamento: departamento || null,
      ciudad,
      direccion,
      transportadora_id: transportadora || null,
      nota: nota || null,
      activa,
    };
    guardado.mutate({ id: oficina?.id ?? null, version: oficina?.version ?? 0, datos }, { onSuccess: alCerrar });
  };

  return (
    <Dialogo
      titulo={oficina ? `Editar oficina de ${oficina.ciudad}` : propuesta ? 'Agregar la oficina propuesta' : 'Agregar oficina'}
      alCerrar={alCerrar}
    >
      <form onSubmit={enviar} aria-label="Oficina">
        {propuesta && (
          <p className="pequeno">
            Se queda con los {propuesta.pedidos} pedidos de esta dirección.
            {propuesta.transportadora && !propuesta.transportadora.de_la_empresa &&
              ` Los llevó ${propuesta.transportadora.nombre}, que no está en la lista de la empresa.`}
          </p>
        )}
        <Campo etiqueta="Departamento (opcional)" value={departamento} maxLength={60}
          onChange={(e) => setDepartamento(e.target.value)} error={de('departamento')} />
        <Campo etiqueta="Ciudad" value={ciudad} required maxLength={80} onChange={(e) => setCiudad(e.target.value)}
          error={de('ciudad')} />
        <Campo etiqueta="Dirección" ayuda="Tal cual se pega en Dropi." value={direccion} required maxLength={250}
          onChange={(e) => setDireccion(e.target.value)} error={de('direccion')} />
        <CampoLista etiqueta="Transportadora (opcional)" value={transportadora}
          onChange={(e) => setTransportadora(Number(e.target.value))} ayuda={notaDe(deLaEmpresa, transportadora)}
          error={de('transportadora_id')}>
          <option value={0}>Sin transportadora</option>
          <OpcionesDeTransportadoras deLaEmpresa={deLaEmpresa} elegida={oficina?.transportadora} />
        </CampoLista>
        <Campo etiqueta="Nota (opcional)" value={nota} maxLength={300} onChange={(e) => setNota(e.target.value)}
          error={de('nota')} />
        {oficina && (
          <label className="casilla">
            <input type="checkbox" checked={activa} onChange={(e) => setActiva(e.target.checked)} />
            Activa (si la desactivas, solo la ve quien edita envíos)
          </label>
        )}
        <div className="acciones">
          <button type="submit" className="boton primario" disabled={guardado.isPending}>
            Guardar
          </button>
          <button type="button" className="boton" onClick={alCerrar}>
            Cancelar
          </button>
        </div>
        <Mensaje error={guardado.error} />
      </form>
    </Dialogo>
  );
}
