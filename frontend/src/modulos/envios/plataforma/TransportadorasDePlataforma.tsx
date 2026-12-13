import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { Campo, Dialogo, Mensaje } from '@compartido/ui';

import type { Transportadora } from '../consultas';
import { guardarTransportadora, useCatalogoDeTransportadoras } from './consultas';

/** Los otros nombres escritos separados por coma. */
const separar = (texto: string) =>
  texto
    .split(',')
    .map((alias) => alias.trim())
    .filter(Boolean);

function FormularioTransportadora({ transportadora, alCerrar }: { transportadora: Transportadora | null; alCerrar: () => void }) {
  const [pais, setPais] = useState(transportadora?.pais ?? 'CO');
  const [nombre, setNombre] = useState(transportadora?.nombre ?? '');
  const [url, setUrl] = useState(transportadora?.url_rastreo ?? '');
  const [alias, setAlias] = useState(transportadora?.alias.join(', ') ?? '');
  const [activa, setActiva] = useState(transportadora?.activa ?? true);
  const guardado = useCambio(guardarTransportadora, ['plataforma', 'envios']);
  const de = (campo: string) => (guardado.error instanceof ErrorApi ? guardado.error.campo(campo) : undefined);
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    const datos = { nombre, url_rastreo: url || null, activa, alias: separar(alias) };
    guardado.mutate({ id: transportadora?.id ?? null, pais, datos }, { onSuccess: alCerrar });
  };
  return (
    <Dialogo titulo={transportadora ? `Editar ${transportadora.nombre}` : 'Agregar transportadora'} alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Transportadora">
        {!transportadora && (
          <Campo etiqueta="País" ayuda="Código de dos letras: CO, GT, EC…" value={pais} required maxLength={2}
            onChange={(e) => setPais(e.target.value.toUpperCase())} error={de('pais')} />
        )}
        <Campo etiqueta="Nombre" value={nombre} required maxLength={60} onChange={(e) => setNombre(e.target.value)} error={de('nombre')} />
        <Campo etiqueta="Enlace de rastreo (opcional)" ayuda="Con {guia} donde va el número de guía." type="url" value={url}
          onChange={(e) => setUrl(e.target.value)} error={de('url_rastreo')} />
        <Campo etiqueta="Otros nombres (opcional)" ayuda="Como llega de Dropi, separados por coma (ej: inter rapidisimo)." value={alias}
          onChange={(e) => setAlias(e.target.value)} error={de('alias')} />
        <label className="casilla">
          <input type="checkbox" checked={activa} onChange={(e) => setActiva(e.target.checked)} />
          Activa (las empresas la pueden elegir)
        </label>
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

/** ENV-05 · Catálogo de transportadoras de cada país: el mismo para todas las empresas. */
export function TransportadorasDePlataforma() {
  const catalogo = useCatalogoDeTransportadoras();
  const [editando, setEditando] = useState<Transportadora | 'nueva' | null>(null);
  const lista = catalogo.data ?? [];
  const paises = [...new Set(lista.map((t) => t.pais))];
  return (
    <section aria-labelledby="titulo-catalogo-transportadoras">
      <div className="encabezado-seccion">
        <h2 id="titulo-catalogo-transportadoras">Transportadoras</h2>
        <button type="button" className="boton primario" onClick={() => setEditando('nueva')}>
          Agregar transportadora
        </button>
      </div>
      <p className="pequeno">Son las mismas para todas las empresas de cada país. Los otros nombres son como llegan de Dropi.</p>
      {catalogo.isPending && <p className="cargando">Cargando…</p>}
      {catalogo.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(catalogo.error)}
        </div>
      )}
      {paises.map((pais) => (
        <ul key={pais} className="lista" aria-label={`Transportadoras de ${pais}`}>
          {lista
            .filter((t) => t.pais === pais)
            .map((t) => (
              <li key={t.id} className="tarjeta" aria-label={t.nombre}>
                <div className="fila">
                  <span className="nombre">
                    {t.nombre} <span className="pequeno">{t.pais}</span>
                  </span>
                  <span className={`insignia ${t.activa ? 'bien' : ''}`}>{t.activa ? 'Activa' : 'Desactivada'}</span>
                </div>
                {t.alias.length > 0 && <div className="pequeno">Otros nombres: {t.alias.join(', ')}</div>}
                {t.url_rastreo && <div className="pequeno partir">Rastreo: {t.url_rastreo}</div>}
                <div className="acciones">
                  <button type="button" className="boton" onClick={() => setEditando(t)}>
                    Editar
                  </button>
                </div>
              </li>
            ))}
        </ul>
      ))}
      {editando && <FormularioTransportadora transportadora={editando === 'nueva' ? null : editando} alCerrar={() => setEditando(null)} />}
    </section>
  );
}
