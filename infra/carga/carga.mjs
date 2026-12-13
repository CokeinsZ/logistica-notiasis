// Prueba de carga (plan §4.10) contra el proyecto notiasis-carga que levanta infra/carga/correr.sh. Nunca contra
// producción: las personas simuladas registran avisos.
//
// Varias personas por empresa trabajan a la vez en «Carga A» a «Carga D»: Mi día, búsquedas, el tablero de un año y
// avisos. Primero solas; después, mientras «Carga E» trae de Dropi (el simulador) un historial de casi dos años. Al
// final compara el p95 de cada petición con su meta y el de las dos fases entre sí.
//
//   node infra/carga/carga.mjs http://127.0.0.1:8100 <contraseña>
// Variables: CARGA_SEGUNDOS (por fase, 60), CARGA_PERSONAS (por empresa, 5), CARGA_RESULTADO (un JSON con todo).

import { writeFileSync } from 'node:fs';

const [BASE = 'http://127.0.0.1:8100', CLAVE] = process.argv.slice(2);
if (!CLAVE) throw new Error('Falta la contraseña de las dueñas');
const SEGUNDOS = Number(process.env.CARGA_SEGUNDOS ?? 60);
const PERSONAS = Number(process.env.CARGA_PERSONAS ?? 5);
const EMPRESAS = ['A', 'B', 'C', 'D'];

/** Metas del plan §4.10 (p95, en milisegundos). */
const METAS = { 'Mi día': 150, Búsqueda: 100, 'Tablero de un año': 400, 'Guardar un aviso': 100 };
/** «Una empresa grande no frena a las demás»: el p95 con el vecino trayendo su historial puede subir hasta un 25 %
 * más 10 ms (el ruido de medir en un solo equipo). */
const HOLGURA = (antes) => antes * 1.25 + 10;
const BUSQUEDAS = ['maria gomez', 'jose', 'medellin', 'interrapidisimo', 'producto 12', '3001', '57312', 'g1000'];

const hoy = new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Bogota' }).format(new Date());
const haceUnAno = new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Bogota' }).format(new Date(Date.now() - 364 * 86_400_000));

const dormir = (ms) => new Promise((listo) => setTimeout(listo, ms));
const alAzar = (lista) => lista[Math.floor(Math.random() * lista.length)];

/** Una sesión propia (cookie) con su empresa. */
async function entrar(usuario) {
  const respuesta = await fetch(`${BASE}/api/v1/auth/sesion`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ usuario, contrasena: CLAVE }),
  });
  if (!respuesta.ok) throw new Error(`${usuario} no pudo entrar: ${respuesta.status} ${await respuesta.text()}`);
  const cookie = respuesta.headers.get('set-cookie').split(';')[0];
  const empresas = await (await fetch(`${BASE}/api/v1/yo/empresas`, { headers: { cookie } })).json();
  return { cookie, empresa: empresas[0].id };
}

/** Las mediciones de una fase: por petición y empresa. */
class Medicion {
  constructor(nombre) {
    this.nombre = nombre;
    this.tiempos = {};
    this.errores = [];
  }

  async pedir(sesion, que, metodo, ruta, cuerpo) {
    const inicio = performance.now();
    const respuesta = await fetch(`${BASE}${ruta}`, {
      method: metodo,
      headers: {
        cookie: sesion.cookie,
        'x-notiasis-empresa': String(sesion.empresa),
        ...(cuerpo ? { 'content-type': 'application/json' } : {}),
      },
      body: cuerpo ? JSON.stringify(cuerpo) : undefined,
    });
    const texto = await respuesta.text();
    const ms = performance.now() - inicio;
    ((this.tiempos[que] ??= {})[sesion.nombre] ??= []).push(ms);
    // 409: otra persona ya movió el pedido (es parte del trabajo a la vez, no una falla).
    if (!respuesta.ok && respuesta.status !== 409) this.errores.push(`${que} ${sesion.nombre}: ${respuesta.status} ${texto.slice(0, 200)}`);
    return respuesta.ok && texto ? JSON.parse(texto) : null;
  }
}

/** Una persona: mira Mi día, busca, a veces abre el tablero del año y avisa pedidos de su ruta. */
async function trabajar(medicion, sesion, hasta) {
  let pendientes = [];
  while (Date.now() < hasta) {
    const azar = Math.random();
    if (azar < 0.4 || pendientes.length === 0) {
      const dia = await medicion.pedir(sesion, 'Mi día', 'GET', '/api/v1/mi-dia');
      pendientes = (dia?.tarjetas ?? []).map((t) => t.pedido.id);
    } else if (azar < 0.7) {
      await medicion.pedir(sesion, 'Búsqueda', 'GET', `/api/v1/pedidos?q=${encodeURIComponent(alAzar(BUSQUEDAS))}`);
    } else if (azar < 0.75) {
      await medicion.pedir(sesion, 'Tablero de un año', 'GET', `/api/v1/tablero/periodo?desde=${haceUnAno}&hasta=${hoy}`);
    } else {
      await medicion.pedir(sesion, 'Guardar un aviso', 'POST', `/api/v1/pedidos/${alAzar(pendientes)}/gestiones`, {
        resultado: 'aviso_1',
      });
    }
    // Lo que tarda una persona en leer y tocar el siguiente botón.
    await dormir(250 + Math.random() * 500);
  }
}

