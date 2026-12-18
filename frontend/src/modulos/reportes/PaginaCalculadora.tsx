import { useEffect, useMemo, useState, type ReactNode } from 'react';

import { mensajeDeError } from '@compartido/api/cliente';
import { aUnidadMenor, deUnidadMenor, dinero } from '@compartido/formato/dinero';
import { monedaDelPais } from '@compartido/formato/pais';
import { Campo, Desplazable } from '@compartido/ui';
import { useEmpresa, useTienda } from '@modulos/cascaron';

import {
  calcular,
  camposVisibles,
  ENTRADAS_VACIAS,
  errorDeCampo,
  faltantes,
  paraElCampo,
  type CampoDeEntrada,
  type Entradas,
  type ModoPauta,
  type Renglon,
  type Resultados,
} from './calculadora';
import { useCifrasDeLaCalculadora, type CifrasDeMoneda } from './consultas';
import { numero } from './formato';
import { ATAJOS_CALCULADORA, enOrden, resolver, textoDeRango, type Eleccion } from './rangos';
import { SelectorDeRango } from './SelectorDeRango';

const unDecimal = new Intl.NumberFormat('es-CO', { maximumFractionDigits: 1 });

/** Lo que se recuerda en este navegador, por empresa: lo escrito y la moneda elegida. */
interface Guardado {
  entradas: Entradas;
  moneda: string | null;
}

const clave = (empresa: number) => `notiasis_calculadora_${empresa}`;

function leerGuardado(empresa: number): Guardado {
  try {
    const crudo: unknown = JSON.parse(localStorage.getItem(clave(empresa)) ?? 'null');
    if (!crudo || typeof crudo !== 'object') return { entradas: ENTRADAS_VACIAS, moneda: null };
    const { entradas, moneda } = crudo as { entradas?: Record<string, unknown>; moneda?: unknown };
    const leidas: Entradas = { ...ENTRADAS_VACIAS };
    for (const campo of Object.keys(ENTRADAS_VACIAS) as (keyof Entradas)[]) {
      const valor = entradas?.[campo];
      if (campo === 'modoPauta') leidas.modoPauta = valor === 'cpa' ? 'cpa' : 'porcentaje';
      else if (typeof valor === 'string') leidas[campo] = valor.slice(0, 40);
    }
    return { entradas: leidas, moneda: typeof moneda === 'string' && /^[A-Z]{3}$/.test(moneda) ? moneda : null };
  } catch {
    return { entradas: ENTRADAS_VACIAS, moneda: null };
  }
}

function guardar(empresa: number, guardado: Guardado) {
  try {
    localStorage.setItem(clave(empresa), JSON.stringify(guardado));
  } catch {
    // Sin almacenamiento (modo privado): lo escrito vale mientras la pantalla esté abierta.
  }
}

/** CAL-01 a CAL-05 · La calculadora de rentabilidad de venta contra entrega (fase 10). Una por empresa: lo escrito
 * se recuerda en este navegador. */
export function PaginaCalculadora() {
  const { empresa } = useEmpresa();
  if (!empresa) return null;
  return <Calculadora key={empresa.id} empresa={empresa.id} />;
}

