import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { dia } from '@compartido/formato/fecha';
import { Campo, Desplazable, Mensaje } from '@compartido/ui';
import { useTienda } from '@modulos/cascaron';

import { cambiarHoras, tomarCorte, useHorasDeCortes, type Corte, type FilaDeCorte, type HorasDeCortes } from './consultas';
import { numero } from './formato';

/** «5 dic 2026 · 12:00», con la hora real si no fue la programada y quién lo tomó a mano. */
function CuandoDelCorte({ corte }: { corte: Corte }) {
  const programada = corte.hora_programada;
  return (
    <>
      <span className="sin-salto">
        {dia(corte.fecha)} · {programada ?? corte.hora}
      </span>
      {programada && programada !== corte.hora && <span className="pequeno"> ({corte.hora})</span>}
      {corte.tomado_por && <div className="pequeno">a mano, {corte.tomado_por}</div>}
    </>
  );
}

const guion = (fila: FilaDeCorte, valor: number) => (fila.fila === 'sin_marcar' ? '–' : numero(valor));

/** Lo de cada persona desde el corte anterior del mismo día: gestionados, confirmados y cancelados. */
function TablaDeCortes({ cortes }: { cortes: Corte[] }) {
  if (cortes.length === 0) return <p className="vacio">Sin cortes en estos días.</p>;
  return (
    <Desplazable etiqueta="Cortes" clase="tarjeta">
      <table className="tabla cortes">
        <caption className="oculto">Cortes</caption>
        <thead>
          <tr>
            <th scope="col">Corte</th>
            <th scope="col">Persona</th>
            <th scope="col" className="numero">
              Gestionados
            </th>
            <th scope="col" className="numero">
              Confirmados
            </th>
            <th scope="col" className="numero">
              Cancelados
            </th>
          </tr>
        </thead>
        {cortes.map((c) => (
          <tbody key={c.id}>
            {c.filas.length === 0 && (
              // Con una tienda elegida: los cortes de antes del 17/12/2026 (o de antes de conectar la tienda) solo
              // guardaron los números de todas.
              <tr>
                <th scope="row">
                  <CuandoDelCorte corte={c} />
                </th>
                <td colSpan={4} className="pequeno">
                  Sin números de esta tienda: el corte se tomó antes de que se guardaran por tienda. Elige «Todas las
                  tiendas» arriba para verlo.
                </td>
              </tr>
            )}
            {c.filas.map((f, i) => (
              <tr key={`${f.fila}-${f.usuario_id ?? f.nombre}`} className={f.fila === 'equipo' ? 'total' : undefined}>
                {i === 0 && (
                  <th scope="rowgroup" rowSpan={c.filas.length}>
                    <CuandoDelCorte corte={c} />
                  </th>
                )}
                <td>{f.nombre}</td>
                <td className="numero">{guion(f, f.gestionados_corte)}</td>
                <td className="numero texto-bien">{numero(f.confirmados_corte)}</td>
                <td className="numero texto-mal">{numero(f.cancelados_corte)}</td>
              </tr>
            ))}
          </tbody>
        ))}
      </table>
    </Desplazable>
  );
}

/** COR-01 a COR-03 · Los cortes del periodo (una fila por persona) y, para administradores, «Tomar corte ahora».
 * Solo se muestran los de gestión: los de la plataforma (la foto de los números de Dropi a esa hora, como en el
 * sistema anterior) se siguen tomando, pero no se muestran. Con una tienda elegida arriba, las filas son las de esa
 * tienda: cada corte de gestión las guarda para todas y para cada tienda desde el 17/12/2026. */
