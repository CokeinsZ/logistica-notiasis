import { useMutation } from '@tanstack/react-query';

import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { diaSinAno, fechaYHora } from '@compartido/formato/fecha';
import { textoDeGrupo, type GrupoEstado } from '@modulos/pedidos';

import { anularGestion, borrarNota, useRecargarGestion, type Gestion, type GestionSeguimiento, type Nota, type Suceso } from './consultas';
import { textoDeMedio, textoDeResultado, tituloDeProceso } from './textos';

function TextoGestion({ g }: { g: Gestion }) {
  return (
    <>
      <strong>{textoDeResultado(g.resultado)}</strong>
      {g.motivo && ` (${g.motivo})`}
      {g.programada_para && ` para el ${diaSinAno(g.programada_para)}`}
      {g.esperando_anticipo && ' · esperando anticipo'} · {g.usuario}
      {g.nota && <div className="texto-nota">“{g.nota}”</div>}
    </>
  );
}

function TextoSeguimiento({ g }: { g: GestionSeguimiento }) {
  return (
    <>
      {tituloDeProceso(g.proceso)}: <strong>{textoDeResultado(g.resultado)}</strong>
      {g.programada_para && ` para el ${diaSinAno(g.programada_para)}`} · {g.usuario}
      {g.nota && <div className="texto-nota">“{g.nota}”</div>}
    </>
  );
}

function TextoNota({ n }: { n: Nota }) {
  return (
    <>
      <strong>Nota</strong> de {n.usuario}
      {n.estado && <span className="pequeno"> · el pedido estaba en {n.estado}</span>}
      {n.etiquetas.length > 0 && (
        <span className="insignias">
          {n.etiquetas.map((e) => (
            <span key={e.id} className="insignia">
              {e.nombre}
            </span>
          ))}
        </span>
      )}
      {n.texto && <div className="texto-nota">{n.texto}</div>}
    </>
  );
}

/** GES-11 · Lo que pasó con el pedido, de lo más nuevo a lo más viejo: gestiones, el seguimiento de sus novedades
 * y de oficina (GES-18, GES-19), notas, cambios de grupo que trajo Dropi (con a quién se atribuyó cada salida de
 * pendiente) y anticipos. Desde aquí se anula una gestión (GES-07) o se borra una nota (GES-10). */
export function LineaDeTiempo({
  sucesos,
  moneda,
  puedeAnular,
  puedeAnularSeguimiento,
  puedeBorrarNotas,
}: {
  sucesos: Suceso[];
  moneda: string;
  puedeAnular: (usuario: number) => boolean;
  puedeAnularSeguimiento: (usuario: number) => boolean;
  puedeBorrarNotas: boolean;
}) {
  const recargar = useRecargarGestion();
  const anular = useMutation({ mutationFn: anularGestion, onSuccess: recargar });
  const borrar = useMutation({ mutationFn: borrarNota, onSuccess: recargar });
  const error = anular.error ?? borrar.error;

  return (
    <>
      {error && (
        <p className="mensaje error" role="alert">
          {mensajeDeError(error)}
        </p>
      )}
      <ol className="linea-de-tiempo" aria-label="Línea de tiempo">
        {sucesos.map((s, i) => (
          <li key={`${s.tipo}-${s.gestion?.id ?? s.seguimiento?.id ?? s.nota?.id ?? s.anticipo?.id ?? i}-${s.en}`} className={`suceso ${s.tipo}`}>
            <div className="pequeno">{fechaYHora(s.en)}</div>
            {s.tipo === 'gestion' && s.gestion && (
              <div>
                📞 <TextoGestion g={s.gestion} />
                {puedeAnular(s.gestion.usuario_id) && (
                  <button
                    type="button"
                    className="enlace pequeno"
                    disabled={anular.isPending}
                    onClick={() => s.gestion && anular.mutate(s.gestion.id)}
                    aria-label={`Anular ${textoDeResultado(s.gestion.resultado)} de ${s.gestion.usuario}`}
                  >
                    Anular
                  </button>
                )}
              </div>
            )}
            {s.tipo === 'seguimiento' && s.seguimiento && (
              <div>
                🚚 <TextoSeguimiento g={s.seguimiento} />
                {puedeAnularSeguimiento(s.seguimiento.usuario_id) && (
                  <button
                    type="button"
                    className="enlace pequeno"
                    disabled={anular.isPending}
                    onClick={() => s.seguimiento && anular.mutate(s.seguimiento.id)}
                    aria-label={`Anular ${textoDeResultado(s.seguimiento.resultado)} de ${s.seguimiento.usuario}`}
                  >
                    Anular
                  </button>
                )}
              </div>
            )}
            {s.tipo === 'nota' && s.nota && (
              <div>
                📝 <TextoNota n={s.nota} />
                {puedeBorrarNotas && (
                  <button
                    type="button"
                    className="enlace pequeno"
                    disabled={borrar.isPending}
                    onClick={() => s.nota && borrar.mutate(s.nota.id)}
                    aria-label={`Borrar la nota de ${s.nota.usuario}`}
                  >
                    Borrar
                  </button>
                )}
              </div>
            )}
            {s.tipo === 'cambio' && s.cambio && (
              <div>
                🔄 Dropi: <strong>{s.cambio.estado}</strong>
                {' · '}
                {s.cambio.grupo_anterior ? `${textoDeGrupo(s.cambio.grupo_anterior as GrupoEstado)} → ` : 'Llegó en '}
                {textoDeGrupo(s.cambio.grupo as GrupoEstado)}
                {s.cambio.atribucion && (
                  <div className="atribucion">
                    {textoDeResultado(s.cambio.atribucion.resultado)} en Dropi ·{' '}
                    {s.cambio.atribucion.usuario
                      ? `atribuido a ${s.cambio.atribucion.usuario}`
                      : 'sin marcar (nadie lo marcó antes de que Dropi lo cambiara)'}
                  </div>
                )}
              </div>
            )}
            {(s.tipo === 'anticipo_registrado' || s.tipo === 'anticipo_anulado') && s.anticipo && (
              <div>
                💵 {s.tipo === 'anticipo_registrado' ? 'Anticipo' : 'Anticipo anulado'}
                {s.anticipo.monto != null && ` de ${dinero(s.anticipo.monto, moneda)}`} por {textoDeMedio(s.anticipo.medio)} ·{' '}
                {s.tipo === 'anticipo_registrado' ? s.anticipo.registrado_por : s.anticipo.anulado_por}
              </div>
            )}
          </li>
        ))}
      </ol>
    </>
  );
}
