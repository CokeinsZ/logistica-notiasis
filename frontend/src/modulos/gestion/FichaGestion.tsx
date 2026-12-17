import { useMutation } from '@tanstack/react-query';
import { useState } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { dinero } from '@compartido/formato/dinero';
import { fechaYHora } from '@compartido/formato/fecha';
import { Copiar, Dialogo, Mensaje } from '@compartido/ui';
import { useSesion } from '@modulos/acceso';
import { useEmpresa } from '@modulos/cascaron';
import { MarcasDelCliente } from '@modulos/clientes';
import { actualizarDeDropi, HistorialDelClienteDelPedido } from '@modulos/pedidos';

import { Alertas } from './Alertas';
import { asignarPedido, textoDeAsignacion, useFichaGestion, useMarcar, useRecargarGestion, useToma, type FichaGestion as Ficha, type ParaWhatsApp } from './consultas';
import { DialogoWhatsApp } from './DialogoWhatsApp';
import { ElegirMotivo } from './ElegirMotivo';
import { LineaDeTiempo } from './LineaDeTiempo';
import { NuevaNota } from './NuevaNota';
import { PanelGestion, type Guardado } from './PanelGestion';
import { PanelSeguimiento, type SeguimientoGuardado } from './PanelSeguimiento';
import { SeccionAnticipo } from './SeccionAnticipo';
import {
  diasTexto,
  insignias,
  insigniasDeSeguimiento,
  PROCESOS,
  resumenDeSeguimiento,
  SE_HACEN_EN_DROPI,
  textoDeResultado,
  TURNOS,
} from './textos';

/** ENV-08 · Las oficinas de la empresa en la ciudad del cliente, para copiar la dirección en Dropi. Abiertas si el
 * pedido está en oficina. */
function OficinasDeLaCiudad({ ficha }: { ficha: Ficha }) {
  const { pedido: p, oficinas } = ficha;
  if (oficinas.length === 0) return null;
  return (
    <details className="oficinas-de-la-ciudad" open={ficha.seguimiento?.proceso === 'oficina'}>
      <summary>
        Oficinas en {p.ciudad} ({oficinas.length})
      </summary>
      <ul className="lista" aria-label={`Oficinas en ${p.ciudad}`}>
        {oficinas.map((o) => (
          <li key={o.id} className="registro">
            <div className="fila">
              <span>{o.direccion}</span>
              <Copiar texto={o.direccion} etiqueta={`Copiar la dirección ${o.direccion}`} />
            </div>
            <div className="pequeno">
              {o.transportadora ?? 'Cualquier transportadora'}
              {o.del_pedido && <span className="insignia bien">la del pedido</span>}
              {o.nota && ` · ${o.nota}`}
            </div>
          </li>
        ))}
      </ul>
    </details>
  );
}

/** ENV-12 · La transportadora que la empresa recomienda para el pedido: la de su ciudad o la de sus productos
 * que van con otra allí, cada una con su alterna y su nota. Avisa si Dropi lo tiene con otra. */
function TransportadoraRecomendada({ ficha }: { ficha: Ficha }) {
  const { pedido: p, recomendada: r } = ficha;
  if (!r) {
    return (
      <>
        <dt>Recomendada</dt>
        <dd className="pequeno">Ninguna en {p.ciudad || 'esta ciudad'}</dd>
      </>
    );
  }
  const variasLineas = r.lineas.length > 1;
  return (
    <>
      <dt>Recomendada</dt>
      <dd>
        <ul className="lista recomendadas" aria-label={`Transportadora recomendada en ${r.ciudad}`}>
          {r.lineas.map((l) => (
            <li key={l.productos?.join('|') ?? 'ciudad'}>
              {l.productos ? (
                <strong>{l.productos.join(', ')}: </strong>
              ) : (
                variasLineas && <strong>Los demás productos: </strong>
              )}
              {l.transportadora}
              {l.alterna && <span className="pequeno"> (o {l.alterna})</span>}
              {l.nota && <span className="pequeno"> · {l.nota}</span>}
            </li>
          ))}
        </ul>
        {r.otra_en_dropi && <span className="insignia alerta">Dropi lo tiene con {p.transportadora}</span>}
      </dd>
    </>
  );
}

/** GES-11 · La ficha de gestión de un pedido: datos, productos con sus precios, alertas (GES-13, GES-14),
 * anticipo (GES-17), notas (GES-10), la línea de tiempo, las marcas del cliente (CLI-04) y su historial (CLI-02).
 * En novedad o en oficina, su seguimiento (GES-18, GES-19); la transportadora recomendada (ENV-12) y las
 * oficinas de la ciudad del cliente (ENV-08).
 * Si Dropi lo sacó de pendiente sin marca hace poco, todavía se puede marcar («marca tardía»). Dice quién tiene el pedido y el
 * administrador se lo puede dar a alguien (fase 8); al abrir «Gestionado» o el WhatsApp, quien gestiona lo toma
 * (GES-15). Con motivos de cancelación, cancelar pregunta por qué (GES-06). */
