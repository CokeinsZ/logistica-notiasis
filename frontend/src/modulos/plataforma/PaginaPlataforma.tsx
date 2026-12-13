import { useQuery } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';
import { useSearchParams } from 'react-router';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, api, datos } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';
import { fechaYHora } from '@compartido/formato/fecha';
import { Campo, CopiarEnlace, Mensaje } from '@compartido/ui';
import { CiudadesDePlataforma, TransportadorasDePlataforma } from '@modulos/envios';
import { direccion } from '@modulos/equipo/consultas';

import { OperacionDePlataforma } from './Operacion';

type Accion = components['schemas']['AccionEmpresa'];
type EmpresaPlataforma = components['schemas']['EmpresaPlataformaRespuesta'];

/** «Suspendida» en la base es «Inhabilitada» para las personas (p. ej. por falta de pago). */
const ESTADOS: Record<string, { texto: string; clase: string }> = {
  pendiente: { texto: 'Pendiente', clase: 'alerta' },
  activa: { texto: 'Activa', clase: 'bien' },
  suspendida: { texto: 'Inhabilitada', clase: 'mal' },
  cerrada: { texto: 'Cerrada', clase: '' },
};

const cambiarEstado = async ({ id, accion, motivo }: { id: number; accion: Accion; motivo?: string }) =>
  datos(await api.PATCH('/api/v1/plataforma/empresas/{id}', { params: { path: { id } }, body: { accion, motivo: motivo ?? null } }));

type NuevaEmpresa = { nombre: string; nit: string; usuario: string; nombrePropietario: string; conEjemplos: boolean };
const EMPRESA_EN_BLANCO: NuevaEmpresa = { nombre: '', nit: '', usuario: '', nombrePropietario: '', conEjemplos: true };
const crearEmpresa = async (n: NuevaEmpresa) =>
  datos(
    await api.POST('/api/v1/plataforma/empresas', {
      body: {
        nombre: n.nombre,
        nit: n.nit || null,
        propietario: { usuario: n.usuario, nombre: n.nombrePropietario || null },
        con_ejemplos: n.conEjemplos,
      },
    }),
  ) as { empresa_id: number; enlace: { codigo: string } | null };

const sinTildes = (texto: string) => texto.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase();

/** Una empresa con sus acciones. Inhabilitar pide el motivo en la misma tarjeta. */
type Cambiar = (accion: Accion, motivo?: string, listo?: () => void) => void;

function TarjetaEmpresa({ empresa: e, cambiar, ocupado }: { empresa: EmpresaPlataforma; cambiar: Cambiar; ocupado: boolean }) {
  const [motivo, setMotivo] = useState<string | null>(null);
  const estado = ESTADOS[e.estado] ?? { texto: e.estado, clase: '' };
  const inhabilitar = (evento: SubmitEvent) => {
    evento.preventDefault();
    if (motivo) cambiar('suspender', motivo, () => setMotivo(null));
  };
  return (
    <li className="tarjeta" aria-label={e.nombre}>
      <div className="fila">
        <span>
          <span className="nombre">{e.nombre}</span> {e.nit && <span className="pequeno">NIT {e.nit}</span>}
        </span>
        <span className={`insignia ${estado.clase}`}>{estado.texto}</span>
      </div>
      <div className="pequeno">
        {e.miembros_activos} activo(s) · {e.miembros_pendientes} pendiente(s) · desde {fechaYHora(e.creado_en)}
        {e.estado === 'suspendida' && e.motivo_suspension && ` · Motivo: ${e.motivo_suspension}`}
      </div>
      {motivo !== null ? (
        <form className="acciones" onSubmit={inhabilitar} aria-label={`Inhabilitar ${e.nombre}`}>
          <Campo etiqueta="Motivo" ayuda="Nadie de la empresa podrá entrar hasta que la habilites. Los datos se conservan."
            value={motivo} onChange={(ev) => setMotivo(ev.target.value)} required minLength={3} maxLength={500} />
          <button type="submit" className="boton peligro" disabled={ocupado || motivo.trim().length < 3}>
            Inhabilitar
          </button>
          <button type="button" className="boton" onClick={() => setMotivo(null)}>
            Cancelar
          </button>
        </form>
      ) : (
        <div className="acciones">
          {e.estado === 'activa' && (
            <button type="button" className="boton peligro" onClick={() => setMotivo('Falta de pago')}>
              Inhabilitar
            </button>
          )}
          {e.estado === 'suspendida' && (
            <button type="button" className="boton primario" onClick={() => cambiar('reactivar')}>
              Habilitar
            </button>
          )}
          {e.estado !== 'cerrada' && (
            <button
              type="button"
              className="boton"
              onClick={() => {
                if (window.confirm(`¿Cerrar ${e.nombre} para siempre? Nadie podrá entrar y no se puede volver a habilitar. Los datos se conservan.`)) {
                  cambiar('cerrar');
                }
              }}
            >
              Cerrar
            </button>
          )}
        </div>
      )}
    </li>
  );
}

/** EMP-01, EMP-03 y EMP-04 · Superadministración: solo aquí se crean empresas; se ven con su uso y se
 * inhabilitan (p. ej. por falta de pago) o se habilitan. */
