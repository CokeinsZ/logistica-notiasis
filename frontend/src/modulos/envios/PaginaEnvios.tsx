import { useMemo, useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { normalizar } from '@compartido/formato/texto';
import { Copiar } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import {
  useOficinas,
  useRecomendaciones,
  useTransportadorasDeLaEmpresa,
  type Oficina,
  type Propuesta,
  type Recomendacion,
  type TransportadoraElegida,
} from './consultas';
import { FormularioOficina } from './FormularioOficina';
import { FormularioRecomendacion } from './FormularioRecomendacion';
import { PropuestasDeOficinas } from './PropuestasDeOficinas';
import { TransportadorasDeLaEmpresa } from './TransportadorasDeLaEmpresa';

type Vista = 'todo' | 'transportadoras' | 'oficinas';
type Edicion =
  | { tipo: 'recomendacion'; registro: Recomendacion | null }
  | { tipo: 'oficina'; registro: Oficina | null; propuesta?: Propuesta };

/** Dónde queda una recomendación: la ciudad escrita y el municipio que se reconoció. */
function lugar(r: Recomendacion): string {
  return [r.ciudad, r.municipio?.nombre, r.municipio?.departamento].join(' ');
}

/** Para quien edita: la ciudad u oficina tiene una transportadora que la empresa quitó de su lista. */
function FueraDeLaLista({ transportadoras }: { transportadoras: (TransportadoraElegida | null | undefined)[] }) {
  return transportadoras.some((t) => t && !t.de_la_empresa) ? (
    <span className="insignia alerta">Transportadora fuera de la lista</span>
  ) : null;
}

/** ENV-01 a ENV-04 · «Transportadoras y oficinas», como en el sistema actual: se escribe la ciudad y sale
 * con qué transportadora enviar y en qué oficinas puede reclamar el cliente (en cada ciudad, primero las más
 * usadas: ENV-09). Quien edita ve además las oficinas propuestas a partir de los pedidos. Abajo, las
 * transportadoras con que trabaja la empresa (las que se eligen en cada ciudad y oficina). */
export function PaginaEnvios() {
  const { puede } = useEmpresa();
  const editor = puede('editar_envios');
  const [busqueda, setBusqueda] = useState('');
  const [vista, setVista] = useState<Vista>('todo');
  const [conDesactivadas, setConDesactivadas] = useState(false);
  const [edicion, setEdicion] = useState<Edicion | null>(null);
  const recomendaciones = useRecomendaciones();
  const oficinas = useOficinas(editor && conDesactivadas);
  const deLaEmpresa = useTransportadorasDeLaEmpresa();
  const lista = deLaEmpresa.data?.transportadoras ?? [];

  const texto = normalizar(busqueda);
  const R = useMemo(
    () => (recomendaciones.data ?? []).filter((r) => normalizar(lugar(r)).includes(texto)),
    [recomendaciones.data, texto],
  );
  const O = useMemo(
    () =>
      (oficinas.data ?? []).filter((o) =>
        normalizar([o.departamento, o.ciudad, o.direccion, o.municipio?.nombre].join(' ')).includes(texto),
      ),
    [oficinas.data, texto],
  );
  const error = recomendaciones.error ?? oficinas.error ?? deLaEmpresa.error;
  const cerrar = () => setEdicion(null);

  return (
    <>
      <div className="buscador">
        <input
          type="search"
          value={busqueda}
          onChange={(e) => setBusqueda(e.target.value)}
          placeholder="Escribe la ciudad (ej: medellin)"
          aria-label="Buscar ciudad"
          autoComplete="off"
        />
        <button type="button" onClick={() => setBusqueda('')}>
          Borrar
        </button>
      </div>
      <div className="chips filtros" role="group" aria-label="Qué mostrar">
        {(
          [
            ['todo', 'Todo', null],
            ['transportadoras', 'Transportadoras', R.length],
            ['oficinas', 'Oficinas', O.length],
          ] as const
        ).map(([clave, nombre, cuantas]) => (
          <button key={clave} type="button" className="chip" aria-pressed={vista === clave} onClick={() => setVista(clave)}>
            {nombre} {cuantas !== null && <b>{cuantas}</b>}
          </button>
        ))}
      </div>
      {error && (
        <div className="aviso" role="alert">
          {mensajeDeError(error)}
        </div>
      )}

      {vista !== 'oficinas' && (
        <section aria-labelledby="titulo-recomendaciones">
          <div className="encabezado-seccion">
            <h2 id="titulo-recomendaciones">Transportadora por ciudad</h2>
            {editor && (
              <button type="button" className="boton primario" onClick={() => setEdicion({ tipo: 'recomendacion', registro: null })}>
                Agregar ciudad
              </button>
            )}
          </div>
          {recomendaciones.isPending && <p className="cargando">Cargando…</p>}
          {recomendaciones.data && R.length === 0 && <p className="vacio">Esta ciudad no está en la lista de transportadoras.</p>}
          <ul className="lista" aria-label="Transportadora por ciudad">
            {R.map((r) => (
              <li key={r.id} className="tarjeta recomendacion" aria-label={r.ciudad}>
                <div className="fila">
                  <span className="nombre">{r.ciudad}</span>
                  <span>
                    <span className="transportadora">{r.transportadora.nombre}</span>
                    {r.alterna && <span className="pequeno"> o {r.alterna.nombre}</span>}
                  </span>
                </div>
                {r.municipio ? (
                  <div className="pequeno">
                    {r.municipio.nombre}, {r.municipio.departamento}
                  </div>
                ) : (
                  editor && <span className="insignia alerta">Ciudad sin reconocer</span>
                )}
                {r.nota && <div className="nota">{r.nota}</div>}
                {editor && <FueraDeLaLista transportadoras={[r.transportadora, r.alterna]} />}
                {editor && (
                  <div className="acciones">
                    <button type="button" className="boton" onClick={() => setEdicion({ tipo: 'recomendacion', registro: r })}>
                      Editar
                    </button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {vista !== 'transportadoras' && (
        <section aria-labelledby="titulo-oficinas">
          <div className="encabezado-seccion">
            <h2 id="titulo-oficinas">Oficinas · reclama en oficina</h2>
            {editor && (
              <button type="button" className="boton primario" onClick={() => setEdicion({ tipo: 'oficina', registro: null })}>
                Agregar oficina
              </button>
            )}
          </div>
          {editor && (
            <PropuestasDeOficinas
              busqueda={busqueda}
              alAgregar={(propuesta) => setEdicion({ tipo: 'oficina', registro: null, propuesta })}
            />
          )}
          {editor && (
            <label className="casilla">
              <input type="checkbox" checked={conDesactivadas} onChange={(e) => setConDesactivadas(e.target.checked)} />
              Ver también las desactivadas
            </label>
          )}
          {oficinas.isPending && <p className="cargando">Cargando…</p>}
          {oficinas.data && O.length === 0 && <p className="vacio">No hay oficinas para esa búsqueda.</p>}
          <ul className="lista" aria-label="Oficinas">
            {O.map((o) => (
              <li key={o.id} className="tarjeta" aria-label={`Oficina de ${o.ciudad}`}>
                <div className="fila">
                  <span className="nombre">{o.ciudad}</span>
                  <span className="pequeno">{o.departamento}</span>
                </div>
                <div className="direccion">
                  <span>{o.direccion}</span>
                  <Copiar texto={o.direccion} etiqueta={`Copiar la dirección de ${o.ciudad}`} />
                </div>
                <div className="nota">
                  {[o.transportadora?.nombre, o.nota].filter(Boolean).join(' · ')}{' '}
                  {!o.activa && <span className="insignia">Desactivada</span>}
                </div>
                {o.usos > 0 && (
                  <div className="pequeno">{o.usos === 1 ? 'Usada en 1 pedido' : `Usada en ${o.usos} pedidos`}</div>
                )}
                {editor && <FueraDeLaLista transportadoras={[o.transportadora]} />}
                {editor && (
                  <div className="acciones">
                    <button type="button" className="boton" onClick={() => setEdicion({ tipo: 'oficina', registro: o })}>
                      Editar
                    </button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {deLaEmpresa.data && (
        <TransportadorasDeLaEmpresa lista={lista} version={deLaEmpresa.data.version} editor={editor} />
      )}

      {edicion?.tipo === 'recomendacion' && (
        <FormularioRecomendacion recomendacion={edicion.registro} deLaEmpresa={lista} alCerrar={cerrar} />
      )}
      {edicion?.tipo === 'oficina' && (
        <FormularioOficina
          oficina={edicion.registro}
          propuesta={edicion.propuesta ?? null}
          deLaEmpresa={lista}
          alCerrar={cerrar}
        />
      )}
    </>
  );
}
