import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { mensajeDeError } from '@compartido/api/cliente';
import { nombreDelPais } from '@compartido/formato/pais';
import { Desplazable, Dialogo, Mensaje } from '@compartido/ui';
import { useTienda } from '@modulos/cascaron';

import { guardarCartera, quitarReparto, repartir, useReparto, type PersonaEnReparto, type Reparto } from './consultas';

const RECARGAR = ['reparto', 'mi-dia', 'gestion'];

const plural = (n: number, uno: string, varios: string) => `${n} ${n === 1 ? uno : varios}`;

const tieneCartera = (p: PersonaEnReparto) => p.cartera.paises.length > 0 || p.cartera.cuentas.length > 0;

/** Lo que atiende una persona, en palabras. */
function textoDeCartera(persona: PersonaEnReparto, reparto: Reparto): string {
  const { paises, cuentas } = persona.cartera;
  if (!tieneCartera(persona)) return reparto.personas.some(tieneCartera) ? 'Lo que nadie tiene a cargo' : 'Todas las cuentas';
  const nombres = [
    ...paises.map((p) => `todo ${nombreDelPais(p)}`),
    ...cuentas.map((id) => reparto.cuentas.find((c) => c.id === id)?.nombre ?? `Cuenta ${id}`),
  ];
  return nombres.join(', ');
}

