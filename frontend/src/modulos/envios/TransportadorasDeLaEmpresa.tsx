import { useMemo, useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { mensajeDeError } from '@compartido/api/cliente';
import { nombreDelPais } from '@compartido/formato/pais';
import { Campo, Dialogo, Mensaje } from '@compartido/ui';

import {
  guardarTransportadorasDeLaEmpresa,
  useTransportadorasParaElegir,
  type TransportadoraDeEmpresa,
} from './consultas';

/** Elegir de los catálogos de cada país (los mantiene la plataforma) con qué transportadoras trabaja la empresa,
 * cada una con una nota. Se guarda la lista completa con la versión que se leyó. */
function EditorDeLaLista({
  lista,
  version,
  alCerrar,
}: {
  lista: TransportadoraDeEmpresa[];
  version: string;
  alCerrar: () => void;
}) {
  const catalogo = useTransportadorasParaElegir();
  // La lista y la versión de cuando se abrió: si otra persona la cambia mientras tanto, guardar da 409 en vez de
  // pisar su cambio (la recarga en vivo no las toca).
  const [elegidas, setElegidas] = useState(() => new Map(lista.map((t) => [t.id, t.nota ?? ''])));
  const [versionLeida] = useState(version);
  const guardado = useCambio(guardarTransportadorasDeLaEmpresa, ['envios']);
  const paises = useMemo(() => [...new Set((catalogo.data ?? []).map((t) => t.pais))], [catalogo.data]);

  const cambiar = (id: number, nota: string | null) =>
    setElegidas((antes) => {
      const despues = new Map(antes);
      if (nota === null) despues.delete(id);
      else despues.set(id, nota);
      return despues;
    });
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    const transportadoras = [...elegidas].map(([id, nota]) => ({ id, nota: nota.trim() || null }));
    guardado.mutate({ version: versionLeida, transportadoras }, { onSuccess: alCerrar });
  };

  return (
    <Dialogo titulo="Transportadoras de la empresa" alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Transportadoras de la empresa">
        <p className="pequeno">
          Marca las transportadoras con que trabaja la empresa. Las de Colombia son las que se eligen en cada ciudad y
          oficina. Si quitas una, las ciudades y oficinas que la tienen la conservan hasta que las edites.
        </p>
        {catalogo.isPending && <p className="cargando">Cargando…</p>}
        {catalogo.error && (
          <div className="aviso" role="alert">
            {mensajeDeError(catalogo.error)}
          </div>
        )}
        {paises.map((pais) => (
          <fieldset key={pais} className="lista-de-transportadoras">
            <legend>{nombreDelPais(pais)}</legend>
            {(catalogo.data ?? [])
              .filter((t) => t.pais === pais && (t.activa || elegidas.has(t.id)))
              .map((t) => {
                const nota = elegidas.get(t.id);
                return (
                  <div key={t.id}>
                    <label className="casilla">
                      <input
                        type="checkbox"
                        checked={nota !== undefined}
                        onChange={(e) => cambiar(t.id, e.target.checked ? '' : null)}
                      />
                      {t.nombre}
                      {!t.activa && <span className="insignia">Desactivada</span>}
                    </label>
                    {nota !== undefined && (
                      <Campo etiqueta={`Nota sobre ${t.nombre} (opcional)`} ayuda="Ej: no recoge los sábados."
                        value={nota} maxLength={300} onChange={(e) => cambiar(t.id, e.target.value)} />
                    )}
                  </div>
                );
              })}
          </fieldset>
        ))}
        <div className="acciones">
          <button type="submit" className="boton primario" disabled={guardado.isPending || !catalogo.data}>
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

/** Las transportadoras con que trabaja la empresa, con sus notas. Las ve cualquiera; las cambia quien edita
 * envíos. Abierta mientras la lista está vacía (antes de agregar ciudades u oficinas hay que llenarla). */
export function TransportadorasDeLaEmpresa({
  lista,
  version,
  editor,
}: {
  lista: TransportadoraDeEmpresa[];
  version: string;
  editor: boolean;
}) {
  const [editando, setEditando] = useState(false);
  // Solo al llegar: guardar la lista no la cierra.
  const [abierta] = useState(lista.length === 0);
  const variosPaises = new Set(lista.map((t) => t.pais)).size > 1;
  return (
    <section aria-labelledby="titulo-transportadoras-de-la-empresa">
      <details className="plegable" open={abierta}>
        <summary>
          <h2 id="titulo-transportadoras-de-la-empresa">Transportadoras de la empresa</h2> <b>{lista.length}</b>
        </summary>
        <p className="pequeno">
          Con estas trabaja la empresa: son las que se eligen en cada ciudad y oficina.
          {!editor && ' Las cambia quien edita transportadoras y oficinas.'}
        </p>
        {lista.length === 0 && (
          <p className="vacio">
            {editor ? 'Todavía no hay ninguna. Elige con cuáles trabaja la empresa.' : 'Todavía no hay ninguna.'}
          </p>
        )}
        <ul className="lista" aria-label="Transportadoras de la empresa">
          {lista.map((t) => (
            <li key={t.id} className="tarjeta" aria-label={t.nombre}>
              <div className="fila">
                <span className="nombre">{t.nombre}</span>
                {variosPaises && <span className="pequeno">{nombreDelPais(t.pais)}</span>}
              </div>
              {t.nota && <div className="nota">{t.nota}</div>}
              {!t.activa && <span className="insignia">Desactivada por la plataforma</span>}
            </li>
          ))}
        </ul>
        {editor && (
          <div className="acciones">
            <button type="button" className="boton" onClick={() => setEditando(true)}>
              {lista.length === 0 ? 'Elegir transportadoras' : 'Cambiar la lista'}
            </button>
          </div>
        )}
      </details>
      {editando && <EditorDeLaLista lista={lista} version={version} alCerrar={() => setEditando(false)} />}
    </section>
  );
}