async function fase(nombre, sesiones) {
  const medicion = new Medicion(nombre);
  const hasta = Date.now() + SEGUNDOS * 1000;
  console.log(`· ${nombre}: ${sesiones.length} personas durante ${SEGUNDOS} s`);
  await Promise.all(sesiones.map((s) => trabajar(medicion, s, hasta)));
  return medicion;
}

function percentil(valores, p) {
  const orden = [...valores].sort((a, b) => a - b);
  return orden[Math.min(orden.length - 1, Math.floor((p / 100) * orden.length))] ?? 0;
}

const todas = (medicion, que) => Object.values(medicion.tiempos[que] ?? {}).flat();

// Las personas: varias sesiones por dueña (cada una con su cookie).
const sesiones = [];
for (const letra of EMPRESAS) {
  for (let k = 0; k < PERSONAS; k++) sesiones.push({ ...(await entrar(`duena-${letra.toLowerCase()}`)), nombre: `Carga ${letra}` });
}
const vecina = { ...(await entrar('duena-e')), nombre: 'Carga E' };

// Calentar: la primera pasada llena la caché de PostgreSQL, como en producción con lo reciente siempre en memoria.
await fase('Calentamiento', sesiones.filter((_, i) => i % PERSONAS === 0));

const sola = await fase('Fase 1 · las cuatro empresas trabajando', sesiones);

// La vecina conecta una cuenta grande del simulador (230 pedidos por día desde el 1 de enero de 2025).
const cuenta = await fetch(`${BASE}/api/v1/dropi/cuentas`, {
  method: 'POST',
  headers: { cookie: vecina.cookie, 'x-notiasis-empresa': String(vecina.empresa), 'content-type': 'application/json' },
  body: JSON.stringify({ nombre: 'Tienda grande', pais: 'CO', token: `sim-grande-carga-${Date.now()}`, historial_desde: '2025-01-01' }),
});
if (cuenta.status !== 201) throw new Error(`No se pudo conectar la cuenta de la vecina: ${cuenta.status} ${await cuenta.text()}`);
await fetch(`${BASE}/api/v1/dropi/sincronizaciones`, {
  method: 'POST',
  headers: { cookie: vecina.cookie, 'x-notiasis-empresa': String(vecina.empresa), 'content-type': 'application/json' },
  body: JSON.stringify({ tipo: 'historial' }),
});
await dormir(15_000);
const conVecina = await fase('Fase 2 · con «Carga E» trayendo su historial de Dropi', sesiones);
const traidos = await (
  await fetch(`${BASE}/api/v1/pedidos`, { headers: { cookie: vecina.cookie, 'x-notiasis-empresa': String(vecina.empresa) } })
).json();

// Resultado.
const filas = [];
let bien = true;
for (const [que, meta] of Object.entries(METAS)) {
  const antes = percentil(todas(sola, que), 95);
  const despues = percentil(todas(conVecina, que), 95);
  const peor = Math.max(
    ...EMPRESAS.map((l) => percentil(conVecina.tiempos[que]?.[`Carga ${l}`] ?? [], 95)),
    ...EMPRESAS.map((l) => percentil(sola.tiempos[que]?.[`Carga ${l}`] ?? [], 95)),
  );
  const cumple = antes <= meta && despues <= meta && despues <= HOLGURA(antes);
  bien &&= cumple;
  filas.push({
    peticion: que,
    meta_ms: meta,
    n: todas(sola, que).length + todas(conVecina, que).length,
    p50_fase1: Math.round(percentil(todas(sola, que), 50)),
    p95_fase1: Math.round(antes),
    p95_fase2: Math.round(despues),
    p95_peor_empresa: Math.round(peor),
    cumple: cumple ? 'sí' : 'NO',
  });
}
console.table(filas);
// El p95 de cada empresa en cada fase: las grandes buscan entre más pedidos.
const porEmpresa = Object.keys(METAS).map((que) => ({
  peticion: que,
  ...Object.fromEntries(
    EMPRESAS.map((l) => {
      const p95 = (medicion) => Math.round(percentil(medicion.tiempos[que]?.[`Carga ${l}`] ?? [], 95));
      return [`Carga ${l}`, `${p95(sola)} / ${p95(conVecina)}`];
    }),
  ),
}));
console.log('p95 de cada empresa, en ms (fase 1 / fase 2):');
console.table(porEmpresa);
const errores = [...sola.errores, ...conVecina.errores];
console.log(`Errores: ${errores.length}${errores.length ? `\n  ${errores.slice(0, 10).join('\n  ')}` : ''}`);
const deLaVecina = traidos?.total ?? traidos?.pedidos?.length ?? 0;
console.log(`«Carga E» trajo ${deLaVecina} pedidos de Dropi mientras las demás trabajaban.`);
if (process.env.CARGA_RESULTADO) {
  writeFileSync(
    process.env.CARGA_RESULTADO,
    JSON.stringify({ hoy, segundos: SEGUNDOS, personas: PERSONAS, filas, por_empresa: porEmpresa, errores, de_la_vecina: deLaVecina }, null, 2),
  );
}
process.exit(bien && errores.length === 0 && deLaVecina > 0 ? 0 : 1);
