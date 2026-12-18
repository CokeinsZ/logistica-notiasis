/**
 * CAL-01 a CAL-04 · La calculadora de rentabilidad de venta contra entrega (fase 10). Son las fórmulas de la
 * calculadora de Optimux (docs/analisis-optimux.md §6), con dos cambios: lo que no se puede calcular (una división
 * por cero, el equilibrio que no se alcanza) sale como `null` en vez de 0, y lo que se deja vacío cuenta como 0 pero
 * se avisa si es un dato que hace falta.
 *
 * Sin dependencias: la usan la pantalla y las pruebas (e2e/pruebas/calculadora.spec.ts). Los montos van en la moneda
 * como se escribe (pesos, quetzales con centavos), no en la unidad menor.
 */

export type ModoPauta = 'porcentaje' | 'cpa';

/** Lo escrito en cada campo, tal cual (así se recuerda y se vuelve a mostrar). */
export interface Entradas {
  precio: string;
  costo: string;
  confirmacion: string;
  entrega: string;
  modoPauta: ModoPauta;
  pauta: string;
  cpa: string;
  fleteDespacho: string;
  fleteDevolucion: string;
  pagoPorEntrega: string;
  otrosCostos: string;
  gastosFijos: string;
  facturacion: string;
  impuestos: string;
  margenObjetivo: string;
}

export type CampoDeEntrada = Exclude<keyof Entradas, 'modoPauta'>;

export const ENTRADAS_VACIAS: Entradas = {
  precio: '',
  costo: '',
  confirmacion: '',
  entrega: '',
  modoPauta: 'porcentaje',
  pauta: '',
  cpa: '',
  fleteDespacho: '',
  fleteDevolucion: '',
  pagoPorEntrega: '',
  otrosCostos: '',
  gastosFijos: '',
  facturacion: '',
  impuestos: '',
  margenObjetivo: '',
};

export interface DefinicionDeCampo {
  campo: CampoDeEntrada;
  etiqueta: string;
  ayuda: string;
  tipo: 'dinero' | 'porcentaje';
  /** Hace falta para que los resultados digan algo; los demás, vacíos, cuentan como 0. */
  necesario: boolean;
}

/** Los campos, en el orden de la pantalla. La pauta va como % o como CPA, según el modo. */
export const CAMPOS: DefinicionDeCampo[] = [
  { campo: 'precio', etiqueta: 'Precio de venta', ayuda: 'Lo que paga el cliente por un pedido.', tipo: 'dinero', necesario: true },
  { campo: 'costo', etiqueta: 'Costo del producto', ayuda: 'Lo que cobra el proveedor. Se paga solo cuando se entrega.', tipo: 'dinero', necesario: true },
  { campo: 'confirmacion', etiqueta: '% de confirmación', ayuda: 'De cada 100 pedidos que entran, cuántos se confirman.', tipo: 'porcentaje', necesario: true },
  { campo: 'entrega', etiqueta: '% de entrega', ayuda: 'De cada 100 confirmados, cuántos se entregan.', tipo: 'porcentaje', necesario: true },
  { campo: 'pauta', etiqueta: '% de pauta', ayuda: 'Lo que se gasta en publicidad, como % de la facturación.', tipo: 'porcentaje', necesario: true },
  { campo: 'cpa', etiqueta: 'CPA', ayuda: 'Lo que cuesta en publicidad cada pedido que entra.', tipo: 'dinero', necesario: true },
  { campo: 'fleteDespacho', etiqueta: 'Flete de despacho', ayuda: 'Se paga por cada pedido confirmado y despachado.', tipo: 'dinero', necesario: true },
  {
    campo: 'fleteDevolucion',
    etiqueta: 'Flete adicional de devolución',
    ayuda: 'Lo que se paga de más cuando un pedido vuelve. Déjalo vacío si el flete ya incluye la devolución.',
    tipo: 'dinero',
    necesario: false,
  },
  { campo: 'pagoPorEntrega', etiqueta: 'Pago variable por entrega', ayuda: 'Comisión o tarifa por cada pedido entregado.', tipo: 'dinero', necesario: false },
  { campo: 'otrosCostos', etiqueta: 'Otros costos variables (%)', ayuda: 'Pasarela, garantías u otros, como % de lo entregado.', tipo: 'porcentaje', necesario: false },
  { campo: 'gastosFijos', etiqueta: 'Gastos fijos del mes', ayuda: 'Personal, aplicaciones y estructura.', tipo: 'dinero', necesario: false },
  { campo: 'facturacion', etiqueta: 'Facturación del mes', ayuda: 'El valor de todos los pedidos que entran, se entreguen o no.', tipo: 'dinero', necesario: true },
  { campo: 'impuestos', etiqueta: 'Provisión de impuestos (%)', ayuda: 'Opcional. Se aplica solo sobre la utilidad positiva.', tipo: 'porcentaje', necesario: false },
  { campo: 'margenObjetivo', etiqueta: 'Margen operativo objetivo (%)', ayuda: 'Para calcular el precio y el costo meta. Vacío: el de no perder.', tipo: 'porcentaje', necesario: false },
];