export function Cortes({ cortes, administrador }: { cortes: Corte[]; administrador: boolean }) {
  const { tienda } = useTienda();
  const tomar = useCambio(tomarCorte, ['cortes']);
  const tomado = tomar.data?.cortes[0];
  return (
    <details className="cortes-detalle">
      <summary>Ver los cortes</summary>
      {administrador && (
        <div className="acciones">
          <button type="button" className="boton primario" disabled={tomar.isPending} onClick={() => tomar.mutate(undefined)}>
            {tomar.isPending ? 'Tomando corte…' : 'Tomar corte ahora'}
          </button>
          <span className="pequeno" role="status">
            {tomado && !tomar.isPending ? `Corte tomado a las ${tomado.hora}.` : ''}
          </span>
        </div>
      )}
      {tomar.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(tomar.error)}
        </div>
      )}
      <p className="pequeno">
        Cada corte cuenta lo de cada persona desde el corte anterior del mismo día. <strong>Gestionados</strong> = pedidos
        con aviso o programado registrado con el botón. <strong>Confirmados</strong> y <strong>Cancelados</strong> =
        salieron de pendiente en Dropi; se le asignan a quien tocó el botón, y si nadie lo tocó salen como «Sin marcar».
        {tienda && ` Son solo los pedidos de ${tienda.nombre}.`}
      </p>
      <TablaDeCortes cortes={cortes.filter((c) => c.tipo === 'gestion')} />
    </details>
  );
}

/** «08:00, 12:00» → ["08:00", "12:00"]: el servidor revisa cada una, las ordena y quita las repetidas. */
function horasEscritas(texto: string): string[] {
  return texto
    .split(/[,;\s]+/)
    .map((h) => h.trim())
    .filter(Boolean);
}

type Guardado = ReturnType<typeof useGuardarHoras>;

function useGuardarHoras() {
  return useCambio(cambiarHoras, ['cortes']);
}

/** Solo las de los cortes que se muestran (los de gestión); las de la plataforma se guardan como estaban. */
function FormularioDeHoras({ horas, guardado }: { horas: HorasDeCortes; guardado: Guardado }) {
  const [gestion, setGestion] = useState(horas.gestion.join(', '));
  const error = guardado.error instanceof ErrorApi ? guardado.error : null;
  const alGuardar = (evento: SubmitEvent) => {
    evento.preventDefault();
    guardado.mutate({ gestion: horasEscritas(gestion), plataforma: horas.plataforma, version: horas.version });
  };
  return (
    <form className="tarjeta" onSubmit={alGuardar}>
      <Campo
        etiqueta="Horas"
        ayuda="Separadas por coma, en formato de 24 horas. Ej.: 08:00, 12:00, 18:00"
        value={gestion}
        onChange={(e) => setGestion(e.target.value)}
        error={error?.campo('gestion')}
      />
      <button type="submit" className="enviar" disabled={guardado.isPending}>
        {guardado.isPending ? 'Guardando…' : 'Guardar horas'}
      </button>
    </form>
  );
}

/** CFG-02 · Las horas de los cortes: las ve quien ve el desempeño; las cambia un administrador (con la versión
 * que leyó: si otra persona las cambió antes, se recargan y se avisa). */
export function HorasDeLosCortes({ administrador }: { administrador: boolean }) {
  const horas = useHorasDeCortes();
  const guardado = useGuardarHoras();
  if (horas.isPending) return <p className="cargando">Cargando…</p>;
  if (horas.error)
    return (
      <div className="aviso" role="alert">
        {mensajeDeError(horas.error)}
      </div>
    );
  if (!administrador) {
    return (
      <p className="pequeno">
        {horas.data.gestion.length ? `A las ${horas.data.gestion.join(', ')}` : 'Ninguna'}. Las cambia un administrador.
      </p>
    );
  }
  const cambiadas = guardado.error instanceof ErrorApi && guardado.error.codigo === 'registro_cambiado';
  return (
    <>
      {/* Con otra versión (la guardó alguien, o esta misma persona), el formulario vuelve a empezar con lo nuevo. */}
      <FormularioDeHoras key={horas.data.version} horas={horas.data} guardado={guardado} />
      {cambiadas ? (
        <p className="mensaje error" role="alert">
          Otra persona cambió las horas mientras las editabas: ya están las nuevas, revísalas y vuelve a guardar.
        </p>
      ) : (
        <Mensaje error={guardado.error} exito={guardado.isSuccess ? 'Horas guardadas. Los próximos cortes se toman a esas horas.' : null} />
      )}
    </>
  );
}
