import { useMemo, useRef, useState, type SubmitEvent } from 'react';
import { Link } from 'react-router';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi } from '@compartido/api/cliente';
import { Campo, CampoLista, Dialogo, Mensaje } from '@compartido/ui';
import { ElegirProductos, type ProductoParaElegir } from '@modulos/productos';

import {
  borrarRecomendacion,
  guardarRecomendacion,
  useProductosParaElegir,
  type Recomendacion,
  type TransportadoraDeEmpresa,
  type TransportadoraElegida,
} from './consultas';
import { disponibles, notaDe, OpcionesDeTransportadoras } from './OpcionesDeTransportadoras';

/** Unos productos que van con otra transportadora en la ciudad, como se están editando. */
interface Grupo {
  /** Para React: no cambia aunque se quite otro grupo. */
  clave: number;
  productos: number[];
  /** 0: sin elegir. */
  transportadora: number;
  alterna: number;
  nota: string;
  /** Las que tenía al abrir: se ofrecen aunque ya no estén en la lista de la empresa. */
  antes?: { transportadora: TransportadoraElegida; alterna?: TransportadoraElegida | null };
}

const TEXTOS_DE_PRODUCTOS = {
  leyenda: 'Productos',
  ayuda: 'Los que van con esta transportadora en la ciudad.',
  ninguno: 'Elige los productos',
  quitarTodos: 'Quitar todos',
  sinProductos: (
    <>
      No hay productos de Colombia en el catálogo: agrégalos en <Link to="/app/productos">Productos</Link>.
    </>
  ),
};

function gruposDe(recomendacion: Recomendacion | null): Grupo[] {
  return (recomendacion?.por_producto ?? []).map((p, i) => ({
    clave: i,
    productos: p.productos.map((x) => x.id),
    transportadora: p.transportadora.id,
    alterna: p.alterna?.id ?? 0,
    nota: p.nota ?? '',
    antes: { transportadora: p.transportadora, alterna: p.alterna },
  }));
}

/** La transportadora de la ciudad en el formulario: `''` sin elegir (una ciudad nueva), `NINGUNA` o su id. */
type Principal = number | '';

/** «Ninguna»: la ciudad no tiene una para todos los productos, solo la de algunos. */
const NINGUNA = 0;

/** ENV-02 · Agregar, editar o borrar la recomendación de una ciudad. Se eligen las transportadoras de la lista
 * de la empresa: la de la ciudad y, si algunos productos salen mejor con otra (otra bodega), la de esos productos.
 * La de la ciudad puede ser «Ninguna»: entonces solo cuentan las de los productos (al menos una) y no hay alterna. */
