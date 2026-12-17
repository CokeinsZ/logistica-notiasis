import { useState } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { Dialogo } from '@compartido/ui';

import { agregarPropuestas, PROPUESTAS_POR_VEZ, type Propuesta } from './consultas';

const oficinas = (n: number) => (n === 1 ? '1 oficina' : `${n} oficinas`);

/** ENV-09 · Agregar de una vez las propuestas que se ven: cada una queda como oficina tal como está propuesta (su
 * dirección, su ciudad y la transportadora que más la llevó, si está en la lista de la empresa) y se queda con sus
 * pedidos. Al terminar dice cuántas quedaron y cuáles no, con el motivo. */
export function AgregarPropuestas({ propuestas, alCerrar }: { propuestas: Propuesta[]; alCerrar: () => void }) {
  // Lo que había al abrir: si la lista se recarga mientras tanto, no cambia lo que se va a agregar.
  const [lista] = useState(() => propuestas.slice(0, PROPUESTAS_POR_VEZ));
  const agregado = useCambio(agregarPropuestas, ['envios']);
  const resultado = agregado.data;
  const fuera = [
    ...new Set(lista.flatMap((p) => (p.transportadora && !p.transportadora.de_la_empresa ? [p.transportadora.nombre] : []))),
  ].sort((a, b) => a.localeCompare(b, 'es'));
  const conFuera = lista.filter((p) => p.transportadora && !p.transportadora.de_la_empresa).length;
  const sinTransportadora = lista.filter((p) => !p.transportadora).length;
  const error = agregado.error;

  return (
    <Dialogo titulo="Agregar las oficinas propuestas" alCerrar={alCerrar}>
      {resultado ? (
        <>
          <p role="status">
            {resultado.agregadas === 0
              ? 'No se agregó ninguna oficina.'
              : resultado.agregadas === 1
                ? 'Se agregó 1 oficina.'
                : `Se agregaron ${resultado.agregadas} oficinas.`}
          </p>
          {resultado.unidas > 0 && (
            <p>
              {resultado.unidas === 1 ? '1 propuesta quedó' : `${resultado.unidas} propuestas quedaron`} en otra de estas
              oficinas, con sus pedidos: era la misma dirección con algo más al final.
            </p>
          )}
          {resultado.ya_no_estaban > 0 && (
            <p>
              {resultado.ya_no_estaban === 1 ? '1 ya no estaba' : `${resultado.ya_no_estaban} ya no estaban`}: alguien
              las agregó o las descartó mientras tanto.
            </p>
          )}
          {resultado.omitidas.length > 0 && (
            <>
              <p>
                No se {resultado.omitidas.length === 1 ? 'agregó 1 propuesta' : `agregaron ${resultado.omitidas.length} propuestas`}
                {' '}(siguen en la lista, para agregarlas con «Agregar»):
              </p>
              <ul aria-label="No se agregaron">
                {resultado.omitidas.map((o) => (
                  <li key={`${o.ciudad}-${o.direccion}`}>
                    <strong>{o.ciudad}</strong> · {o.direccion}: {o.motivo}
                  </li>
                ))}
              </ul>
            </>
          )}
          <div className="acciones">
            <button type="button" className="boton primario" onClick={alCerrar}>
              Listo
            </button>
          </div>
        </>
      ) : (
        <>
          <p>
            Se agregan {oficinas(lista.length)} con la dirección como llega en los pedidos, su ciudad y la transportadora que
            más las llevó. Cada una se queda con sus pedidos.
          </p>
          {propuestas.length > lista.length && (
            <p className="pequeno">
              Se agregan las primeras {PROPUESTAS_POR_VEZ}; las otras {propuestas.length - lista.length} quedan para después.
            </p>
          )}
          {conFuera > 0 && (
            <p className="pequeno">
              {conFuera === 1 ? '1 queda' : `${conFuera} quedan`} sin transportadora porque la que{' '}
              {conFuera === 1 ? 'la' : 'las'} llevó no está en la lista de la empresa ({fuera.join(', ')}).
            </p>
          )}
          {sinTransportadora > 0 && (
            <p className="pequeno">
              {sinTransportadora === 1 ? '1 queda' : `${sinTransportadora} quedan`} sin transportadora porque sus pedidos no
              la traen.
            </p>
          )}
          <p className="aviso">
            Revísalas antes: una dirección que se repite puede ser la casa de un cliente y no una oficina. Descarta las que
            no sean oficinas.
          </p>
          <div className="acciones">
            <button type="button" className="boton primario" disabled={agregado.isPending} onClick={() => agregado.mutate(lista.map((p) => p.id))}>
              {agregado.isPending ? 'Agregando…' : `Agregar ${oficinas(lista.length)}`}
            </button>
            <button type="button" className="boton" onClick={alCerrar}>
              Cancelar
            </button>
          </div>
          {error && (
            <p className="mensaje error" role="alert">
              {(error instanceof ErrorApi && error.campo('propuestas')) || mensajeDeError(error)}
            </p>
          )}
        </>
      )}
    </Dialogo>
  );
}