function Calculadora({ empresa }: { empresa: number }) {
  const { puede } = useEmpresa();
  const { tienda, tiendas } = useTienda();
  const [guardado, setGuardado] = useState<Guardado>(() => leerGuardado(empresa));
  const [aviso, setAviso] = useState('');
  useEffect(() => guardar(empresa, guardado), [empresa, guardado]);

  // La moneda: la de la tienda de trabajo; con «Todas», la única de la empresa o la que se elija entre las suyas.
  const monedas = useMemo(() => {
    const deLasTiendas = [...new Set(tiendas.map((t) => monedaDelPais(t.pais)))].sort();
    return deLasTiendas.length ? deLasTiendas : ['COP'];
  }, [tiendas]);
  const moneda = tienda
    ? monedaDelPais(tienda.pais)
    : guardado.moneda && monedas.includes(guardado.moneda)
      ? guardado.moneda
      : monedas[0];
  const eligeMoneda = !tienda && monedas.length > 1;

  const { entradas } = guardado;
  const resultados = useMemo(() => calcular(entradas), [entradas]);
  const faltan = faltantes(entradas);
  const cambiar = (cambios: Partial<Entradas>) => setGuardado((g) => ({ ...g, entradas: { ...g.entradas, ...cambios } }));

  /** CAL-05 · Pone las cifras reales en sus campos (las demás quedan como estaban). */
  function usar(cifras: CifrasDeMoneda, periodo: string) {
    const cambios: Partial<Entradas> = {};
    const llenos: string[] = [];
    if (cifras.porcentaje_confirmacion != null) {
      cambios.confirmacion = paraElCampo(cifras.porcentaje_confirmacion, 1);
      llenos.push('% de confirmación');
    }
    if (cifras.porcentaje_entrega != null) {
      cambios.entrega = paraElCampo(cifras.porcentaje_entrega, 1);
      llenos.push('% de entrega');
    }
    const decimales = cifras.moneda === 'COP' ? 0 : 2;
    if (cifras.precio_promedio != null) {
      cambios.precio = paraElCampo(deUnidadMenor(cifras.precio_promedio, cifras.moneda), decimales);
      llenos.push('precio de venta');
    }
    if (cifras.flete_promedio != null) {
      cambios.fleteDespacho = paraElCampo(deUnidadMenor(cifras.flete_promedio, cifras.moneda), decimales);
      llenos.push('flete de despacho');
    }
    if (cifras.costo_promedio != null) {
      cambios.costo = paraElCampo(deUnidadMenor(cifras.costo_promedio, cifras.moneda), decimales);
      llenos.push('costo del producto');
    }
    setGuardado((g) => ({ moneda: cifras.moneda, entradas: { ...g.entradas, ...cambios } }));
    setAviso(
      llenos.length
        ? `Listo: ${lista(llenos)} con las cifras ${periodo}.`
        : 'Todavía no hay cifras en esas fechas: no se cambió nada.',
    );
  }

  return (
    <section aria-labelledby="titulo-calculadora" className="reportes calculadora">
      <div className="encabezado-seccion">
        <h2 id="titulo-calculadora">Calculadora</h2>
      </div>
      <p className="pequeno">
        Cuánto deja vender contra entrega: escribe los datos y los resultados cambian mientras escribes. Puedes
        llenar algunos con las cifras reales de la tienda.
      </p>

      {puede('ver_pedidos') && <CifrasReales moneda={moneda} alUsar={usar} />}

      <h3 className="parte" id="parte-datos">
        Datos
      </h3>
      <div className="tarjeta">
        <div className="calculadora-opciones">
          {eligeMoneda ? (
            <label className="calculadora-moneda">
              Moneda{' '}
              <select value={moneda} onChange={(e) => setGuardado((g) => ({ ...g, moneda: e.target.value }))}>
                {monedas.map((m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ))}
              </select>
            </label>
          ) : (
            <p className="pequeno">Moneda: {moneda}</p>
          )}
          <div className="chips" role="group" aria-label="La pauta va como">
            <span className="pequeno">La pauta va como</span>
            {(
              [
                ['porcentaje', '% de la facturación'],
                ['cpa', 'CPA por pedido'],
              ] as [ModoPauta, string][]
            ).map(([modo, texto]) => (
              <button key={modo} type="button" className="chip" aria-pressed={entradas.modoPauta === modo} onClick={() => cambiar({ modoPauta: modo })}>
                {texto}
              </button>
            ))}
          </div>
        </div>
        <div className="calculadora-campos" role="group" aria-labelledby="parte-datos">
          {camposVisibles(entradas.modoPauta).map((definicion) => (
            <Campo
              key={definicion.campo}
              etiqueta={definicion.tipo === 'dinero' ? `${definicion.etiqueta} (${moneda})` : definicion.etiqueta}
              ayuda={definicion.ayuda}
              inputMode="decimal"
              autoComplete="off"
              placeholder="0"
              value={entradas[definicion.campo]}
              error={errorDeCampo(definicion, entradas[definicion.campo]) ?? undefined}
              onChange={(e) => cambiar({ [definicion.campo]: e.target.value } as Partial<Record<CampoDeEntrada, string>>)}
            />
          ))}
        </div>
        <div className="acciones">
          <button
            type="button"
            className="boton"
            onClick={() => {
              setGuardado((g) => ({ ...g, entradas: { ...ENTRADAS_VACIAS, modoPauta: g.entradas.modoPauta } }));
              setAviso('Se borraron los datos.');
            }}
          >
            Borrar los datos
          </button>
        </div>
        <p className="pequeno" role="status">
          {aviso}
        </p>
      </div>

      <h3 className="parte">Resultados</h3>
      <p className={faltan.length ? 'aviso' : 'pequeno'} role="status">
        {faltan.length
          ? `Faltan ${faltan.length === 1 ? 'un dato' : `${faltan.length} datos`}: ${lista(faltan.map((f) => f.toLowerCase()))}. Mientras tanto cuentan como cero.`
          : 'Con todos los datos. Lo que no se puede calcular sale con «—».'}
      </p>
      <ResultadosDeLaCalculadora r={resultados} moneda={moneda} />

      <h3 className="parte">Estado de resultados del mes</h3>
      <EstadoDeResultados r={resultados} moneda={moneda} />
    </section>
  );
}

