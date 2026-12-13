import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { Campo, CampoArea, Dialogo, Mensaje } from '@compartido/ui';

import { guardarProveedor, useProveedores, type Proveedor } from './consultas';

function FormularioProveedor({ proveedor, alCerrar }: { proveedor: Proveedor | null; alCerrar: () => void }) {
  const [nombre, setNombre] = useState(proveedor?.nombre ?? '');
  const [idExterno, setIdExterno] = useState(proveedor?.id_externo ?? '');
  const [ciudad, setCiudad] = useState(proveedor?.ciudad_bodega ?? '');
  const [contacto, setContacto] = useState(proveedor?.contacto ?? '');
  const [notas, setNotas] = useState(proveedor?.notas ?? '');
  const [activo, setActivo] = useState(proveedor?.activo ?? true);
  const guardado = useCambio(guardarProveedor, ['proveedores', 'productos']);
  const de = (campo: string) => (guardado.error instanceof ErrorApi ? guardado.error.campo(campo) : undefined);
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    const datos = {
      nombre,
      id_externo: idExterno || null,
      ciudad_bodega: ciudad || null,
      contacto: contacto || null,
      notas: notas || null,
      activo,
    };
    guardado.mutate({ id: proveedor?.id ?? null, version: proveedor?.version ?? 0, datos }, { onSuccess: alCerrar });
  };
  return (
    <Dialogo titulo={proveedor ? `Editar ${proveedor.nombre}` : 'Agregar proveedor'} alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Proveedor">
        <Campo etiqueta="Nombre" value={nombre} required maxLength={120} onChange={(e) => setNombre(e.target.value)} error={de('nombre')} />
        <Campo etiqueta="ID en Dropi (opcional)" value={idExterno} maxLength={40} onChange={(e) => setIdExterno(e.target.value)}
          error={de('id_externo')} />
        <Campo etiqueta="Ciudad de la bodega (opcional)" ayuda="Ayuda a elegir la transportadora." value={ciudad} maxLength={80}
          onChange={(e) => setCiudad(e.target.value)} error={de('ciudad_bodega')} />
        <Campo etiqueta="Contacto (opcional)" value={contacto} maxLength={200} onChange={(e) => setContacto(e.target.value)}
          error={de('contacto')} />
        <CampoArea etiqueta="Notas (opcional)" value={notas} maxLength={1000} onChange={(e) => setNotas(e.target.value)} error={de('notas')} />
        {proveedor && (
          <label className="casilla">
            <input type="checkbox" checked={activo} onChange={(e) => setActivo(e.target.checked)} />
            Activo (si lo desactivas, no se puede elegir en productos nuevos)
          </label>
        )}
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

/** PRO-05 · Los proveedores de la empresa, con su bodega y su contacto. */
export function Proveedores() {
  const [conDesactivados, setConDesactivados] = useState(false);
  const [editando, setEditando] = useState<Proveedor | 'nuevo' | null>(null);
  const proveedores = useProveedores(conDesactivados);
  return (
    <section aria-labelledby="titulo-proveedores">
      <div className="encabezado-seccion">
        <h2 id="titulo-proveedores">Proveedores</h2>
        <button type="button" className="boton primario" onClick={() => setEditando('nuevo')}>
          Agregar proveedor
        </button>
      </div>
      <label className="casilla">
        <input type="checkbox" checked={conDesactivados} onChange={(e) => setConDesactivados(e.target.checked)} />
        Ver también los desactivados
      </label>
      {proveedores.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(proveedores.error)}
        </div>
      )}
      {proveedores.data?.length === 0 && <p className="vacio">Todavía no hay proveedores.</p>}
      <ul className="lista" aria-label="Lista de proveedores">
        {(proveedores.data ?? []).map((p) => (
          <li key={p.id} className="tarjeta" aria-label={p.nombre}>
            <div className="fila">
              <span className="nombre">{p.nombre}</span>
              {!p.activo && <span className="insignia">Desactivado</span>}
            </div>
            <div className="pequeno">
              {[p.id_externo && `ID ${p.id_externo}`, p.ciudad_bodega && `Bodega en ${p.ciudad_bodega}`, `${p.productos} producto(s)`]
                .filter(Boolean)
                .join(' · ')}
            </div>
            {p.contacto && <div className="pequeno">Contacto: {p.contacto}</div>}
            {p.notas && <div className="nota">{p.notas}</div>}
            <div className="acciones">
              <button type="button" className="boton" onClick={() => setEditando(p)}>
                Editar
              </button>
            </div>
          </li>
        ))}
      </ul>
      {editando && <FormularioProveedor proveedor={editando === 'nuevo' ? null : editando} alCerrar={() => setEditando(null)} />}
    </section>
  );
}
