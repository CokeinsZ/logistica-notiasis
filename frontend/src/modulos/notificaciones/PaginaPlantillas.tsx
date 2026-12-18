import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useRef, useState, type SubmitEvent } from 'react';

import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { DATOS } from '@compartido/formato/whatsapp';
import { Campo, CampoArea, CampoLista, Dialogo, Mensaje } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';
import { ElegirProductos, nombreDeProducto, useProductos, type Producto } from '@modulos/productos';

import {
  borrarPlantilla,
  CONTEXTOS,
  crearPlantilla,
  delContexto,
  deOtroContexto,
  desconocidas,
  editarPlantilla,
  cantidadDelPrecio,
  cantidadesConPrecio,
  GRUPO_PRECIOS,
  GRUPOS,
  llevaPrecios,
  preciosSinCantidad,
  tituloDeContexto,
  usePlantillas,
  vistaPrevia,
  type Contexto,
  type Plantilla,
  type PlantillaPeticion,
  type Variable,
} from './consultas';

const VACIA: PlantillaPeticion = {
  nombre: '',
  contexto: 'confirmacion',
  mensaje: '',
  para_aviso: null,
  con_anticipo: null,
  productos: [],
  datos: [],
  activa: true,
  orden: 0,
};

/** Lo que dice el selector de productos de una plantilla. */
const TEXTOS_DE_PRODUCTOS = {
  leyenda: 'Solo para los productos (opcional)',
  ayuda: 'Sale solo en los pedidos que llevan alguno de estos productos. Sin ninguno, sale en todos.',
  ninguno: 'Todos los productos',
  quitarTodos: 'Quitar todos (sale en todos los productos)',
};

function textoDeAviso(p: Pick<Plantilla, 'para_aviso' | 'con_anticipo'>): string {
  const aviso = p.para_aviso ? `Aviso ${p.para_aviso}` : 'Cualquier momento';
  const anticipo = p.con_anticipo == null ? '' : p.con_anticipo ? ' · con anticipo' : ' · sin anticipo';
  return aviso + anticipo;
}

/** Los nombres de los productos de una plantilla, como salen en el catálogo. */
function productosDe(p: Plantilla, catalogo: Producto[]): string {
  const variosPaises = new Set(catalogo.map((x) => x.pais)).size > 1;
  return p.productos
    .map((id) => {
      const producto = catalogo.find((x) => x.id === id);
      return producto ? nombreDeProducto(producto, variosPaises) : `Producto ${id}`;
    })
    .join(', ');
}