/** «a», «a y b», «a, b y c». */
function lista(cosas: string[]): string {
  if (cosas.length <= 1) return cosas.join('');
  return `${cosas.slice(0, -1).join(', ')} y ${cosas[cosas.length - 1]}`;
}

// `+ 0` vuelve positivo el cero negativo (un costo de 0 es «−0»): «$ 0», no «-$ 0».
function monto(valor: number | null, moneda: string): string {
  return valor === null ? '—' : dinero(aUnidadMenor(valor, moneda) + 0, moneda);
}

function pct(valor: number | null): string {
  return valor === null ? '—' : `${unDecimal.format(Math.round(valor * 10) / 10 + 0)}%`;
}

/** CAL-05 · Las cifras reales del periodo elegido, con «Usar estas cifras». */
function CifrasReales({ moneda, alUsar }: { moneda: string; alUsar: (cifras: CifrasDeMoneda, periodo: string) => void }) {
  const [eleccion, setEleccion] = useState<Eleccion>({ clave: '30' });
  const [hoy, setHoy] = useState<string | undefined>(undefined);
  const rango = hoy ? resolver(eleccion, hoy) : {};
  const enOrdenRango = enOrden(rango);
  const consulta = useCifrasDeLaCalculadora(rango, enOrdenRango);
  const c = consulta.data;
  useEffect(() => {
    if (c?.hoy) setHoy(c.hoy);
  }, [c?.hoy]);
  // La primera respuesta (sin fechas) solo trae el día de la empresa: se espera la del periodo elegido.
  const delPeriodo = c && hoy && c.desde === rango.desde && c.hasta === rango.hasta ? c : undefined;
  const periodo = delPeriodo ? textoDeRango({ desde: delPeriodo.desde, hasta: delPeriodo.hasta }) : '';
  const deLaMoneda = delPeriodo?.monedas.filter((m) => m.moneda === moneda) ?? [];
  const otras = delPeriodo?.monedas.filter((m) => m.moneda !== moneda) ?? [];

  return (
    <>
      <h3 className="parte" id="parte-cifras">
        Cifras reales
      </h3>
      <SelectorDeRango etiqueta="Periodo de las cifras reales" atajos={ATAJOS_CALCULADORA} eleccion={eleccion} hoy={hoy} conMes porOmision="30" alCambiar={setEleccion} />
      {!enOrdenRango && <p className="aviso">La fecha «Desde» tiene que ir antes de «Hasta».</p>}
      {consulta.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(consulta.error)}
        </div>
      )}
      {!delPeriodo && !consulta.error && enOrdenRango && <p className="cargando">Cargando…</p>}
      {delPeriodo && (
        <div className={consulta.isPlaceholderData ? 'recargando' : undefined}>
          {[...deLaMoneda, ...otras].length === 0 && <p className="vacio">No hay pedidos creados {periodo}.</p>}
          {[...deLaMoneda, ...otras].map((m) => (
            <div key={m.moneda} className="tarjeta" role="group" aria-label={`Cifras reales en ${m.moneda}`}>
              <p className="pequeno">
                {numero(m.grupos.total)} {m.grupos.total === 1 ? 'pedido creado' : 'pedidos creados'} {periodo}
                {delPeriodo.monedas.length > 1 && ` en ${m.moneda}`}.
              </p>
              <div className="indicadores">
                <Cifra titulo="% de confirmación" valor={pct(m.porcentaje_confirmacion ?? null)} detalle={`${numero(m.grupos.confirmados)} confirmados de ${numero(m.decididos)} ya decididos`} />
                <Cifra titulo="% de entrega" valor={pct(m.porcentaje_entrega ?? null)} detalle={`${numero(m.grupos.entregado)} entregados de ${numero(m.terminados)} que terminaron`} />
                {delPeriodo.valores && (
                  <>
                    <Cifra titulo="Precio promedio" valor={monto(m.precio_promedio == null ? null : deUnidadMenor(m.precio_promedio, m.moneda), m.moneda)} detalle="de los confirmados" />
                    <Cifra titulo="Flete promedio" valor={monto(m.flete_promedio == null ? null : deUnidadMenor(m.flete_promedio, m.moneda), m.moneda)} detalle="de los confirmados" />
                    <Cifra
                      titulo="Costo promedio"
                      valor={monto(m.costo_promedio == null ? null : deUnidadMenor(m.costo_promedio, m.moneda), m.moneda)}
                      detalle="del producto, por pedido"
                    />
                  </>
                )}
              </div>
              {!delPeriodo.valores && <p className="pequeno">El precio, el flete y el costo promedio se ven con el permiso de ver valores.</p>}
              <div className="acciones">
                <button type="button" className="boton primario" onClick={() => alUsar(m, periodo)}>
                  {delPeriodo.monedas.length > 1 ? `Usar las cifras en ${m.moneda}` : 'Usar estas cifras'}
                </button>
              </div>
            </div>
          ))}
          <p className="pequeno">
            La confirmación cuenta los confirmados de los ya decididos (sin los pendientes); la entrega, los entregados de
            los que terminaron (entregados, devueltos y perdidos), como la efectividad del tablero.
          </p>
        </div>
      )}
    </>
  );
}

