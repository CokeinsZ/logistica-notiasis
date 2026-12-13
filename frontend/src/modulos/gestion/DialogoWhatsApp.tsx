import { useEffect, useId, useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { agregarLinea, componer, quitarLinea } from '@compartido/formato/whatsapp';
import { CampoArea, CampoLista, Copiar, Dialogo } from '@compartido/ui';

import { useWhatsApp, type DatoDelPedido, type MensajeWhatsApp, type Proceso } from './consultas';
import { tituloDeProceso } from './textos';

/** El enlace de WhatsApp al celular del cliente, con el mensaje o sin él. */
export function enlaceWhatsApp(numero: string, texto: string | null): string {
  return `https://wa.me/${numero}${texto ? `?text=${encodeURIComponent(texto)}` : ''}`;
}

/** El mensaje de una plantilla (o vacío, sin plantilla) con las líneas de los datos marcados. */
function generar(plantilla: MensajeWhatsApp | null, datos: DatoDelPedido[], marcados: Set<string>): string {
  return componer(
    plantilla?.texto ?? '',
    datos.filter((d) => d.linea && marcados.has(d.clave)).map((d) => d.linea),
  );
}

/** NOT-02, NOT-03 y NOT-10 · Armar el mensaje y abrir WhatsApp. Viene elegida la plantilla del aviso en que va el
 * pedido, si hay una sola que sirva, con sus datos marcados. La confirmadora cambia de plantilla, marca o desmarca
 * datos del pedido y del cliente (cada uno es una línea del mensaje) y puede cambiar el texto antes de abrirlo.
 * `aviso` y `anticipo`: los que se acaban de guardar. Con `proceso` (GES-18, GES-19) salen las plantillas de
 * novedades o de oficina; en oficina se elige la oficina de la ciudad del cliente que va en `{oficina}` (ENV-08). */
export function DialogoWhatsApp({
  pedido,
  numero,
  aviso,
  anticipo,
  proceso,
  avisoDeToma,
  alCerrar,
}: {
  pedido: number;
  numero: number;
  aviso?: number;
  anticipo?: boolean;
  proceso?: Proceso;
  /** GES-15 · Si otra persona lo está gestionando, para no escribirle dos veces al mismo cliente. */
  avisoDeToma?: string;
  alCerrar: () => void;
}) {
  const id = useId();
  const [oficina, setOficina] = useState<number | undefined>(undefined);
  const whatsapp = useWhatsApp(pedido, { aviso, anticipo, proceso, oficina });
  const w = whatsapp.data;
  const datos = w?.datos ?? [];
  // `null`: sin plantilla; `undefined`: todavía no se eligió (vale la sugerida).
  const [elegida, setElegida] = useState<number | null | undefined>(undefined);
  const [marcados, setMarcados] = useState<Set<string>>(new Set());
  const [texto, setTexto] = useState('');
  // Si la persona cambió el texto a mano, marcar un dato ya no lo vuelve a armar: agrega o quita su línea.
  const [cambiado, setCambiado] = useState(false);
  const [noEncontrada, setNoEncontrada] = useState<string | null>(null);
  const plantilla = w?.mensajes.find((m) => m.plantilla_id === elegida) ?? null;

  const elegir = (nueva: MensajeWhatsApp | null) => {
    if (!w) return;
    const conValor = new Set(w.datos.filter((d) => d.linea).map((d) => d.clave));
    const suyos = new Set((nueva?.datos ?? []).filter((clave) => conValor.has(clave)));
    setElegida(nueva?.plantilla_id ?? null);
    setMarcados(suyos);
    setTexto(generar(nueva, w.datos, suyos));
    setCambiado(false);
    setNoEncontrada(null);
  };

  // Al llegar los datos, la sugerida; después elige la persona (una recarga no cambia la plantilla elegida). Si llegan
  // otros datos (p. ej. otra oficina), el texto se vuelve a armar, salvo que la persona lo haya cambiado a mano.
  useEffect(() => {
    if (!w) return;
    if (elegida === undefined) elegir(w.mensajes.find((m) => m.plantilla_id === w.sugerida) ?? null);
    else if (!cambiado) setTexto(generar(w.mensajes.find((m) => m.plantilla_id === elegida) ?? null, w.datos, marcados));
  }, [w]);

  const deshacer = () => {
    setTexto(generar(plantilla, datos, marcados));
    setCambiado(false);
    setNoEncontrada(null);
  };

  const marcar = (dato: DatoDelPedido, si: boolean) => {
    const nuevos = new Set(marcados);
    if (si) nuevos.add(dato.clave);
    else nuevos.delete(dato.clave);
    setMarcados(nuevos);
    setNoEncontrada(null);
    if (!cambiado) {
      setTexto(generar(plantilla, datos, nuevos));
      return;
    }
    if (si) {
      const posicion = datos.findIndex((d) => d.clave === dato.clave);
      const lineas = (lista: DatoDelPedido[]) => lista.filter((d) => d.linea && marcados.has(d.clave)).map((d) => d.linea);
      setTexto(agregarLinea(texto, dato.linea, lineas(datos.slice(0, posicion)).reverse(), lineas(datos.slice(posicion + 1))));
    } else {
      const sin = quitarLinea(texto, dato.linea);
      if (sin === null) setNoEncontrada(dato.etiqueta);
      else setTexto(sin);
    }
  };

  const final = texto.trim();

  return (
    <Dialogo titulo={`WhatsApp · pedido #${numero}${proceso ? ` · ${tituloDeProceso(proceso)}` : ''}`} alCerrar={alCerrar}>
      {avisoDeToma && (
        <p className="aviso" role="status">
          {avisoDeToma}
        </p>
      )}
      {whatsapp.isPending && <p className="cargando">Cargando los mensajes…</p>}
      {whatsapp.error && (
        <p className="aviso" role="alert">
          {mensajeDeError(whatsapp.error)}
        </p>
      )}
      {w && (
        <>
          <p className="pequeno">
            {w.nombre_cliente} · {w.telefono}
          </p>
          {!w.numero && (
            <p className="aviso" role="status">
              No se pudo leer el celular «{w.telefono}»: copia el mensaje y escríbele desde tu WhatsApp.
            </p>
          )}
          {proceso === 'oficina' &&
            (w.oficinas.length > 0 ? (
              <CampoLista
                etiqueta="Oficina"
                ayuda="La que va en el mensaje: primero las de la transportadora del pedido."
                value={w.oficina == null ? '' : String(w.oficina)}
                disabled={whatsapp.isFetching}
                onChange={(e) => setOficina(Number(e.target.value))}
              >
                {w.oficinas.map((o) => (
                  <option key={o.id} value={o.id}>
                    {o.direccion}
                    {o.transportadora ? ` · ${o.transportadora}` : ''}
                    {o.del_pedido ? ' (la del pedido)' : ''}
                  </option>
                ))}
              </CampoLista>
            ) : (
              <p className="pequeno">
                No hay oficinas de la ciudad del cliente en «Transportadoras y oficinas»: el mensaje lleva la dirección del pedido si ya dice que
                reclama en oficina.
              </p>
            ))}
          <fieldset className="mensajes">
            <legend>Plantilla</legend>
            <label className="mensaje-opcion">
              <input type="radio" name={`${id}-mensaje`} checked={elegida === null} onChange={() => elegir(null)} />
              <span>Sin plantilla</span>
            </label>
            {w.mensajes.map((m) => (
              <label key={m.plantilla_id} className="mensaje-opcion">
                <input type="radio" name={`${id}-mensaje`} checked={elegida === m.plantilla_id} onChange={() => elegir(m)} />
                <span>
                  <strong>{m.nombre}</strong>
                  {m.de_producto && <span className="insignia">del producto</span>}
                  {m.plantilla_id === w.sugerida && <span className="insignia bien">{proceso === 'novedad' ? 'la sugerida' : 'la de este aviso'}</span>}
                </span>
              </label>
            ))}
            {w.mensajes.length === 0 && (
              <p className="pequeno">
                No hay plantillas{proceso === 'novedad' ? ' de novedades' : proceso === 'oficina' ? ' de oficina' : ''}: un administrador las crea en
                «Plantillas».
              </p>
            )}
          </fieldset>

          <fieldset className="datos-mensaje">
            <legend>Datos del pedido</legend>
            <p className="pequeno">Marca los que van en el mensaje: cada uno es una línea. Los grises no los tiene este pedido.</p>
            <div className="chips-datos">
              {datos.map((d) => (
                <label key={d.clave} className="chip-dato" title={d.valor || 'Este pedido no lo tiene'}>
                  <input type="checkbox" checked={marcados.has(d.clave)} disabled={!d.linea} onChange={(e) => marcar(d, e.target.checked)} />
                  {d.etiqueta}
                </label>
              ))}
            </div>
          </fieldset>

          <CampoArea
            etiqueta="Mensaje"
            ayuda="Así le llega al cliente. Puedes cambiarlo antes de abrir WhatsApp."
            rows={8}
            value={texto}
            onChange={(e) => {
              setTexto(e.target.value);
              setCambiado(true);
              setNoEncontrada(null);
            }}
          />
          {noEncontrada && (
            <p className="whatsapp-aviso" role="status">
              La línea de «{noEncontrada}» ya no está igual en el mensaje: si sobra, bórrala a mano.
            </p>
          )}
          {cambiado && (
            <button type="button" className="boton-enlace" onClick={deshacer}>
              Deshacer mis cambios al texto
            </button>
          )}
        </>
      )}
      <div className="acciones">
        {w?.numero && (
          <a className="boton whatsapp" href={enlaceWhatsApp(w.numero, final || null)} target="_blank" rel="noopener noreferrer">
            Abrir WhatsApp
          </a>
        )}
        {w && final && <Copiar texto={final} etiqueta="Copiar el mensaje" />}
        <button type="button" className="boton" onClick={alCerrar}>
          Cerrar
        </button>
      </div>
    </Dialogo>
  );
}