export function FormularioRecomendacion({
  recomendacion,
  deLaEmpresa,
  alCerrar,
}: {
  recomendacion: Recomendacion | null;
  deLaEmpresa: TransportadoraDeEmpresa[];
  alCerrar: () => void;
}) {
  const [ciudad, setCiudad] = useState(recomendacion?.ciudad ?? '');
  const [principal, setPrincipal] = useState<Principal>(recomendacion ? (recomendacion.transportadora?.id ?? NINGUNA) : '');
  const ninguna = principal === NINGUNA;
  const [alterna, setAlterna] = useState(recomendacion?.alterna?.id ?? 0);
  const [nota, setNota] = useState(recomendacion?.nota ?? '');
  const [grupos, setGrupos] = useState<Grupo[]>(() => gruposDe(recomendacion));
  const siguiente = useRef(grupos.length);
  const productos = useProductosParaElegir();
  const guardado = useCambio(guardarRecomendacion, ['envios']);
  const borrado = useCambio(borrarRecomendacion, ['envios']);
  const de = (campo: string) => (guardado.error instanceof ErrorApi ? guardado.error.campo(campo) : undefined);

  // Los que se pueden elegir y los que ya tenía la ciudad, aunque se hayan desactivado.
  const catalogo = useMemo((): ProductoParaElegir[] | undefined => {
    if (!productos.data) return undefined;
    const lista = new Map<number, ProductoParaElegir>(productos.data.map((p) => [p.id, p]));
    for (const p of recomendacion?.por_producto.flatMap((g) => g.productos) ?? []) {
      if (!lista.has(p.id)) lista.set(p.id, p);
    }
    return [...lista.values()];
  }, [productos.data, recomendacion]);

  const cambiar = (clave: number, cambio: Partial<Grupo>) =>
    setGrupos((actuales) => actuales.map((g) => (g.clave === clave ? { ...g, ...cambio } : g)));
  const agregarGrupo = () => {
    setGrupos((actuales) => [...actuales, { clave: siguiente.current, productos: [], transportadora: 0, alterna: 0, nota: '' }]);
    siguiente.current += 1;
  };
  /** Con «Ninguna» no hay alterna, y se abre la primera transportadora por producto si no hay ninguna. */
  const elegirPrincipal = (valor: Principal) => {
    setPrincipal(valor);
    if (valor !== NINGUNA) return;
    setAlterna(0);
    if (grupos.length === 0) agregarGrupo();
  };
  /** Los productos de los otros grupos, con la transportadora con que ya van. */
  const ocupadosPara = (clave: number) => {
    const ocupados = new Map<number, string>();
    for (const g of grupos) {
      if (g.clave === clave) continue;
      const nombre = deLaEmpresa.find((t) => t.id === g.transportadora)?.nombre ?? g.antes?.transportadora.nombre;
      for (const p of g.productos) ocupados.set(p, nombre ? `ya va con ${nombre}` : 'ya va con otra transportadora');
    }
    return ocupados;
  };

  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    const datos = {
      ciudad,
      transportadora_id: principal || null,
      alterna_id: (principal && alterna) || null,
      nota: nota || null,
      por_producto: grupos.map((g) => ({
        productos: g.productos,
        transportadora_id: g.transportadora,
        alterna_id: g.alterna || null,
        nota: g.nota || null,
      })),
    };
    guardado.mutate(
      { id: recomendacion?.id ?? null, version: recomendacion?.version ?? 0, datos },
      { onSuccess: alCerrar },
    );
  };
  const borrar = () => {
    if (recomendacion && window.confirm(`¿Borrar la recomendación de ${recomendacion.ciudad}?`)) {
      borrado.mutate(recomendacion.id, { onSuccess: alCerrar });
    }
  };

  return (
    <Dialogo titulo={recomendacion ? `Editar ${recomendacion.ciudad}` : 'Agregar ciudad'} alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Transportadora por ciudad y producto">
        {disponibles(deLaEmpresa).length === 0 && (
          <p className="aviso" role="status">
            La lista de la empresa no tiene transportadoras de Colombia. Agrégalas en «Transportadoras de la empresa».
          </p>
        )}
        <Campo etiqueta="Ciudad" ayuda="Como llega en los pedidos (ej: Bello)." value={ciudad} required maxLength={80}
          onChange={(e) => setCiudad(e.target.value)} error={de('ciudad')} />
        <CampoLista etiqueta="Transportadora" value={principal} required
          onChange={(e) => elegirPrincipal(e.target.value === '' ? '' : Number(e.target.value))}
          ayuda={ninguna ? 'Sin transportadora para todos: abajo eliges la de cada producto.' : notaDe(deLaEmpresa, principal || 0)}
          error={de('transportadora_id')}>
          <option value="" disabled>
            Elige la transportadora
          </option>
          <option value={NINGUNA}>Ninguna</option>
          <OpcionesDeTransportadoras deLaEmpresa={deLaEmpresa} elegida={recomendacion?.transportadora} />
        </CampoLista>
        {!ninguna && (
          <CampoLista etiqueta="Alterna (opcional)" value={alterna} onChange={(e) => setAlterna(Number(e.target.value))}
            ayuda={notaDe(deLaEmpresa, alterna)} error={de('alterna_id')}>
            <option value={0}>Ninguna</option>
            <OpcionesDeTransportadoras deLaEmpresa={deLaEmpresa} elegida={recomendacion?.alterna} />
          </CampoLista>
        )}
        <Campo etiqueta="Nota (opcional)" ayuda="Ej: solo si la bodega es de Bogotá." value={nota} maxLength={300}
          onChange={(e) => setNota(e.target.value)} error={de('nota')} />

        <div className="por-producto-formulario">
          <h4>{ninguna ? 'Transportadora por producto' : 'Productos con otra transportadora'}</h4>
          <p className="pequeno">
            {ninguna
              ? 'La ciudad no tiene transportadora para todos: elige aquí la de cada producto. Los demás quedan sin transportadora recomendada en esta ciudad.'
              : grupos.length === 0
                ? 'Todos los productos van con la transportadora de la ciudad. Si alguno sale de otra bodega y le conviene otra, agrégala aquí.'
                : 'La transportadora de arriba es para los demás productos.'}
          </p>
          {grupos.map((g, i) => {
            const n = i + 1;
            return (
              <fieldset key={g.clave} className="grupo-de-productos">
                <legend>Otra transportadora ({n})</legend>
                <ElegirProductos
                  catalogo={catalogo}
                  elegidos={g.productos}
                  alCambiar={(ids) => cambiar(g.clave, { productos: ids })}
                  textos={TEXTOS_DE_PRODUCTOS}
                  ocupados={ocupadosPara(g.clave)}
                  error={de(`por_producto.${i}.productos`)}
                />
                <CampoLista etiqueta="Transportadora de estos productos" value={g.transportadora || ''} required
                  onChange={(e) => cambiar(g.clave, { transportadora: Number(e.target.value) })}
                  ayuda={notaDe(deLaEmpresa, g.transportadora)} error={de(`por_producto.${i}.transportadora_id`)}>
                  <option value="" disabled>
                    Elige la transportadora
                  </option>
                  <OpcionesDeTransportadoras deLaEmpresa={deLaEmpresa} elegida={g.antes?.transportadora} />
                </CampoLista>
                <CampoLista etiqueta="Alterna de estos productos (opcional)" value={g.alterna}
                  onChange={(e) => cambiar(g.clave, { alterna: Number(e.target.value) })}
                  ayuda={notaDe(deLaEmpresa, g.alterna)} error={de(`por_producto.${i}.alterna_id`)}>
                  <option value={0}>Ninguna</option>
                  <OpcionesDeTransportadoras deLaEmpresa={deLaEmpresa} elegida={g.antes?.alterna} />
                </CampoLista>
                <Campo etiqueta="Nota de estos productos (opcional)" ayuda="Ej: sale de la bodega de Bogotá." value={g.nota}
                  maxLength={300} onChange={(e) => cambiar(g.clave, { nota: e.target.value })} error={de(`por_producto.${i}.nota`)} />
                <button type="button" className="boton" aria-label={`Quitar la otra transportadora (${n})`}
                  onClick={() => setGrupos((actuales) => actuales.filter((x) => x.clave !== g.clave))}>
                  Quitar
                </button>
              </fieldset>
            );
          })}
          {de('por_producto') && (
            <div className="error-campo" role="alert">
              {de('por_producto')}
            </div>
          )}
          <button type="button" className="boton" onClick={agregarGrupo}>
            {ninguna
              ? 'Transportadora para otros productos'
              : grupos.length === 0
                ? 'Otra transportadora para algunos productos'
                : 'Otra transportadora para otros productos'}
          </button>
        </div>

        <div className="acciones">
          <button type="submit" className="boton primario" disabled={guardado.isPending || principal === ''}>
            Guardar
          </button>
          <button type="button" className="boton" onClick={alCerrar}>
            Cancelar
          </button>
          {recomendacion && (
            <button type="button" className="boton peligro" onClick={borrar} disabled={borrado.isPending}>
              Borrar
            </button>
          )}
        </div>
        <Mensaje error={guardado.error ?? borrado.error ?? productos.error} />
      </form>
    </Dialogo>
  );
}