/** Una cifra en su tarjeta. `tono`: verde si es buena, rojo si es mala. */
function Cifra({ titulo, valor, detalle, tono }: { titulo: string; valor: string; detalle?: string; tono?: 'bien' | 'mal' }) {
  return (
    <div className="indicador">
      <span className="indicador-titulo">{titulo}</span>
      <strong className={tono ? `texto-${tono}` : undefined}>{valor}</strong>
      {detalle && <small>{detalle}</small>}
    </div>
  );
}

const tonoDe = (valor: number | null): 'bien' | 'mal' | undefined => (valor === null || valor === 0 ? undefined : valor > 0 ? 'bien' : 'mal');

function Grupo({ titulo, children }: { titulo: string; children: ReactNode }) {
  return (
    <div className="calculadora-grupo" role="group" aria-label={titulo}>
      <h4>{titulo}</h4>
      <div className="indicadores">{children}</div>
    </div>
  );
}

/** CAL-02 y CAL-03 · Los resultados, por grupos. */
function ResultadosDeLaCalculadora({ r, moneda }: { r: Resultados; moneda: string }) {
  const m = (valor: number | null) => monto(valor, moneda);
  return (
    <div className="calculadora-resultados">
      <Grupo titulo="Flujo de pedidos">
        <Cifra titulo="Pedidos que entran" valor={numero(r.ingresados)} detalle="facturación ÷ precio" />
        <Cifra titulo="No confirmados" valor={numero(r.noConfirmados)} />
        <Cifra titulo="Confirmados y despachados" valor={numero(r.confirmados)} />
        <Cifra titulo="Entregados" valor={numero(r.entregados)} />
        <Cifra titulo="No entregados" valor={numero(r.noEntregados)} />
      </Grupo>
      <Grupo titulo="Por cada entrega">
        <Cifra titulo="Pauta" valor={m(r.pautaPorEntrega)} detalle="pauta del mes ÷ entregados" />
        <Cifra titulo="Flete" valor={m(r.fletePorEntrega)} detalle="despacho y devoluciones ÷ entregados" />
        <Cifra titulo="Margen directo" valor={m(r.margenDirectoPorEntrega)} detalle="si todos se confirmaran y entregaran" tono={tonoDe(r.margenDirectoPorEntrega)} />
        <Cifra titulo="Margen real" valor={m(r.margenRealPorEntrega)} detalle="con las confirmaciones y entregas" tono={tonoDe(r.margenRealPorEntrega)} />
        <Cifra titulo="Utilidad del mes" valor={m(r.utilidadPorEntrega)} detalle="con los gastos fijos" tono={tonoDe(r.utilidadPorEntrega)} />
      </Grupo>
      <Grupo titulo="Conversión y facturación">
        <Cifra titulo="Conversión a entrega" valor={pct(r.conversion)} detalle="confirmación × entrega" />
        <Cifra titulo="Facturación entregada" valor={m(r.facturacionEntregada)} detalle="facturación × conversión" />
        <Cifra titulo="Contribución por pedido que entra" valor={m(r.contribucionPorPedido)} tono={tonoDe(r.contribucionPorPedido)} />
        <Cifra titulo="Valor de los pedidos que entran" valor={m(r.valorDePedidos)} detalle="la facturación del mes" />
      </Grupo>
      <Grupo titulo="Punto de equilibrio">
        {r.pedidosDeEquilibrio === null ? (
          <Cifra titulo="Pedidos para no perder" valor="No se alcanza" detalle="cada pedido que entra deja cero o pierde" tono="mal" />
        ) : (
          <Cifra titulo="Pedidos para no perder" valor={numero(r.pedidosDeEquilibrio)} detalle="gastos fijos ÷ contribución por pedido" />
        )}
        <Cifra titulo="Facturación para no perder" valor={m(r.facturacionDeEquilibrio)} />
        <Cifra titulo="Facturación entregada para no perder" valor={m(r.facturacionEntregadaDeEquilibrio)} />
      </Grupo>
      <Grupo titulo={`Margen objetivo de ${pct(r.margenObjetivo)}`}>
        <Cifra titulo="Precio para lograrlo" valor={m(r.precioParaElMargen)} detalle="con el costo de ahora" />
        <Cifra titulo="Costo máximo del producto" valor={m(r.costoMaximo)} detalle="con el precio de ahora" />
      </Grupo>
      <Grupo titulo="Resultado del mes">
        <Cifra titulo="Utilidad operativa" valor={m(r.utilidadOperativa)} detalle="antes de impuestos" tono={tonoDe(r.utilidadOperativa)} />
        <Cifra titulo="Sobre la facturación" valor={pct(r.margenSobreFacturacion)} tono={tonoDe(r.margenSobreFacturacion)} />
        <Cifra titulo="Sobre la facturación entregada" valor={pct(r.margenSobreEntregada)} tono={tonoDe(r.margenSobreEntregada)} />
      </Grupo>
      <Grupo titulo="Pauta">
        <Cifra titulo="CPA según el %" valor={m(r.cpaCalculado)} detalle="precio × % de pauta" />
        <Cifra titulo="CPA que se usa" valor={m(r.cpaAplicado)} />
        <Cifra titulo="Pauta del mes" valor={m(r.pautaDelMes)} />
        <Cifra titulo="Pauta sobre la facturación" valor={pct(r.pautaEfectiva)} />
      </Grupo>
    </div>
  );
}