/** Los campos que se ven con un modo de pauta: el % o el CPA. */
export function camposVisibles(modo: ModoPauta): DefinicionDeCampo[] {
  return CAMPOS.filter((c) => (c.campo === 'pauta' ? modo === 'porcentaje' : c.campo === 'cpa' ? modo === 'cpa' : true));
}

/**
 * Lo escrito como número, al estilo de Colombia: «109.900» y «109900» son lo mismo; «21,5» y «21.5», veintiuno y medio.
 * Un punto seguido de grupos de tres cifras se toma como separador de miles; si no, como decimales («229.50»). Vacío:
 * `null`. Lo que no es un número (o es negativo): `NaN`.
 */
export function leerNumero(texto: string): number | null {
  const limpio = texto.replace(/[\s$%]/g, '');
  if (limpio === '') return null;
  let normal: string;
  if (limpio.includes(',')) normal = limpio.replace(/\./g, '').replace(',', '.');
  else if (/^\d{1,3}(\.\d{3})+$/.test(limpio)) normal = limpio.replace(/\./g, '');
  else normal = limpio;
  if (!/^\d+(\.\d+)?$/.test(normal)) return Number.NaN;
  return Number(normal);
}

/** El error de un campo, o `null` si está bien (vacío también está bien: lo dice la lista de lo que falta). */
export function errorDeCampo(definicion: DefinicionDeCampo, texto: string): string | null {
  const valor = leerNumero(texto);
  if (valor === null) return null;
  if (Number.isNaN(valor)) return 'Escribe solo el número, sin letras ni signos.';
  if (definicion.tipo === 'porcentaje' && valor > 100) return 'Va de 0 a 100.';
  return null;
}

/** Los campos necesarios que están vacíos (con el modo de pauta elegido), por su etiqueta. */
export function faltantes(entradas: Entradas): string[] {
  return camposVisibles(entradas.modoPauta)
    .filter((c) => c.necesario && leerNumero(entradas[c.campo]) === null)
    .map((c) => c.etiqueta);
}

/** Como Optimux: los pedidos se redondean hacia arriba solo si la fracción es de 0,6 o más (10,5 → 10; 10,6 → 11).
 * Con un margen mínimo: en punto flotante, 10,6 − 10 da 0,5999… (Optimux lo redondea a 10). */
export function redondearPedidos(valor: number): number {
  if (!Number.isFinite(valor)) return 0;
  const entero = Math.floor(valor);
  return valor - entero >= 0.6 - 1e-9 ? entero + 1 : entero;
}

/** `a ÷ b`, o `null` si `b` es 0. */
function dividir(a: number, b: number): number | null {
  return b === 0 ? null : a / b;
}

/** Una fila del estado de resultados: su valor y su parte de la facturación general (en %). */
export interface Renglon {
  valor: number;
  porcentaje: number | null;
}