/** El formulario de una plantilla, con la vista previa mientras se escribe y las variables a un toque. */
function FormularioPlantilla({
  plantilla,
  variables,
  catalogo,
  alCerrar,
}: {
  plantilla: Plantilla | null;
  variables: Variable[];
  catalogo: Producto[] | undefined;
  alCerrar: () => void;
}) {
  const consultas = useQueryClient();
  const mensaje = useRef<HTMLTextAreaElement>(null);
  const [datos, setDatos] = useState<PlantillaPeticion>(
    plantilla
      ? {
          nombre: plantilla.nombre,
          contexto: plantilla.contexto,
          mensaje: plantilla.mensaje,
          para_aviso: plantilla.para_aviso ?? null,
          con_anticipo: plantilla.con_anticipo ?? null,
          productos: plantilla.productos,
          datos: plantilla.datos,
          activa: plantilla.activa,
          orden: plantilla.orden,
        }
      : VACIA,
  );
  const guardar = useMutation({
    mutationFn: () => (plantilla ? editarPlantilla(plantilla.id, plantilla.version, datos) : crearPlantilla(datos)),
    onSuccess: () => {
      void consultas.invalidateQueries({ queryKey: ['plantillas'] });
      alCerrar();
    },
  });
  const de = (campo: string) => (guardar.error instanceof ErrorApi ? guardar.error.campo(campo) : undefined);
  const contexto = (datos.contexto ?? 'confirmacion') as Contexto;
  const disponibles = delContexto(variables, contexto);
  const malas = desconocidas(datos.mensaje, variables);
  const ajenas = deOtroContexto(datos.mensaje, variables, contexto);
  const marcados = datos.datos ?? [];
  // NOT-11 · Los botones de precio son de las cantidades que tienen los productos elegidos (o el catálogo).
  const elegidos = datos.productos ?? [];
  const cantidades = cantidadesConPrecio(catalogo ?? [], elegidos);
  const seOfrece = (v: Variable) => {
    const cantidad = cantidadDelPrecio(v.clave);
    return cantidad === null || cantidades.includes(cantidad);
  };
  const sinCantidad = preciosSinCantidad(datos.mensaje, cantidades);
  const ningunProducto = elegidos.length > 0 ? 'ningún producto elegido' : 'ningún producto del catálogo';
  // Al cambiar de contexto: las de novedades no son de un aviso, solo las de confirmación van con o sin anticipo y
  // los datos marcados de otro contexto se quitan.
  const cambiarContexto = (nuevo: Contexto) => {
    const validas = new Set(delContexto(variables, nuevo).map((v) => v.clave));
    setDatos({
      ...datos,
      contexto: nuevo,
      para_aviso: nuevo === 'novedad' ? null : datos.para_aviso,
      con_anticipo: nuevo === 'confirmacion' ? datos.con_anticipo : null,
      datos: marcados.filter((clave) => validas.has(clave)),
    });
  };
  const errorDelMensaje =
    de('mensaje') ??
    (malas.length > 0
      ? `No existe ${malas.map((m) => `{${m}}`).join(', ')}.`
      : ajenas.length > 0
        ? ajenas.map((a) => `{${a.clave}} no va en esta plantilla: es de las de ${tituloDeContexto(a.contexto).toLowerCase()}.`).join(' ')
        : undefined);
  const marcar = (clave: string, si: boolean) =>
    setDatos({ ...datos, datos: si ? [...marcados.filter((c) => c !== clave), clave] : marcados.filter((c) => c !== clave) });
  const insertar = (clave: string) => {
    const area = mensaje.current;
    const texto = `{${clave}}`;
    const inicio = area?.selectionStart ?? datos.mensaje.length;
    const fin = area?.selectionEnd ?? datos.mensaje.length;
    setDatos({ ...datos, mensaje: datos.mensaje.slice(0, inicio) + texto + datos.mensaje.slice(fin) });
    requestAnimationFrame(() => {
      area?.focus();
      area?.setSelectionRange(inicio + texto.length, inicio + texto.length);
    });
  };
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    guardar.mutate();
  };

  return (
    <Dialogo titulo={plantilla ? `Editar «${plantilla.nombre}»` : 'Nueva plantilla'} alCerrar={alCerrar}>
      <form aria-label="Plantilla" onSubmit={enviar}>
        <Campo etiqueta="Nombre" maxLength={60} required value={datos.nombre} onChange={(e) => setDatos({ ...datos, nombre: e.target.value })} error={de('nombre')} />
        <CampoLista
          etiqueta="¿Para qué es?"
          ayuda={CONTEXTOS.find((c) => c.clave === contexto)?.donde}
          value={contexto}
          onChange={(e) => cambiarContexto(e.target.value as Contexto)}
          error={de('contexto')}
        >
          {CONTEXTOS.map((c) => (
            <option key={c.clave} value={c.clave}>
              {c.titulo}
            </option>
          ))}
        </CampoLista>
        {contexto !== 'novedad' && (
          <CampoLista
            etiqueta="¿Para qué aviso?"
            ayuda={
              contexto === 'oficina'
                ? 'Al guardar ese aviso de oficina, el WhatsApp abre con esta plantilla si es la única que sirve.'
                : 'Al guardar ese aviso en Mi día, el WhatsApp abre con esta plantilla si es la única que sirve.'
            }
            value={datos.para_aviso ?? ''}
            onChange={(e) => setDatos({ ...datos, para_aviso: e.target.value ? Number(e.target.value) : null })}
            error={de('para_aviso')}
          >
            <option value="">Cualquier momento</option>
            <option value="1">Aviso 1</option>
            <option value="2">Aviso 2</option>
          </CampoLista>
        )}
        {contexto === 'confirmacion' && (
          <CampoLista
            etiqueta="Anticipo"
            value={datos.con_anticipo == null ? '' : datos.con_anticipo ? 'si' : 'no'}
            onChange={(e) => setDatos({ ...datos, con_anticipo: e.target.value === '' ? null : e.target.value === 'si' })}
            error={de('con_anticipo')}
          >
            <option value="">Con o sin anticipo</option>
            <option value="si">Solo si se pidió anticipo</option>
            <option value="no">Solo si no se pidió anticipo</option>
          </CampoLista>
        )}
        <ElegirProductos
          catalogo={catalogo}
          elegidos={datos.productos ?? []}
          alCambiar={(productos) => setDatos({ ...datos, productos })}
          textos={TEXTOS_DE_PRODUCTOS}
          error={de('productos')}
        />
        <CampoArea
          ref={mensaje}
          etiqueta="Mensaje"
          ayuda="Las variables se cambian por los datos de cada pedido."
          rows={6}
          maxLength={1500}
          required={marcados.length === 0}
          value={datos.mensaje}
          onChange={(e) => setDatos({ ...datos, mensaje: e.target.value })}
          error={errorDelMensaje}
        />
        <div className="variables" role="group" aria-label="Agregar una variable">
          {GRUPOS.map((g) => (
            <div key={g.clave} className="grupo-variables">
              <span className="pequeno">{g.nombre}</span>
              <div className="chips">
                {disponibles
                  .filter((v) => v.grupo === g.clave && seOfrece(v))
                  .map((v) => (
                    <button key={v.clave} type="button" className="chip" title={v.descripcion} aria-label={`{${v.clave}}: ${v.descripcion}`} onClick={() => insertar(v.clave)}>
                      {`{${v.clave}}`}
                    </button>
                  ))}
              </div>
              {g.clave === GRUPO_PRECIOS && cantidades.length === 0 && (
                <p className="pequeno">
                  Por ahora {ningunProducto} tiene precios: se ponen en Productos, uno por cada cantidad (1 unidad, 2 unidades…).
                </p>
              )}
            </div>
          ))}
          <div className="grupo-variables">
            <span className="pequeno">Datos marcados</span>
            <div className="chips">
              <button type="button" className="chip" aria-label={`{${DATOS}}: el lugar de los datos marcados`} onClick={() => insertar(DATOS)}>
                {`{${DATOS}}`}
              </button>
            </div>
          </div>
        </div>
        {llevaPrecios(datos.mensaje) && (
          <p className="pequeno">
            Los precios son los de hoy en Productos, del {elegidos.length > 0 ? 'producto elegido' : 'producto'} que lleve el pedido (si
            lleva varios, del primero que los tenga). {'{precio_2}'} es el de 2 unidades, y así con cada cantidad; {'{precios}'} los pone
            todos, uno por línea y con lo que se ahorra.
          </p>
        )}
        {sinCantidad.length > 0 && (
          <p className="aviso">
            {sinCantidad.map((clave) => `{${clave}}`).join(', ')}: {ningunProducto} tiene precio de{' '}
            {sinCantidad.map((clave) => (cantidadDelPrecio(clave) === 1 ? '1 unidad' : `${cantidadDelPrecio(clave)} unidades`)).join(' ni de ')},
            así que en el mensaje {sinCantidad.length === 1 ? 'queda vacío' : 'quedan vacíos'}.
          </p>
        )}
        <fieldset className="datos-plantilla">
          <legend>Datos que salen marcados</legend>
          <p className="pequeno">
            Van uno por línea donde escribas {`{${DATOS}}`} (si no lo escribes, al final). Quien envía el mensaje puede
            marcar otros o quitarlos.
          </p>
          <div className="casillas">
            {disponibles
              .filter((v) => v.etiqueta)
              .map((v) => (
                <label key={v.clave} className="casilla">
                  <input type="checkbox" checked={marcados.includes(v.clave)} onChange={(e) => marcar(v.clave, e.target.checked)} />
                  {v.etiqueta}
                </label>
              ))}
          </div>
          {de('datos') && (
            <p className="error-campo" role="alert">
              {de('datos')}
            </p>
          )}
        </fieldset>
        <h4>Vista previa</h4>
        <p className="texto-mensaje" aria-label="Vista previa">
          {vistaPrevia(datos.mensaje, variables, marcados) || '—'}
        </p>
        <Campo
          etiqueta="Orden"
          type="number"
          min={0}
          max={999}
          value={datos.orden ?? 0}
          onChange={(e) => setDatos({ ...datos, orden: Number(e.target.value) })}
          error={de('orden')}
        />
        <label className="casilla">
          <input type="checkbox" checked={datos.activa ?? true} onChange={(e) => setDatos({ ...datos, activa: e.target.checked })} />
          Activa (sale en el WhatsApp)
        </label>
        <div className="acciones">
          <button type="submit" className="boton primario" disabled={guardar.isPending || malas.length > 0 || ajenas.length > 0}>
            Guardar
          </button>
          <button type="button" className="boton" onClick={alCerrar}>
            Cancelar
          </button>
        </div>
        <Mensaje error={guardar.error} />
      </form>
    </Dialogo>
  );
}