/** CAL-04 · El estado de resultados del mes, en valor y en % de la facturación. */
function EstadoDeResultados({ r, moneda }: { r: Resultados; moneda: string }) {
  const e = r.estado;
  const filas: { concepto: string; base: string; renglon: Renglon; clase?: string }[] = [
    { concepto: 'Facturación', base: 'Todos los pedidos que entran', renglon: e.facturacion },
    { concepto: 'Facturación entregada', base: 'Los entregados y cobrados', renglon: e.facturacionEntregada },
    { concepto: 'Costo de mercancía', base: 'Solo los entregados', renglon: e.costoDeMercancia },
    { concepto: 'Pauta', base: 'Todos los pedidos que entran', renglon: e.pauta },
    { concepto: 'Flete de despacho', base: 'Todos los confirmados', renglon: e.fleteDespacho },
    { concepto: 'Flete adicional de devolución', base: 'Los confirmados no entregados', renglon: e.fleteDevolucion },
    { concepto: 'Pagos por entrega', base: 'Solo los entregados', renglon: e.pagosPorEntrega },
    { concepto: 'Otros costos variables', base: '% de la facturación entregada', renglon: e.otrosCostos },
    { concepto: 'Total de costos variables', base: '', renglon: e.costosVariables, clase: 'subtotal' },
    { concepto: 'Margen de contribución', base: 'Antes de los gastos fijos', renglon: e.margenDeContribucion, clase: 'subtotal' },
    { concepto: 'Gastos fijos', base: 'Personal y aplicaciones', renglon: e.gastosFijos },
    { concepto: 'Utilidad operativa', base: 'Antes de impuestos', renglon: e.utilidadOperativa, clase: 'subtotal' },
    { concepto: 'Provisión de impuestos', base: 'Solo sobre la utilidad positiva', renglon: e.impuestos },
    { concepto: 'Utilidad final', base: 'Después de la provisión', renglon: e.utilidadFinal, clase: 'total' },
  ];
  return (
    <Desplazable etiqueta="Estado de resultados del mes" clase="tarjeta">
      <table className="tabla estado-de-resultados">
        <caption className="oculto">Estado de resultados del mes</caption>
        <thead>
          <tr>
            <th scope="col">Concepto</th>
            <th scope="col" className="numero">
              Valor
            </th>
            <th scope="col" className="numero">
              % de la facturación
            </th>
          </tr>
        </thead>
        <tbody>
          {filas.map((f) => (
            <tr key={f.concepto} className={f.clase}>
              <th scope="row">
                {f.concepto}
                {f.base && <div className="pequeno">{f.base}</div>}
              </th>
              <td className={`numero sin-salto${f.renglon.valor < 0 ? ' texto-mal' : ''}`}>{monto(f.renglon.valor, moneda)}</td>
              <td className="numero">{pct(f.renglon.porcentaje)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </Desplazable>
  );
}
