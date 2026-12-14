import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi } from '@compartido/api/cliente';
import { aUnidadMenor, paraEscribir } from '@compartido/formato/dinero';
import { monedaDelPais, nombreDelPais, PAISES_DE_DROPI } from '@compartido/formato/pais';
import { Campo, CampoArea, CampoLista, Dialogo, Mensaje } from '@compartido/ui';

import { guardarProducto, useProveedores, type PrecioDeProducto, type Producto, type ProductoNuevo } from './consultas';

const CANTIDAD_MAXIMA = 20;

/** «12345, 67890» → [12345, 67890]; `null` si algo no es un número. */
function leerIds(texto: string): number[] | null {
  const partes = texto.split(/[\s,;]+/).filter(Boolean);
  return partes.every((p) => /^\d{1,15}$/.test(p)) ? partes.map(Number) : null;
}

/** «$ 59.900» → 59900; `null` si no es un valor en pesos. */
function leerPesos(texto: string): number | null {
  const limpio = texto.replace(/[$\s.]/g, '');
  return /^\d{1,12}$/.test(limpio) && Number(limpio) > 0 ? Number(limpio) : null;
}

/** Un precio escrito en la moneda del país, en la unidad menor que guarda la plataforma: «$ 59.900» → 59900 en
 * pesos; «Q1,229.50» → 122950 en quetzales. `null` si no es un valor. */
function leerPrecio(texto: string, moneda: string): number | null {
  if (moneda === 'COP') return leerPesos(texto);
  let limpio = texto.replace(/[^\d.,]/g, '');
  limpio = limpio.includes('.') ? limpio.replaceAll(',', '') : limpio.replace(',', '.');
  if (!/^\d{1,10}(\.\d{1,2})?$/.test(limpio) || Number(limpio) <= 0) return null;
  return aUnidadMenor(Number(limpio), moneda);
}

/** Cómo se pide escribir los precios en cada moneda. */
function ejemploDePrecio(moneda: string): string {
  return moneda === 'COP' ? 'Escribe cada precio en pesos, sin decimales (ej: 59900).' : 'Escribe cada precio con hasta 2 decimales (ej: 229.50).';
}

/** x1, x2 y x3 siempre, y las demás cantidades que ya tenga. */
function cantidadesIniciales(precios: PrecioDeProducto[]): number[] {
  return [...new Set([1, 2, 3, ...precios.map((p) => p.cantidad)])].sort((a, b) => a - b);
}

/** PRO-02 y PRO-03 · Agregar o editar un producto con sus IDs de Dropi y sus precios por cantidad. El país es el
 * de la cuenta de Dropi donde se vende (ADR 0014): sus IDs son de ese catálogo y sus precios, de esa moneda. Uno
 * nuevo puede venir lleno con lo que trae un pedido (`inicial`, PED-08). */
