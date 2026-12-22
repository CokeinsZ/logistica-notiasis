import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';

import { ambito, ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { Campo, CampoArea, Mensaje } from '@compartido/ui';

import {
  borrarMotivoDeNovedad,
  crearMotivoDeNovedad,
  editarMotivoDeNovedad,
  ordenarMotivosDeNovedad,
  useMotivosDeNovedad,
  useTextosSinMotivo,
  type MotivoDeNovedad,
} from './consultas';

/** Las palabras o frases, una por línea (una frase puede llevar comas: «Se visita, no se logra entrega»). */
const deLineas = (texto: string) =>
  texto
    .split('\n')
    .map((p) => p.trim())
    .filter(Boolean);

const novedadesDe = (n: number) => (n === 0 ? 'Ninguna novedad' : n === 1 ? 'En 1 novedad' : `En ${n} novedades`);

function FormularioDeMotivo({
  titulo,
  inicial,
  alGuardar,
  alCancelar,
  pendiente,
  error,
}: {
  titulo: string;
  inicial: { nombre: string; palabras: string[] };
  alGuardar: (nombre: string, palabras: string[]) => void;
  alCancelar?: () => void;
  pendiente: boolean;
  error: unknown;
}) {
  const [nombre, setNombre] = useState(inicial.nombre);
  const [palabras, setPalabras] = useState(inicial.palabras.join('\n'));
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    alGuardar(nombre.trim(), deLineas(palabras));
  };
  const errorApi = error instanceof ErrorApi ? error : null;
  return (
    <form className="tarjeta" aria-label={titulo} onSubmit={enviar}>
      <Campo etiqueta="Nombre del motivo" maxLength={60} value={nombre} onChange={(e) => setNombre(e.target.value)} error={errorApi?.campo('nombre')} />
      <CampoArea
        etiqueta="Palabras o frases que lo reconocen"
        rows={4}
        value={palabras}
        onChange={(e) => setPalabras(e.target.value)}
        error={errorApi?.campo('palabras')}
        ayuda="Una por línea. Basta con que el texto de la novedad la tenga, sin contar mayúsculas ni tildes («no contesta» reconoce «No contesta Cliente»)."
      />
      <div className="acciones">
        <button type="submit" className="boton primario" disabled={pendiente || nombre.trim().length < 2 || deLineas(palabras).length === 0}>
          Guardar
        </button>
        {alCancelar && (
          <button type="button" className="boton" onClick={alCancelar}>
            Cancelar
          </button>
        )}
      </div>
      {error != null && !errorApi?.campo('nombre') && !errorApi?.campo('palabras') && <Mensaje error={error} />}
    </form>
  );
}

function FilaDeMotivo({
  motivo,
  posicion,
  total,
  alMover,
  moviendo,
  alCambiar,
}: {
  motivo: MotivoDeNovedad;
  posicion: number;
  total: number;
  alMover: (desde: number, hacia: number) => void;
  moviendo: boolean;
  alCambiar: () => void;
}) {
  const [editando, setEditando] = useState(false);
  const editar = useMutation({
    mutationFn: ({ nombre, palabras }: { nombre: string; palabras: string[] }) => editarMotivoDeNovedad({ ...motivo, nombre, palabras }),
    onSuccess: () => {
      setEditando(false);
      alCambiar();
    },
  });
  const borrar = useMutation({ mutationFn: () => borrarMotivoDeNovedad(motivo.id), onSuccess: alCambiar });
  if (editando) {
    return (
      <li>
        <FormularioDeMotivo
          titulo={`Editar ${motivo.nombre}`}
          inicial={motivo}
          alGuardar={(nombre, palabras) => editar.mutate({ nombre, palabras })}
          alCancelar={() => setEditando(false)}
          pendiente={editar.isPending}
          error={editar.error}
        />
      </li>
    );
  }
  return (
    <li className="tarjeta" aria-label={motivo.nombre}>
      <div className="fila">
        <span className="nombre">
          {posicion + 1}. {motivo.nombre}
        </span>
        <span className="pequeno">{novedadesDe(motivo.novedades)}</span>
      </div>
      <p className="pequeno">{motivo.palabras.map((p) => `«${p}»`).join(' · ')}</p>
      <div className="acciones">
        <button type="button" className="boton" onClick={() => setEditando(true)}>
          Editar
        </button>
        <button type="button" className="boton" aria-label={`Subir ${motivo.nombre}`} disabled={moviendo || posicion === 0} onClick={() => alMover(posicion, posicion - 1)}>
          Subir
        </button>
        <button
          type="button"
          className="boton"
          aria-label={`Bajar ${motivo.nombre}`}
          disabled={moviendo || posicion === total - 1}
          onClick={() => alMover(posicion, posicion + 1)}
        >
          Bajar
        </button>
        <button type="button" className="boton peligro" disabled={borrar.isPending} onClick={() => borrar.mutate()}>
          Borrar
        </button>
      </div>
      {borrar.error != null && (
        <p className="mensaje error" role="alert">
          {mensajeDeError(borrar.error)}
        </p>
      )}
    </li>
  );
}