/** NOT-01 · Las plantillas de WhatsApp: el mensaje con variables y vista previa, para qué aviso, con o sin
 * anticipo y para qué productos del catálogo (se eligen varios de una lista). Hasta 60 por empresa. Cada una es de confirmación (Mi día), de novedades o de
 * oficina (GES-18, GES-19): la lista va por contexto. */
export function PaginaPlantillas() {
  const { esAdministrador } = useEmpresa();
  const consultas = useQueryClient();
  const plantillas = usePlantillas();
  // El catálogo (también los desactivados: una plantilla puede ser de uno), para elegir y para mostrar los nombres.
  const catalogo = useProductos(true);
  const [editando, setEditando] = useState<Plantilla | 'nueva' | null>(null);
  const borrar = useMutation({
    mutationFn: borrarPlantilla,
    onSuccess: () => consultas.invalidateQueries({ queryKey: ['plantillas'] }),
  });
  const lista = plantillas.data?.plantillas ?? [];
  const variables = plantillas.data?.variables ?? [];

  return (
    <section aria-labelledby="titulo-plantillas">
      <div className="encabezado-seccion">
        <h2 id="titulo-plantillas">Plantillas de WhatsApp</h2>
        {esAdministrador && (
          <button type="button" className="boton primario" onClick={() => setEditando('nueva')}>
            Nueva plantilla
          </button>
        )}
      </div>
      <p className="pequeno">
        Los mensajes que se abren en WhatsApp desde Mi día y desde «Novedades y oficina», con los datos del pedido ya puestos.
      </p>
      {plantillas.isPending && <p className="cargando">Cargando…</p>}
      {plantillas.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(plantillas.error)}
        </div>
      )}
      {borrar.error && (
        <p className="mensaje error" role="alert">
          {mensajeDeError(borrar.error)}
        </p>
      )}
      {plantillas.data && lista.length === 0 && <p className="vacio">Todavía no hay plantillas.</p>}
      {CONTEXTOS.map((c) => {
        const delGrupo = lista.filter((p) => p.contexto === c.clave);
        if (delGrupo.length === 0) return null;
        return (
          <section key={c.clave} aria-labelledby={`plantillas-${c.clave}`}>
            <h3 id={`plantillas-${c.clave}`}>
              {c.titulo} · {delGrupo.length}
            </h3>
            <p className="pequeno">{c.donde}</p>
            <ul className="lista" aria-label={`Plantillas de ${c.titulo.toLowerCase()}`}>
              {delGrupo.map((p) => (
                <li key={p.id} className="tarjeta" aria-label={p.nombre}>
                  <div className="fila">
                    <span className="nombre">{p.nombre}</span>
                    <span className="insignias">
                      <span className="insignia">{textoDeAviso(p)}</span>
                      {p.productos.length > 0 && (
                        <span className="insignia">
                          {p.productos.length === 1 ? 'Producto' : 'Productos'}: {productosDe(p, catalogo.data ?? [])}
                        </span>
                      )}
                      {!p.activa && <span className="insignia alerta">Desactivada</span>}
                    </span>
                  </div>
                  <p className="texto-mensaje">{p.vista_previa}</p>
                  {esAdministrador && (
                    <div className="acciones">
                      <button type="button" className="boton" onClick={() => setEditando(p)}>
                        Editar
                      </button>
                      <button type="button" className="boton peligro" disabled={borrar.isPending} onClick={() => borrar.mutate(p.id)}>
                        Borrar
                      </button>
                    </div>
                  )}
                </li>
              ))}
            </ul>
          </section>
        );
      })}
      {editando && (
        <FormularioPlantilla
          plantilla={editando === 'nueva' ? null : editando}
          variables={variables}
          catalogo={catalogo.data}
          alCerrar={() => setEditando(null)}
        />
      )}
    </section>
  );
}