function EmpresasDePlataforma() {
  const empresas = useQuery({ queryKey: ['plataforma', 'empresas'], queryFn: async () => datos(await api.GET('/api/v1/plataforma/empresas')) });
  const cambio = useCambio(cambiarEstado, ['plataforma']);
  const creacion = useCambio(crearEmpresa, ['plataforma']);
  const [buscar, setBuscar] = useState('');
  const [nueva, setNueva] = useState<NuevaEmpresa>(EMPRESA_EN_BLANCO);
  const [enlace, setEnlace] = useState<string | null>(null);
  const de = (campo: string) => (creacion.error instanceof ErrorApi ? creacion.error.campo(campo) : undefined);
  const crear = (evento: SubmitEvent) => {
    evento.preventDefault();
    creacion.mutate(nueva, {
      onSuccess: (creada) => {
        setEnlace(creada.enlace ? direccion('/acceso/enlace', creada.enlace.codigo) : null);
        setNueva(EMPRESA_EN_BLANCO);
      },
    });
  };
  const todas = empresas.data ?? [];
  const filtro = sinTildes(buscar.trim());
  const visibles = filtro ? todas.filter((e) => sinTildes(`${e.nombre} ${e.nit ?? ''}`).includes(filtro)) : todas;
  const cuantas = (estado: string) => todas.filter((e) => e.estado === estado).length;
  return (
    <section aria-labelledby="titulo-plataforma">
      <h2 id="titulo-plataforma">Empresas de la plataforma</h2>
      <p className="pequeno" aria-live="polite">
        {cuantas('activa')} activa(s) · {cuantas('suspendida')} inhabilitada(s) · {cuantas('cerrada')} cerrada(s)
      </p>
      <Campo etiqueta="Buscar empresa" type="search" placeholder="Nombre o NIT" value={buscar} onChange={(e) => setBuscar(e.target.value)} />
      <ul className="lista" aria-label="Empresas de la plataforma">
        {visibles.map((e) => (
          <TarjetaEmpresa
            key={e.id}
            empresa={e}
            ocupado={cambio.isPending}
            cambiar={(accion, motivo, listo) => cambio.mutate({ id: e.id, accion, motivo }, { onSuccess: listo })}
          />
        ))}
      </ul>
      {filtro && visibles.length === 0 && <p className="vacio">Ninguna empresa coincide con «{buscar.trim()}».</p>}
      <Mensaje error={cambio.error} />

      <form className="tarjeta" onSubmit={crear} aria-labelledby="titulo-crear-empresa">
        <h3 id="titulo-crear-empresa">Registrar una empresa</h3>
        <p className="pequeno">Solo la superadministración registra empresas. Quedan activas de una vez.</p>
        <Campo etiqueta="Nombre de la empresa" value={nueva.nombre} onChange={(e) => setNueva({ ...nueva, nombre: e.target.value })} error={de('nombre')} />
        <Campo etiqueta="NIT (opcional)" value={nueva.nit} onChange={(e) => setNueva({ ...nueva, nit: e.target.value })} error={de('nit')} />
        <Campo etiqueta="Usuario del propietario" ayuda="Si ya tiene cuenta, solo su usuario." value={nueva.usuario}
          onChange={(e) => setNueva({ ...nueva, usuario: e.target.value })} error={de('propietario') ?? de('usuario')} />
        <Campo etiqueta="Nombre del propietario (si es una cuenta nueva)" value={nueva.nombrePropietario}
          onChange={(e) => setNueva({ ...nueva, nombrePropietario: e.target.value })} />
        <label className="casilla">
          <input type="checkbox" checked={nueva.conEjemplos} onChange={(e) => setNueva({ ...nueva, conEjemplos: e.target.checked })} />
          Llenar las transportadoras de ejemplo
        </label>
        <p className="pequeno">
          Transportadoras, transportadora por ciudad y oficinas de Colombia, como las usaba la primera tienda. La empresa
          las cambia o las borra cuando quiera. Sin ellas, empieza eligiendo sus transportadoras en «Transportadoras y
          oficinas».
        </p>
        <button type="submit" className="boton primario" disabled={creacion.isPending || !nueva.nombre || !nueva.usuario}>
          Registrar empresa
        </button>
        {enlace && (
          <div className="pequeno" role="status">
            Empresa registrada. Envía al propietario este enlace para que defina su contraseña (vale 72 h):
            <CopiarEnlace etiqueta="Enlace de activación del propietario" enlace={enlace} />
          </div>
        )}
        <Mensaje error={creacion.error} exito={creacion.isSuccess && !enlace ? 'Empresa registrada.' : null} />
      </form>
    </section>
  );
}

type Seccion = 'empresas' | 'operacion' | 'transportadoras' | 'ciudades';

const SECCIONES: [Seccion, string][] = [
  ['empresas', 'Empresas'],
  ['operacion', 'Operación'],
  ['transportadoras', 'Transportadoras'],
  ['ciudades', 'Ciudades'],
];

/** Superadministración: las empresas, la operación (OPS-03) y los catálogos de envíos que comparten (ENV-05,
 * ENV-06). La sección va en la dirección (`?seccion=operacion`): los avisos de operación llevan ahí. */
export function PaginaPlataforma() {
  const [parametros, setParametros] = useSearchParams();
  const seccion = SECCIONES.find(([clave]) => clave === parametros.get('seccion'))?.[0] ?? 'empresas';
  const setSeccion = (nueva: Seccion) => setParametros(nueva === 'empresas' ? {} : { seccion: nueva }, { replace: true });
  return (
    <>
      <div className="chips" role="group" aria-label="Secciones de la plataforma">
        {SECCIONES.map(([clave, nombre]) => (
          <button key={clave} type="button" className="chip" aria-pressed={seccion === clave} onClick={() => setSeccion(clave)}>
            {nombre}
          </button>
        ))}
      </div>
      {seccion === 'empresas' && <EmpresasDePlataforma />}
      {seccion === 'operacion' && <OperacionDePlataforma />}
      {seccion === 'transportadoras' && <TransportadorasDePlataforma />}
      {seccion === 'ciudades' && <CiudadesDePlataforma />}
    </>
  );
}