/** Elegir los países enteros (también las cuentas que se conecten después) o las cuentas sueltas de una persona. */
function EditorDeCartera({ persona, reparto, alCerrar }: { persona: PersonaEnReparto; reparto: Reparto; alCerrar: () => void }) {
  const [paises, setPaises] = useState(() => new Set(persona.cartera.paises));
  const [cuentas, setCuentas] = useState(() => new Set(persona.cartera.cuentas));
  // La versión de cuando se abrió: si otro administrador cambia una cartera mientras tanto, guardar da 409.
  const [version] = useState(reparto.version);
  const guardado = useCambio(
    (cartera: { paises: string[]; cuentas: number[] }) => guardarCartera(persona.id, { ...cartera, version }),
    RECARGAR,
  );
  const alternar = <T,>(conjunto: Set<T>, valor: T) => {
    const nuevo = new Set(conjunto);
    if (!nuevo.delete(valor)) nuevo.add(valor);
    return nuevo;
  };
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    guardado.mutate({ paises: [...paises], cuentas: [...cuentas] }, { onSuccess: alCerrar });
  };

  return (
    <Dialogo titulo={`Cuentas de ${persona.nombre}`} alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label={`Cuentas de ${persona.nombre}`}>
        <p className="pequeno">
          Marca un país para que atienda todas sus cuentas (también las que se conecten después), o solo algunas cuentas.
          Sin nada marcado, atiende las cuentas que nadie tiene a cargo.
        </p>
        {reparto.paises.map((pais) => (
          <fieldset key={pais} className="lista-de-transportadoras">
            <legend>{nombreDelPais(pais)}</legend>
            <label className="casilla">
              <input type="checkbox" checked={paises.has(pais)} onChange={() => setPaises((p) => alternar(p, pais))} />
              Todo {nombreDelPais(pais)}
            </label>
            {reparto.cuentas
              .filter((c) => c.pais === pais)
              .map((c) => (
                <label key={c.id} className="casilla">
                  <input
                    type="checkbox"
                    checked={paises.has(pais) || cuentas.has(c.id)}
                    disabled={paises.has(pais)}
                    onChange={() => setCuentas((x) => alternar(x, c.id))}
                  />
                  {c.nombre}
                </label>
              ))}
          </fieldset>
        ))}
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

/**
 * Fase 8 · Quién trabaja cada pedido. Las cuentas de la empresa con quién las atiende; cada persona que confirma
 * con su cartera (países o cuentas) y su carga; «Repartir» (GES-16) da los pendientes libres de la ruta a quienes
 * confirman (cada cliente vuelve a quien lo gestionó la última vez) y «Quitar el reparto» los devuelve. Solo
 * administradores. Es un reparto del trabajo: la búsqueda de pedidos no depende de las carteras. Con una tienda
 * elegida arriba, los pendientes, la carga, «Repartir» y «Quitar el reparto» son solo de esa tienda; las carteras
 * se siguen eligiendo entre todas las cuentas.
 */
export function PaginaReparto() {
  const reparto = useReparto();
  const { tienda } = useTienda();
  const [editando, setEditando] = useState<number | null>(null);
  const repartido = useCambio(repartir, RECARGAR);
  const quitado = useCambio(quitarReparto, RECARGAR);

  if (reparto.isPending) return <p className="cargando">Cargando…</p>;
  if (reparto.error && !reparto.data)
    return (
      <div className="aviso" role="alert">
        {mensajeDeError(reparto.error)}
      </div>
    );
  const r = reparto.data;
  if (!r) return null;
  const nombre = (id: number) => r.personas.find((p) => p.id === id)?.nombre ?? `Persona ${id}`;
  const persona = r.personas.find((p) => p.id === editando);
  const porRepartir = r.libres - r.sin_quien;
  // Con una tienda elegida, las otras cuentas no tienen pendientes aquí: no se listan.
  const cuentas = tienda ? r.cuentas.filter((c) => c.id === tienda.id) : r.cuentas;

  return (
    <section aria-labelledby="titulo-reparto" className="reparto">
      <h2 id="titulo-reparto">Reparto</h2>
      <p className="pequeno">
        Elige qué cuentas o países atiende cada persona: en su Mi día ve solo esos pedidos. Las cuentas que nadie tiene a
        cargo las atienden quienes no tienen ninguna. La búsqueda de pedidos no depende de las carteras.
      </p>
      {tienda && (
        <p className="pequeno">
          Con la tienda <strong>{tienda.nombre}</strong> elegida arriba, los pendientes y «Repartir» son solo de esa
          tienda.
        </p>
      )}

      <section aria-labelledby="titulo-repartir" className="tarjeta">
        <h3 id="titulo-repartir">Repartir los pendientes</h3>
        <p>
          {r.libres === 0
            ? 'Todos los pendientes de la ruta ya tienen a alguien.'
            : `${plural(r.libres, 'pendiente sin nadie', 'pendientes sin nadie')}${r.sin_quien ? ` (${r.sin_quien} de cuentas que nadie atiende)` : ''}.`}{' '}
          {r.repartidos > 0 && `${plural(r.repartidos, 'repartido', 'repartidos')}.`}
        </p>
        <p className="pequeno">
          Cada cliente vuelve a quien lo gestionó la última vez, si atiende su cuenta; los demás van a quien menos tiene.
          Lo que alguien está gestionando no se toca.
        </p>
        <div className="acciones">
          <button
            type="button"
            className="boton primario"
            disabled={porRepartir <= 0 || r.personas.length === 0 || repartido.isPending}
            onClick={() => {
              quitado.reset();
              repartido.mutate(undefined);
            }}
          >
            Repartir {porRepartir > 0 ? plural(porRepartir, 'pendiente', 'pendientes') : ''}
          </button>
          <button
            type="button"
            className="boton"
            disabled={r.repartidos === 0 || quitado.isPending}
            onClick={() => {
              repartido.reset();
              quitado.mutate(undefined);
            }}
          >
            Quitar el reparto
          </button>
        </div>
        <Mensaje
          error={repartido.error ?? quitado.error}
          exito={
            repartido.data
              ? `Repartidos: ${repartido.data.repartidos}.${repartido.data.sin_quien ? ` ${repartido.data.sin_quien} quedaron sin nadie: sus cuentas no las atiende nadie.` : ''}`
              : quitado.data
                ? `Se quitó el reparto de ${plural(quitado.data.quitados, 'pedido', 'pedidos')}.`
                : null
          }
        />
      </section>

      <section aria-labelledby="titulo-personas">
        <h3 id="titulo-personas">Quienes confirman</h3>
        {r.personas.length === 0 ? (
          <p className="vacio">Nadie confirma todavía: invita a tu equipo en Equipo con el perfil Confirmador.</p>
        ) : (
          <ul className="lista">
            {r.personas.map((p) => (
              <li key={p.id} className="tarjeta" aria-label={p.nombre}>
                <div className="fila">
                  <span className="nombre">{p.nombre}</span>
                  <button type="button" className="boton" onClick={() => setEditando(p.id)}>
                    Cambiar sus cuentas
                  </button>
                </div>
                <div>Atiende: {textoDeCartera(p, r)}</div>
                <div className="pequeno">
                  {plural(p.en_su_dia, 'pendiente', 'pendientes')} en su Mi día
                  {p.asignados > 0 && ` · ${plural(p.asignados, 'asignado', 'asignados')}`}
                  {p.tomados > 0 && ` · gestionando ${p.tomados}`}
                  {p.atiende.length === 0 && ' · no atiende ninguna cuenta'}
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section aria-labelledby="titulo-cuentas">
        <h3 id="titulo-cuentas">Cuentas</h3>
        {cuentas.length === 0 ? (
          <p className="vacio">La empresa no tiene cuentas de Dropi conectadas.</p>
        ) : (
          <Desplazable etiqueta="Cuentas" clase="tarjeta">
            <table className="tabla">
              <caption className="oculto">Cuentas y quién las atiende</caption>
              <thead>
                <tr>
                  <th scope="col">Cuenta</th>
                  <th scope="col">País</th>
                  <th scope="col" className="numero">
                    Pendientes
                  </th>
                  <th scope="col">La atienden</th>
                </tr>
              </thead>
              <tbody>
                {cuentas.map((c) => (
                  <tr key={c.id}>
                    <th scope="row">{c.nombre}</th>
                    <td>{nombreDelPais(c.pais)}</td>
                    <td className="numero">{c.pendientes}</td>
                    <td>
                      {c.sin_quien ? (
                        <span className="texto-mal">⚠ Nadie: sus pedidos no salen en ningún Mi día</span>
                      ) : c.la_tienen.length > 0 ? (
                        c.la_tienen.map(nombre).join(', ')
                      ) : r.personas.some(tieneCartera) ? (
                        'Quienes no tienen cuentas a cargo'
                      ) : (
                        'Todas'
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Desplazable>
        )}
      </section>

      {persona && <EditorDeCartera persona={persona} reparto={r} alCerrar={() => setEditando(null)} />}
    </section>
  );
}