export interface Resultados {
  // Flujo de pedidos
  ingresados: number;
  noConfirmados: number;
  confirmados: number;
  entregados: number;
  noEntregados: number;
  // Por entrega
  valorDePedidos: number;
  pautaPorEntrega: number | null;
  fletePorEntrega: number | null;
  margenDirectoPorEntrega: number;
  margenRealPorEntrega: number | null;
  utilidadPorEntrega: number | null;
  // Conversión y facturación (la conversión, en %)
  conversion: number;
  facturacionEntregada: number;
  contribucionPorPedido: number;
  // Punto de equilibrio: `null` si cada pedido no deja nada (nunca se alcanza)
  pedidosDeEquilibrio: number | null;
  facturacionDeEquilibrio: number | null;
  facturacionEntregadaDeEquilibrio: number | null;
  // Margen objetivo
  margenObjetivo: number;
  precioParaElMargen: number | null;
  costoMaximo: number | null;
  // Resultado del mes (los márgenes, en %)
  utilidadOperativa: number;
  margenSobreFacturacion: number | null;
  margenSobreEntregada: number | null;
  // Pauta (la efectiva, en %)
  cpaCalculado: number;
  cpaAplicado: number;
  pautaDelMes: number;
  pautaEfectiva: number | null;
  // Estado de resultados del mes
  estado: {
    facturacion: Renglon;
    facturacionEntregada: Renglon;
    costoDeMercancia: Renglon;
    pauta: Renglon;
    fleteDespacho: Renglon;
    fleteDevolucion: Renglon;
    pagosPorEntrega: Renglon;
    otrosCostos: Renglon;
    costosVariables: Renglon;
    margenDeContribucion: Renglon;
    gastosFijos: Renglon;
    utilidadOperativa: Renglon;
    impuestos: Renglon;
    utilidadFinal: Renglon;
  };
}

/** Un número escrito, o 0 si está vacío o mal escrito (el error lo muestra su campo). */
function de(texto: string): number {
  const valor = leerNumero(texto);
  return valor === null || Number.isNaN(valor) ? 0 : valor;
}

