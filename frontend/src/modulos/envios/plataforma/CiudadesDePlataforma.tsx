import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { Campo, Dialogo, Mensaje } from '@compartido/ui';

import { useMunicipios, type Municipio } from '../consultas';
import { borrarAliasDeCiudad, guardarAliasDeCiudad, useAliasDeCiudades, useCiudadesSinReconocer, type AliasMunicipio } from './consultas';

type Escrita = { departamento: string; ciudad: string };

/** Un nombre de ciudad (con su departamento, si lo trae) apunta a un municipio. */
function AsignarMunicipio({ inicial, alCerrar, alGuardar }: { inicial: Escrita; alCerrar: () => void; alGuardar: (reconocidas: number) => void }) {
  const [escrita, setEscrita] = useState(inicial);
  const [buscar, setBuscar] = useState(inicial.ciudad);
  const [elegido, setElegido] = useState<Municipio | null>(null);
  const municipios = useMunicipios(buscar);
  const guardado = useCambio(guardarAliasDeCiudad, ['plataforma', 'envios']);
  const de = (campo: string) => (guardado.error instanceof ErrorApi ? guardado.error.campo(campo) : undefined);
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    if (!elegido) return;
    guardado.mutate({ ...escrita, municipio_id: elegido.id }, { onSuccess: (r) => alGuardar(r.reconocidas) });
  };
  return (
    <Dialogo titulo="Asignar municipio" alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Asignar municipio">
        <Campo etiqueta="Ciudad como llega" value={escrita.ciudad} required maxLength={80}
          onChange={(e) => setEscrita({ ...escrita, ciudad: e.target.value })} error={de('ciudad')} />
        <Campo etiqueta="Departamento como llega (opcional)" ayuda="Vacío: vale en cualquier departamento." value={escrita.departamento}
          maxLength={60} onChange={(e) => setEscrita({ ...escrita, departamento: e.target.value })} error={de('departamento')} />
        <Campo etiqueta="Buscar el municipio" type="search" value={buscar} autoComplete="off" onChange={(e) => setBuscar(e.target.value)}
          error={de('municipio_id')} />
        <fieldset className="permisos" aria-label="Municipios encontrados">
          {(municipios.data ?? []).map((m) => (
            <label key={m.id}>
              <input type="radio" name="municipio" checked={elegido?.id === m.id} onChange={() => setElegido(m)} />
              {m.nombre}, {m.departamento} ({m.codigo})
            </label>
          ))}
          {municipios.data?.length === 0 && <span className="pequeno">Ningún municipio coincide.</span>}
        </fieldset>
        <div className="acciones">
          <button type="submit" className="boton primario" disabled={guardado.isPending || !elegido}>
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

/** ENV-06 · Ciudades que no se reconocieron y los otros nombres de los municipios (Colombia). */
export function CiudadesDePlataforma() {
  const sinReconocer = useCiudadesSinReconocer();
  const alias = useAliasDeCiudades();
  const borrado = useCambio(borrarAliasDeCiudad, ['plataforma']);
  const [asignando, setAsignando] = useState<Escrita | null>(null);
  const [exito, setExito] = useState<string | null>(null);
  const quitar = (a: AliasMunicipio) => {
    if (window.confirm(`¿Quitar «${a.ciudad}»? Lo que ya se reconoció con este nombre no cambia.`)) borrado.mutate(a);
  };
  const error = sinReconocer.error ?? alias.error;
  return (
    <>
      <section aria-labelledby="titulo-sin-reconocer">
        <div className="encabezado-seccion">
          <h2 id="titulo-sin-reconocer">Ciudades sin reconocer</h2>
          <button type="button" className="boton" onClick={() => setAsignando({ departamento: '', ciudad: '' })}>
            Agregar otro nombre
          </button>
        </div>
        <p className="pequeno">
          Escritas en recomendaciones u oficinas de las empresas y que no son ningún municipio de Colombia. Al asignarles su
          municipio, se reconocen en todas las empresas.
        </p>
        {error && (
          <div className="aviso" role="alert">
            {mensajeDeError(error)}
          </div>
        )}
        <Mensaje exito={exito} />
        {sinReconocer.data?.length === 0 && <p className="vacio">Todas las ciudades están reconocidas.</p>}
        <ul className="lista" aria-label="Ciudades sin reconocer">
          {(sinReconocer.data ?? []).map((c) => (
            <li key={`${c.departamento}|${c.ciudad}`} className="tarjeta" aria-label={c.ejemplo}>
              <div className="fila">
                <span className="nombre">{c.ejemplo}</span>
                {c.departamento && <span className="pequeno">{c.departamento}</span>}
              </div>
              <div className="pequeno">
                {c.recomendaciones} recomendación(es) · {c.oficinas} oficina(s) · en {c.empresas} empresa(s)
              </div>
              <div className="acciones">
                <button type="button" className="boton" onClick={() => setAsignando({ departamento: c.departamento, ciudad: c.ejemplo })}>
                  Asignar municipio
                </button>
              </div>
            </li>
          ))}
        </ul>
      </section>

      <section aria-labelledby="titulo-alias-ciudades">
        <h2 id="titulo-alias-ciudades">Otros nombres de ciudades</h2>
        <ul className="lista" aria-label="Otros nombres de ciudades">
          {(alias.data ?? []).map((a) => (
            <li key={`${a.departamento}|${a.ciudad}`} className="tarjeta" aria-label={a.ciudad}>
              <div className="fila">
                <span>
                  <span className="nombre">{a.ciudad}</span> {a.departamento && <span className="pequeno">({a.departamento})</span>}
                </span>
                <span>
                  {a.municipio.nombre}, {a.municipio.departamento} <span className="pequeno">{a.municipio.codigo}</span>
                </span>
              </div>
              <div className="acciones">
                <button type="button" className="boton peligro" onClick={() => quitar(a)} disabled={borrado.isPending}>
                  Quitar
                </button>
              </div>
            </li>
          ))}
        </ul>
        <Mensaje error={borrado.error} />
      </section>

      {asignando && (
        <AsignarMunicipio
          inicial={asignando}
          alCerrar={() => setAsignando(null)}
          alGuardar={(reconocidas) => {
            setAsignando(null);
            setExito(`Listo. Se reconocieron ${reconocidas} recomendación(es) y oficina(s).`);
          }}
        />
      )}
    </>
  );
}