export function FichaGestion({ id, numero, alCerrar }: { id: number; numero: number; alCerrar: () => void }) {
  const sesion = useSesion();
  const { puede, esAdministrador } = useEmpresa();
  const recargar = useRecargarGestion();
  const ficha = useFichaGestion(id);
  const [panel, setPanel] = useState(false);
  const [whatsapp, setWhatsapp] = useState<ParaWhatsApp | null>(null);
  const [panelSeguimiento, setPanelSeguimiento] = useState(false);
  const [recordatorio, setRecordatorio] = useState<string | null>(null);
  const gestiona = puede('gestionar_pedidos');
  const f = ficha.data;
  const { marcar, activos, eligiendo, confirmar, cancelar, elegir, volver } = useMarcar(
    id,
    recargar,
    gestiona && Boolean(f && (f.se_puede_gestionar || f.se_puede_marcar_tarde)),
  );
  const motivos = eligiendo && <ElegirMotivo motivos={activos} ocupado={marcar.isPending} alElegir={elegir} alVolver={volver} />;
  const actualizar = useMutation({ mutationFn: () => actualizarDeDropi(id) });
  const asignar = useMutation({ mutationFn: (usuario: number | null) => asignarPedido(id, usuario), onSuccess: recargar });
  const toma = useToma();
  const yo = sesion.data?.id;
  const puedeAnular = (usuario: number) => gestiona && (esAdministrador || usuario === yo);
  const puedeAnularSeguimiento = (usuario: number) => puede('gestionar_seguimiento') && (esAdministrador || usuario === yo);
  const p = f?.pedido;
  const alGuardar = (g: Guardado) => {
    setPanel(false);
    toma.olvidar(id);
    if (g.whatsapp) setWhatsapp({ aviso: g.aviso, anticipo: g.anticipo });
  };
  const marca = f?.estado.marca;
  const seguimiento = f?.seguimiento;
  const proceso = PROCESOS.find((x) => x.clave === seguimiento?.proceso);
  const alGuardarSeguimiento = (g: SeguimientoGuardado) => {
    setPanelSeguimiento(false);
    setRecordatorio(
      SE_HACEN_EN_DROPI.has(g.gestion.resultado)
        ? `Quedó ${textoDeResultado(g.gestion.resultado).toLowerCase()}: hazlo también en dropi.co. Sale del seguimiento cuando Dropi lo cambie.`
        : null,
    );
    if (g.whatsapp && proceso) setWhatsapp({ proceso: proceso.clave, aviso: g.aviso });
  };

  return (
    <Dialogo
      titulo={`Pedido #${numero}`}
      alCerrar={() => {
        // Cerrar la ficha con «Gestionado» abierto también suelta el pedido.
        if (panel) toma.soltar(id);
        alCerrar();
      }}
    >
      {ficha.isPending && <p className="cargando">Cargando…</p>}
      {ficha.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(ficha.error)}
        </div>
      )}
      {f && p && (
        <div className="ficha-gestion">
          <div className="fila">
            <span>
              {f.color && f.dias != null && <span className={`semaforo ${f.color}`}>● {diasTexto(f.dias)}</span>} <span className="pequeno">{p.estado}</span>
            </span>
            <Copiar texto={String(p.id_externo)} etiqueta={`Copiar el número ${p.id_externo}`} />
          </div>
          <div className="insignias">
            {insignias(f.estado, f.hoy).map((i) => (
              <span key={i.texto} className={i.clase}>
                {i.texto}
              </span>
            ))}
          </div>
          {f.asignacion && (
            <p className="pequeno asignacion">
              👤 {textoDeAsignacion(f.asignacion, yo)}
              {f.asignacion.vence_en && ` (hasta ${fechaYHora(f.asignacion.vence_en)})`}
            </p>
          )}
          {esAdministrador && f.asignables.length > 0 && (
            <div className="campo">
              <label htmlFor={`asignar-${id}`}>Se lo das a</label>
              <select
                id={`asignar-${id}`}
                value={f.asignacion && f.asignacion.origen !== 'toma' ? String(f.asignacion.usuario_id) : ''}
                disabled={asignar.isPending}
                onChange={(e) => asignar.mutate(e.target.value ? Number(e.target.value) : null)}
              >
                <option value="">Nadie: lo ve quien atiende su cuenta</option>
                {f.asignables.map((persona) => (
                  <option key={persona.id} value={persona.id}>
                    {persona.nombre}
                  </option>
                ))}
              </select>
              <Mensaje error={asignar.error} />
            </div>
          )}
          {marca && (
            <p className="aviso" role="status">
              Marcado como {textoDeResultado(marca.resultado).toLowerCase()}
              {marca.motivo && ` (${marca.motivo})`} por {marca.usuario} ({fechaYHora(marca.registrada_en)}): espera que Dropi lo refleje.
            </p>
          )}
          {p.retirado && <p className="aviso">Dropi ya no tiene este pedido (se borró allá).</p>}
          {f.se_puede_marcar_tarde && (
            <div className="aviso" role="status">
              Dropi lo sacó de pendiente y nadie lo había marcado. Si fuiste tú, márcalo ahora:
              <div className="acciones">
                <button type="button" className="boton confirmar" disabled={marcar.isPending} onClick={confirmar}>
                  ✓ Lo confirmé yo
                </button>
                <button type="button" className="boton cancelar" aria-expanded={eligiendo} disabled={marcar.isPending} onClick={cancelar}>
                  ✕ Lo cancelé yo
                </button>
              </div>
              {motivos}
            </div>
          )}

          <dl className="datos">
            <dt>Creado</dt>
            <dd>{fechaYHora(p.creado_en)}</dd>
            {p.nombre_cliente && (
              <>
                <dt>Cliente</dt>
                <dd>
                  {p.nombre_cliente}
                  {p.telefono && ` · ${p.telefono}`}
                </dd>
              </>
            )}
            <dt>Envío</dt>
            <dd>
              {p.ciudad}, {p.departamento} · {p.transportadora || 'Sin transportadora'}
              {p.guia && ` · Guía ${p.guia}`}
              {p.direccion && (
                <>
                  <br />
                  {p.direccion}
                </>
              )}
            </dd>
            <TransportadoraRecomendada ficha={f} />
            {p.novedad && (
              <>
                <dt>Novedad</dt>
                <dd>🚚 {p.novedad}</dd>
              </>
            )}
            {p.notas_origen && (
              <>
                <dt>Notas de Dropi</dt>
                <dd>{p.notas_origen}</dd>
              </>
            )}
            {p.total != null && (
              <>
                <dt>Total</dt>
                <dd>{dinero(p.total, p.moneda)}</dd>
              </>
            )}
          </dl>
          {f.alerta_precio && (
            <p className="aviso alerta-precio" role="note">
              ⚠ {f.alerta_precio.detalle}
            </p>
          )}
          <Alertas alertas={f.alertas} />

          <ul className="lista" aria-label="Productos del pedido">
            {p.lineas.map((l, i) => {
              const producto = f.productos.find((x) => x.id === l.producto_id);
              return (
                <li key={`${l.producto_id ?? 'sin'}-${i}`} className="registro">
                  <strong>{l.cantidad} ×</strong> {producto?.nombre ?? l.nombre}
                  {producto?.precios && producto.precios.length > 0 && (
                    <div className="precios">
                      {producto.precios.map((pr) => (
                        <span key={pr.cantidad}>
                          {pr.cantidad} × {dinero(pr.precio, p.moneda)}
                        </span>
                      ))}
                    </div>
                  )}
                  {producto?.especificaciones && <div className="especificaciones">{producto.especificaciones}</div>}
                  {producto?.proveedor && (
                    <div className="pequeno">
                      {producto.proveedor}
                      {producto.ciudad_bodega && ` · bodega en ${producto.ciudad_bodega}`}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>

          <div className="acciones">
            {gestiona && (
              <button
                type="button"
                className="boton whatsapp"
                onClick={() => {
                  if (f.se_puede_gestionar) void toma.tomar(id);
                  setWhatsapp({});
                }}
              >
                💬 WhatsApp
              </button>
            )}
            {gestiona && !p.retirado && (
              <button type="button" className="boton" disabled={actualizar.isPending} onClick={() => actualizar.mutate()}>
                Actualizar de Dropi
              </button>
            )}
          </div>
          <Mensaje error={actualizar.error} exito={actualizar.isSuccess ? 'Pedido a Dropi: si cambió algo, aparece aquí en unos segundos.' : null} />

          {seguimiento && proceso && (
            <section aria-labelledby={`seguimiento-${id}`} className="seguimiento-ficha">
              <h4 id={`seguimiento-${id}`}>{proceso.titulo}</h4>
              <p className="pequeno">
                <span className={`semaforo ${seguimiento.color}`}>
                  ● {diasTexto(seguimiento.dias)} {proceso.en}
                </span>{' '}
                · desde {fechaYHora(seguimiento.desde)} · {TURNOS.find((t) => t.clave === seguimiento.turno)?.titulo}
              </p>
              <div className="insignias">
                {insigniasDeSeguimiento(seguimiento, f.hoy).map((i) => (
                  <span key={i.texto} className={i.clase}>
                    {i.texto}
                  </span>
                ))}
              </div>
              <p className="pequeno">
                🕘 {seguimiento.estado.ultima ? resumenDeSeguimiento(seguimiento.estado.ultima, f.hoy) : `Sin gestión desde que entró ${proceso.en}`}
              </p>
              {recordatorio && (
                <p className="aviso" role="status">
                  {recordatorio}
                </p>
              )}
              {f.se_puede_seguir && (
                <>
                  <div className="botones-gestion">
                    <button type="button" className="boton gestionado" aria-expanded={panelSeguimiento} onClick={() => setPanelSeguimiento(!panelSeguimiento)}>
                      📞 Registrar seguimiento {panelSeguimiento ? '▴' : '▾'}
                    </button>
                    <button type="button" className="boton whatsapp" onClick={() => setWhatsapp({ proceso: proceso.clave })}>
                      💬 WhatsApp {proceso.clave === 'novedad' ? 'de la novedad' : 'de oficina'}
                    </button>
                  </div>
                  {panelSeguimiento && (
                    <PanelSeguimiento
                      pedido={id}
                      numero={numero}
                      proceso={proceso.clave}
                      estado={seguimiento.estado}
                      hoy={f.hoy}
                      alGuardar={alGuardarSeguimiento}
                      alCerrar={() => setPanelSeguimiento(false)}
                    />
                  )}
                </>
              )}
            </section>
          )}
          <OficinasDeLaCiudad ficha={f} />

          {f.se_puede_gestionar && (
            <section aria-label="Gestión">
              <div className="botones-gestion">
                <button
                  type="button"
                  className="boton gestionado"
                  aria-expanded={panel}
                  onClick={() => {
                    if (panel) toma.soltar(id);
                    else void toma.tomar(id);
                    setPanel(!panel);
                  }}
                >
                  📞 Gestionado {panel ? '▴' : '▾'}
                </button>
                <button type="button" className="boton confirmar" disabled={marcar.isPending} onClick={confirmar}>
                  ✓ Confirmado
                </button>
                <button type="button" className="boton cancelar" aria-expanded={eligiendo} disabled={marcar.isPending} onClick={cancelar}>
                  ✕ Cancelado
                </button>
              </div>
              {motivos}
              {toma.avisos[id] && (
                <p className="aviso" role="status">
                  {toma.avisos[id]}
                </p>
              )}
              {panel && (
                <PanelGestion
                  pedido={id}
                  numero={numero}
                  estado={f.estado}
                  hoy={f.hoy}
                  alGuardar={alGuardar}
                  alCerrar={() => {
                    toma.soltar(id);
                    setPanel(false);
                  }}
                />
              )}
            </section>
          )}
          {marcar.error && (
            <p className="mensaje error" role="alert">
              {mensajeDeError(marcar.error)}
            </p>
          )}

          <SeccionAnticipo
            pedido={id}
            moneda={p.moneda}
            anticipo={f.anticipo ?? null}
            montoSugerido={f.monto_anticipo ?? null}
            gestiona={gestiona}
            puedeAnular={(a) => puedeAnular(a.registrado_por_id)}
          />

          {gestiona && (
            <section aria-labelledby={`notas-${id}`}>
              <h4 id={`notas-${id}`}>Notas</h4>
              <NuevaNota pedido={id} />
            </section>
          )}

          <section aria-labelledby={`linea-${id}`}>
            <h4 id={`linea-${id}`}>Línea de tiempo</h4>
            <LineaDeTiempo
              sucesos={f.linea_de_tiempo}
              moneda={p.moneda}
              puedeAnular={puedeAnular}
              puedeAnularSeguimiento={puedeAnularSeguimiento}
              puedeBorrarNotas={puede('borrar_notas')}
            />
          </section>

          {p.cliente_id != null && <MarcasDelCliente cliente={p.cliente_id} gestiona={gestiona} />}
          {p.nombre_cliente && <HistorialDelClienteDelPedido id={id} />}
        </div>
      )}
      <div className="acciones">
        <button type="button" className="boton" onClick={alCerrar}>
          Cerrar
        </button>
      </div>
      {whatsapp && (
        <DialogoWhatsApp
          pedido={id}
          numero={numero}
          aviso={whatsapp.aviso}
          anticipo={whatsapp.anticipo}
          proceso={whatsapp.proceso}
          avisoDeToma={toma.avisos[id]}
          alCerrar={() => setWhatsapp(null)}
        />
      )}
    </Dialogo>
  );
}