/** Todos los resultados de la calculadora con lo escrito. */
export function calcular(entradas: Entradas): Resultados {
  const precio = de(entradas.precio);
  const costo = de(entradas.costo);
  const confirmacion = de(entradas.confirmacion) / 100;
  const entrega = de(entradas.entrega) / 100;
  const manual = entradas.modoPauta === 'cpa';
  const pauta = manual ? 0 : de(entradas.pauta) / 100;
  const cpa = manual ? de(entradas.cpa) : 0;
  const flete = de(entradas.fleteDespacho);
  const devolucion = de(entradas.fleteDevolucion);
  const pago = de(entradas.pagoPorEntrega);
  const otros = de(entradas.otrosCostos) / 100;
  const fijos = de(entradas.gastosFijos);
  const facturacion = de(entradas.facturacion);
  const impuestos = de(entradas.impuestos) / 100;
  const margen = de(entradas.margenObjetivo) / 100;

  const conversion = confirmacion * entrega;
  const facturacionEntregada = facturacion * conversion;
  const ingresados = redondearPedidos(dividir(facturacion, precio) ?? 0);
  const cpaCalculado = precio * pauta;
  const cpaAplicado = manual ? cpa : cpaCalculado;
  const pautaDelMes = manual ? ingresados * cpa : facturacion * pauta;
  const contribucionPorPedido =
    (precio - costo - pago - precio * otros) * conversion - cpaAplicado - confirmacion * flete - confirmacion * (1 - entrega) * devolucion;
  const contribucionPorEntrega = dividir(contribucionPorPedido, conversion);

  const noConfirmados = redondearPedidos(ingresados * (1 - confirmacion));
  const confirmados = redondearPedidos(ingresados * confirmacion);
  const entregados = redondearPedidos(confirmados * entrega);
  const noEntregados = confirmados - entregados;

  // Estado de resultados: los costos van en negativo.
  const costoDeMercancia = -entregados * costo;
  const pautaDelEstado = -pautaDelMes;
  const fleteDespacho = -confirmados * flete;
  const fleteDevolucion = -noEntregados * devolucion;
  const pagosPorEntrega = -entregados * pago;
  const otrosCostos = -facturacionEntregada * otros;
  const costosVariables = costoDeMercancia + pautaDelEstado + fleteDespacho + fleteDevolucion + pagosPorEntrega + otrosCostos;
  const margenDeContribucion = facturacionEntregada + costosVariables;
  const utilidadOperativa = margenDeContribucion - fijos;
  const provision = -Math.max(utilidadOperativa, 0) * impuestos;
  const utilidadFinal = utilidadOperativa + provision;
  const renglon = (valor: number): Renglon => ({ valor, porcentaje: facturacion === 0 ? null : (valor / facturacion) * 100 });

  // Punto de equilibrio y margen objetivo. `base`: lo que queda de cada peso facturado para el producto, los fletes
  // y el pago por entrega, con el margen pedido.
  const pedidosDeEquilibrio = contribucionPorPedido > 0 ? Math.ceil(fijos / contribucionPorPedido) : null;
  const facturacionDeEquilibrio = pedidosDeEquilibrio === null ? null : pedidosDeEquilibrio * precio;
  const base = conversion - pauta - conversion * otros - (dividir(fijos, facturacion) ?? 0) - margen;
  const precioParaElMargen =
    facturacion > 0 && base > 0
      ? (conversion * (costo + pago) + confirmacion * flete + confirmacion * (1 - entrega) * devolucion + cpa) / base
      : null;
  const costoMaximo =
    facturacion > 0 && conversion > 0
      ? (precio * base) / conversion - pago - flete / entrega - ((1 - entrega) * devolucion) / entrega - cpa / conversion
      : null;

  return {
    ingresados,
    noConfirmados,
    confirmados,
    entregados,
    noEntregados,
    valorDePedidos: facturacion,
    pautaPorEntrega: dividir(pautaDelMes, entregados),
    fletePorEntrega: dividir(confirmados * flete + noEntregados * devolucion, entregados),
    margenDirectoPorEntrega: precio - costo - pago - flete - precio * otros - cpaAplicado,
    margenRealPorEntrega: contribucionPorEntrega,
    utilidadPorEntrega: dividir(utilidadOperativa, entregados),
    conversion: conversion * 100,
    facturacionEntregada,
    contribucionPorPedido,
    pedidosDeEquilibrio,
    facturacionDeEquilibrio,
    facturacionEntregadaDeEquilibrio: facturacionDeEquilibrio === null ? null : facturacionDeEquilibrio * conversion,
    margenObjetivo: margen * 100,
    precioParaElMargen,
    costoMaximo,
    utilidadOperativa,
    margenSobreFacturacion: mapear(dividir(utilidadOperativa, facturacion), (x) => x * 100),
    margenSobreEntregada: mapear(dividir(utilidadOperativa, facturacionEntregada), (x) => x * 100),
    cpaCalculado,
    cpaAplicado,
    pautaDelMes,
    pautaEfectiva: mapear(dividir(pautaDelMes, facturacion), (x) => x * 100),
    estado: {
      facturacion: renglon(facturacion),
      facturacionEntregada: renglon(facturacionEntregada),
      costoDeMercancia: renglon(costoDeMercancia),
      pauta: renglon(pautaDelEstado),
      fleteDespacho: renglon(fleteDespacho),
      fleteDevolucion: renglon(fleteDevolucion),
      pagosPorEntrega: renglon(pagosPorEntrega),
      otrosCostos: renglon(otrosCostos),
      costosVariables: renglon(costosVariables),
      margenDeContribucion: renglon(margenDeContribucion),
      gastosFijos: renglon(-fijos),
      utilidadOperativa: renglon(utilidadOperativa),
      impuestos: renglon(provision),
      utilidadFinal: renglon(utilidadFinal),
    },
  };
}

function mapear(valor: number | null, f: (x: number) => number): number | null {
  return valor === null ? null : f(valor);
}

/** Un número para un campo, como se escribe en Colombia: 72.5 → «72,5»; 109900 → «109900». */
export function paraElCampo(valor: number, decimales: number): string {
  const redondeado = Math.round(valor * 10 ** decimales) / 10 ** decimales;
  return String(redondeado).replace('.', ',');
}