/** Los textos que ninguna regla reconoce y se repiten: se agregan a un motivo o se arma uno nuevo con ellos. */
function TextosSinMotivo({ motivos, alUsarEnNuevo, alCambiar }: { motivos: MotivoDeNovedad[]; alUsarEnNuevo: (texto: string) => void; alCambiar: () => void }) {
  const textos = useTextosSinMotivo();
  const [elegidos, setElegidos] = useState<Record<string, number>>({});
  const agregar = useMutation({
    mutationFn: ({ texto, motivo }: { texto: string; motivo: MotivoDeNovedad }) =>
      editarMotivoDeNovedad({ ...motivo, palabras: [...motivo.palabras, texto] }),
    onSuccess: alCambiar,
  });
  const lista = textos.data ?? [];
  return (
    <>
      <h3>Textos sin motivo</h3>
      <p className="pequeno">
        Lo que escribió la transportadora y ninguna regla reconoce, de lo que más se repite (dos o más veces). En el análisis salen como «Otros».
      </p>
      {textos.error != null && <Mensaje error={textos.error} />}
      {textos.data && lista.length === 0 && <p className="vacio">Ninguno: todas las novedades que se repiten tienen motivo.</p>}
      <ul className="lista" aria-label="Textos sin motivo">
        {lista.map((t) => {
          const elegido = motivos.find((m) => m.id === elegidos[t.texto]) ?? motivos[0];
          return (
            <li key={t.texto} className="tarjeta" aria-label={t.texto}>
              <div className="fila">
                <span className="nombre">«{t.texto}»</span>
                <span className="pequeno">{novedadesDe(t.novedades)}</span>
              </div>
              <div className="acciones">
                {motivos.length > 0 && (
                  <>
                    <select
                      aria-label={`Motivo para «${t.texto}»`}
                      value={elegido?.id ?? ''}
                      onChange={(e) => setElegidos((x) => ({ ...x, [t.texto]: Number(e.target.value) }))}
                    >
                      {motivos.map((m) => (
                        <option key={m.id} value={m.id}>
                          {m.nombre}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      className="boton"
                      disabled={agregar.isPending || !elegido}
                      onClick={() => elegido && agregar.mutate({ texto: t.texto, motivo: elegido })}
                    >
                      Agregar a ese motivo
                    </button>
                  </>
                )}
                <button type="button" className="boton" onClick={() => alUsarEnNuevo(t.texto)}>
                  Usar en un motivo nuevo
                </button>
              </div>
            </li>
          );
        })}
      </ul>
      {agregar.error != null && <Mensaje error={agregar.error} />}
    </>
  );
}

/** NOV-01 · Los motivos de novedad y sus reglas (solo administradores, en «Motivos»): el análisis de novedades agrupa lo
 * que reporta la transportadora con el primer motivo, en este orden, que tenga alguna de sus palabras en el texto.
 * Cada cambio vuelve a clasificar todas las novedades. */
export function MotivosDeNovedad() {
  const motivos = useMotivosDeNovedad();
  const consultas = useQueryClient();
  const [nuevo, setNuevo] = useState<{ clave: number; palabras: string[] } | null>(null);
  const lista = motivos.data ?? [];
  // Cada cambio vuelve a clasificar: cambian las novedades de cada motivo y los textos sin motivo.
  const recargar = () => {
    void motivos.refetch();
    void consultas.invalidateQueries({ queryKey: ['pedidos', ambito(), 'textos-sin-motivo'] });
  };
  const crear = useMutation({
    mutationFn: ({ nombre, palabras }: { nombre: string; palabras: string[] }) => crearMotivoDeNovedad(nombre, palabras),
    onSuccess: () => {
      setNuevo(null);
      recargar();
    },
  });
  const ordenar = useMutation({ mutationFn: ordenarMotivosDeNovedad, onSuccess: recargar, onError: recargar });
  const mover = (desde: number, hacia: number) => {
    const ids = lista.map((m) => m.id);
    const [id] = ids.splice(desde, 1);
    ids.splice(hacia, 0, id);
    ordenar.mutate(ids);
  };
  const usarEnNuevo = (texto: string) => {
    crear.reset();
    setNuevo({ clave: Date.now(), palabras: [texto] });
  };

  return (
    <section aria-labelledby="titulo-motivos-de-novedad">
      <h2 id="titulo-motivos-de-novedad">Motivos de novedad</h2>
      <p className="pequeno">
        El análisis de novedades agrupa lo que reporta la transportadora («No contesta Cliente», «DIRECCIÓN ERRADA»…) con estos motivos: vale el primero,
        en este orden, que tenga alguna de sus palabras en el texto. Cada cambio vuelve a clasificar todas las novedades.
      </p>
      {nuevo ? (
        <FormularioDeMotivo
          key={nuevo.clave}
          titulo="Nuevo motivo de novedad"
          inicial={{ nombre: '', palabras: nuevo.palabras }}
          alGuardar={(nombre, palabras) => crear.mutate({ nombre, palabras })}
          alCancelar={() => setNuevo(null)}
          pendiente={crear.isPending}
          error={crear.error}
        />
      ) : (
        <div className="acciones">
          <button type="button" className="boton primario" onClick={() => usarEnNuevo('')}>
            Agregar motivo de novedad
          </button>
        </div>
      )}
      {motivos.isPending && <p className="cargando">Cargando…</p>}
      {motivos.error != null && <Mensaje error={motivos.error} />}
      {motivos.data && lista.length === 0 && <p className="vacio">Sin motivos: todas las novedades salen como «Otros» en el análisis.</p>}
      <ol className="lista" aria-label="Motivos de novedad">
        {lista.map((m, i) => (
          <FilaDeMotivo key={`${m.id}-${m.version}`} motivo={m} posicion={i} total={lista.length} alMover={mover} moviendo={ordenar.isPending} alCambiar={recargar} />
        ))}
      </ol>
      {ordenar.error != null && <Mensaje error={ordenar.error} />}
      <TextosSinMotivo motivos={lista} alUsarEnNuevo={usarEnNuevo} alCambiar={recargar} />
    </section>
  );
}