export function FormularioProducto({
  producto,
  inicial,
  alCerrar,
}: {
  producto: Producto | null;
  inicial?: ProductoNuevo;
  alCerrar: () => void;
}) {
  const [nombre, setNombre] = useState(producto?.nombre ?? inicial?.nombre ?? '');
  const [pais, setPais] = useState(producto?.pais ?? inicial?.pais ?? 'CO');
  const [ids, setIds] = useState((producto?.ids_dropi ?? inicial?.ids_dropi ?? []).join(', '));
  const [especificaciones, setEspecificaciones] = useState(producto?.especificaciones ?? '');
  const [proveedor, setProveedor] = useState(producto?.proveedor?.id ?? 0);
  const [activo, setActivo] = useState(producto?.activo ?? true);
  const [cantidades, setCantidades] = useState(() => cantidadesIniciales(producto?.precios ?? []));
  const [precios, setPrecios] = useState<Record<number, string>>(() =>
    Object.fromEntries(
      (producto?.precios ?? []).map((p) => [p.cantidad, paraEscribir(p.precio, monedaDelPais(producto?.pais ?? 'CO'))]),
    ),
  );
  const moneda = monedaDelPais(pais);
  const [errorLocal, setErrorLocal] = useState<{ campo: string; mensaje: string } | null>(null);
  const proveedores = useProveedores(true);
  const guardado = useCambio(guardarProducto, ['productos', 'proveedores', 'productos-sin-catalogo']);
  const de = (campo: string) =>
    errorLocal?.campo === campo ? errorLocal.mensaje : guardado.error instanceof ErrorApi ? guardado.error.campo(campo) : undefined;

  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    const ids_dropi = leerIds(ids);
    if (ids_dropi === null) {
      setErrorLocal({ campo: 'ids_dropi', mensaje: 'Escribe solo los números de los IDs, separados por coma.' });
      return;
    }
    const conPrecio = cantidades.filter((c) => (precios[c] ?? '').trim() !== '');
    const valores = conPrecio.map((cantidad) => ({ cantidad, precio: leerPrecio(precios[cantidad] ?? '', moneda) }));
    if (valores.some((v) => v.precio === null)) {
      setErrorLocal({ campo: 'precios', mensaje: ejemploDePrecio(moneda) });
      return;
    }
    setErrorLocal(null);
    const datos = {
      nombre,
      pais,
      ids_dropi,
      especificaciones: especificaciones || null,
      proveedor_id: proveedor || null,
      activo,
      precios: valores.map((v) => ({ cantidad: v.cantidad, precio: v.precio ?? 0 })),
    };
    guardado.mutate({ id: producto?.id ?? null, version: producto?.version ?? 0, datos }, { onSuccess: alCerrar });
  };
  const elegibles = (proveedores.data ?? []).filter((p) => p.activo || p.id === producto?.proveedor?.id);
  const siguiente = Math.max(...cantidades) + 1;

  return (
    <Dialogo titulo={producto ? `Editar ${producto.nombre}` : 'Agregar producto'} alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Producto">
        <Campo etiqueta="Nombre" ayuda="Exacto como sale en Dropi." value={nombre} required maxLength={200}
          onChange={(e) => setNombre(e.target.value)} error={de('nombre')} />
        <CampoLista etiqueta="País" ayuda="El de la cuenta de Dropi donde se vende: sus IDs y sus precios son de ese país."
          value={pais} onChange={(e) => setPais(e.target.value)} error={de('pais')}>
          {PAISES_DE_DROPI.map((p) => (
            <option key={p.codigo} value={p.codigo}>
              {nombreDelPais(p.codigo)} ({p.moneda})
            </option>
          ))}
        </CampoLista>
        <Campo etiqueta="IDs de Dropi (opcional)" ayuda="Separados por coma (ej: 12345, 67890)." value={ids} inputMode="numeric"
          onChange={(e) => setIds(e.target.value)} error={de('ids_dropi')} />
        <fieldset className="precios-por-cantidad">
          <legend>Precio por cantidad ({moneda})</legend>
          {cantidades.map((cantidad) => (
            <Campo key={cantidad} etiqueta={`x${cantidad}`} inputMode="numeric" placeholder="Sin precio" value={precios[cantidad] ?? ''}
              onChange={(e) => setPrecios({ ...precios, [cantidad]: e.target.value })} />
          ))}
        </fieldset>
        {de('precios') && (
          <div className="mensaje error" role="alert">
            {de('precios')}
          </div>
        )}
        <div className="pequeno">Un precio que cambia rige desde hoy; el anterior queda en «Precios anteriores».</div>
        {siguiente <= CANTIDAD_MAXIMA && (
          <div className="acciones">
            <button type="button" className="boton" onClick={() => setCantidades([...cantidades, siguiente])}>
              Agregar x{siguiente}
            </button>
          </div>
        )}
        <CampoLista etiqueta="Proveedor (opcional)" value={proveedor} onChange={(e) => setProveedor(Number(e.target.value))}
          error={de('proveedor_id')}>
          <option value={0}>Sin proveedor</option>
          {elegibles.map((p) => (
            <option key={p.id} value={p.id}>
              {p.activo ? p.nombre : `${p.nombre} (desactivado)`}
            </option>
          ))}
        </CampoLista>
        <CampoArea etiqueta="Especificaciones (opcional)" ayuda="Lo que la confirmadora le debe decir al cliente." rows={4}
          value={especificaciones} maxLength={5000} onChange={(e) => setEspecificaciones(e.target.value)} error={de('especificaciones')} />
        {producto && (
          <label className="casilla">
            <input type="checkbox" checked={activo} onChange={(e) => setActivo(e.target.checked)} />
            Activo (si lo desactivas, solo lo ve quien gestiona productos)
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
        <Mensaje error={errorLocal ? null : guardado.error} />
      </form>
    </Dialogo>
  );
}
