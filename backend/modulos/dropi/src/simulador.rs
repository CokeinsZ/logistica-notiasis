//! DRO-12 · Simulador de la API de integraciones de Dropi, para desarrollo y pruebas: nadie usa un token real
//! para programar. Responde como Dropi (ver `docs/diseno/integracion-dropi.md`):
//!
//! - `GET /integrations/orders/myorders` con los mismos filtros, páginas de hasta 100 en orden ascendente y
//!   `isSuccess: false` con HTTP 200 si `result_number` pasa de 100;
//! - `GET /integrations/orders/myorders/{id}` con el historial de estados y el dinero del pedido (DIN-03): lo que gana
//!   la tienda (`dropshipper_amount_to_win` = total − costo × cantidad − flete − comisión), el costo del día del pedido
//!   (`supplier_price`) y la comisión (en uno de cada 5 pedidos, el 2 % del total);
//! - 50 peticiones por minuto por token, con `x-ratelimit-limit`, `x-ratelimit-remaining` y, al pasarse,
//!   `429 Too Many Attempts` con `Retry-After`;
//! - `401 Access denied` si el token no empieza por `sim-`.
//!
//! Los pedidos salen de una semilla por token: los mismos cada vez, del 1 de enero de 2025 en adelante, y solo
//! los ya creados según su reloj. Uno de cada 6 es de alguno de 40 clientes que vuelven a pedir (mismo celular); en
//! Colombia, uno de cada 4 de los demás se reclama en una oficina («RECLAMA EN OFICINA - …», ENV-09). El costo de cada
//! producto (`sale_price`) es el 40 % de su precio, y uno de cada 10 va sin recaudo (`rate_type`).
//! Algunos tokens se portan distinto:
//!
//! | Token | Qué hace |
//! |---|---|
//! | `sim-vencido-…` | `401 Access denied`, como un token revocado |
//! | `sim-falla-…` | `500` siempre |
//! | `sim-grande-…` | 230 pedidos por día (más de dos páginas) |
//! | `sim-inestable-…` | 230 por día, de a 6 creados en el mismo segundo, que cambian de puesto en cada petición |
//! | `sim-gt-…` | una cuenta de Guatemala: su hora, quetzales con centavos, celulares de 8 dígitos |
//! | `sim-…` | de 8 a 32 pedidos por día, de Colombia |
//!
//! En las pruebas se puede borrar un pedido ([`Simulador::borrar`]), cambiarle el estado como si alguien lo
//! hubiera confirmado en Dropi ([`Simulador::cambiar_estado`]) y leer cuándo llegó cada petición
//! ([`Simulador::peticiones`]). En desarrollo corre con `notiasis simulador-dropi` y `NOTIASIS_DROPI_URL` apunta a él; el
//! cambio de estado también se pide por HTTP (no es de Dropi, no cuenta para el límite):
//!
//! ```text
//! POST /simulador/pedidos/{id}/estado   dropi-integration-key: sim-…   {"estado": "PENDIENTE"}
//! ```
//!
//! Responde `204`, `404` si el pedido no es del token o `422` si el estado no es uno de [`ESTADOS`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use jiff::civil::{Date, DateTime, date};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use nucleo::{Reloj, ZONA_HORARIA};
use serde::Deserialize;
use serde_json::{Value, json};

/// Peticiones por minuto de cada token (las de Dropi).
const LIMITE_POR_MINUTO: usize = 50;
/// Pedidos creados en el mismo segundo con `sim-inestable-…`: menos que el solapamiento de las páginas (10).
const POR_SEGUNDO_INESTABLE: u64 = 6;
const PRIMER_DIA: Date = date(2025, 1, 1);
/// Los estados que el simulador conoce (los de sus recorridos), los únicos que acepta un cambio a mano.
pub const ESTADOS: [&str; 11] = [
    "PENDIENTE CONFIRMACION",
    "PENDIENTE",
    "GUIA GENERADA",
    "EN TRANSITO",
    "EN REPARTO",
    "ENTREGADO",
    "NOVEDAD",
    "NOVEDAD SOLUCIONADA",
    "RECLAME EN OFICINA",
    "DEVOLUCION",
    "CANCELADO",
];
/// GES-18 y NOV-01 · Lo que reporta la transportadora en una novedad (`novedad_servientrega`), con los textos que manda
/// Dropi (muestras del 01/12/2026) y uno libre del mensajero que ninguna regla reconoce. Un pedido que pasó por novedad
/// sigue trayendo el de la última, como en Dropi; el pedido completo trae el de cada una en su historial.
pub const NOVEDADES: [&str; 8] = [
    "No contesta Cliente",
    "Dirección incompleta",
    "No hay quien reciba",
    "Cliente solicita nueva fecha de entrega",
    "DESTINATARIO SE REHUSA A RECIBIR",
    "Se visita, no se logra entrega",
    "NO CANCELA VALOR DE PRODUCTO",
    "Cliente de viaje hasta el lunes",
];

/// La zona de las cuentas de Guatemala.
static GUATEMALA: TimeZone = jiff::tz::get!("America/Guatemala");

/// El país de la cuenta del token: `sim-gt-…` es de Guatemala; las demás, de Colombia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaisSimulado {
    Colombia,
    Guatemala,
}

impl PaisSimulado {
    fn del_token(token: &str) -> Self {
        if token.starts_with("sim-gt-") {
            Self::Guatemala
        } else {
            Self::Colombia
        }
    }

    /// Dropi manda las fechas sin zona, en la hora del país.
    fn zona(self) -> &'static TimeZone {
        match self {
            Self::Colombia => &ZONA_HORARIA,
            Self::Guatemala => &GUATEMALA,
        }
    }

    fn lugares(self) -> &'static [(&'static str, &'static str); 6] {
        match self {
            Self::Colombia => &LUGARES,
            Self::Guatemala => &LUGARES_GT,
        }
    }

    /// ENV-09 · Uno de cada 4 pedidos de Colombia (de los que no son de clientes frecuentes) se reclama en una de las
    /// dos oficinas de su ciudad, como lo escribe la empresa en Dropi.
    fn reclamo_en_oficina(self, semilla: u64) -> Option<String> {
        match self {
            Self::Colombia if (semilla >> 56).is_multiple_of(4) => Some(format!(
                "RECLAMA EN OFICINA - {}",
                OFICINAS[(semilla % 6) as usize][((semilla >> 58) % 2) as usize]
            )),
            _ => None,
        }
    }

    fn transportadoras(self) -> &'static [&'static str; 4] {
        match self {
            Self::Colombia => &TRANSPORTADORAS,
            Self::Guatemala => &TRANSPORTADORAS_GT,
        }
    }

    fn productos(self) -> &'static [(i64, &'static str, i64); 4] {
        match self {
            Self::Colombia => &PRODUCTOS,
            Self::Guatemala => &PRODUCTOS_GT,
        }
    }

    /// El celular sin prefijo, como lo manda Dropi: 10 dígitos en Colombia, 8 en Guatemala.
    fn celular(self, frecuente: bool, numero: u64) -> String {
        match (self, frecuente) {
            (Self::Colombia, true) => format!("31{:08}", 7_000_000 + numero),
            (Self::Colombia, false) => format!("30{:08}", numero % 100_000_000),
            (Self::Guatemala, true) => format!("5{:07}", 3_000_000 + numero),
            (Self::Guatemala, false) => format!("4{:07}", numero % 10_000_000),
        }
    }

    /// Lo que cobra el proveedor por una unidad (DIN-01): el 40 % del precio, en pesos redondeado a la centena y en
    /// quetzales con centavos.
    fn costo(self, precio: i64) -> f64 {
        let costo = f64::from(i32::try_from(precio).unwrap_or(0)) * 0.4;
        match self {
            Self::Colombia => (costo / 100.0).round() * 100.0,
            Self::Guatemala => (costo * 100.0).round() / 100.0,
        }
    }

    /// El flete, con decimales como los manda Dropi (`12345.5` en pesos; `36.54` en quetzales).
    fn flete(self, semilla: u64) -> f64 {
        match self {
            Self::Colombia => 12_000.0 + f64::from(u32::try_from(semilla % 9_000).unwrap_or(0)) + 0.5,
            Self::Guatemala => f64::from(3_000 + u32::try_from(semilla % 900).unwrap_or(0)) / 100.0,
        }
    }
}

const LUGARES: [(&str, &str); 6] = [
    ("ANTIOQUIA", "MEDELLIN"),
    ("CUNDINAMARCA", "BOGOTA"),
    ("VALLE DEL CAUCA", "CALI"),
    ("ATLANTICO", "BARRANQUILLA"),
    ("SANTANDER", "BUCARAMANGA"),
    ("BOLIVAR", "CARTAGENA"),
];
const LUGARES_GT: [(&str, &str); 6] = [
    ("GUATEMALA", "GUATEMALA"),
    ("CHIMALTENANGO", "PATZUN"),
    ("SAN MARCOS", "TEJUTLA"),
    ("QUETZALTENANGO", "QUETZALTENANGO"),
    ("ESCUINTLA", "ESCUINTLA"),
    ("PETEN", "FLORES"),
];
/// ENV-09 · Dos oficinas por cada lugar de [`LUGARES`] (en el mismo orden): la primera de Medellín, Barranquilla y
/// Cartagena es la de las oficinas de ejemplo (ENV-07); las demás son inventadas, para que se propongan.
const OFICINAS: [[&str; 2]; 6] = [
    [
        "COL/MEDELLIN/ANT/COL/OF. PRINC CL 30 A 65 B 59",
        "AGE/MEDELLIN/ANT/COL/KR 43A # 1-50 LC 10",
    ],
    [
        "AGE/BOGOTA/CUN/COL/CL 72 # 10-34",
        "PTO/BOGOTA/CUN/COL/AV 68 # 24-10",
    ],
    [
        "AGE/CALI/VALL/COL/CL 5 # 38-12",
        "PTO/CALI/VALL/COL/KR 100 # 16-20",
    ],
    [
        "COL/BARRANQUILLA/ATLA/COL/OF. PRINC CLL 30 13 93",
        "AGE/BARRANQUILLA/ATLA/COL/CL 84 # 46-10",
    ],
    [
        "AGE/BUCARAMANGA/SANT/COL/CL 36 # 27-50",
        "PTO/BUCARAMANGA/SANT/COL/KR 33 # 48-20",
    ],
    [
        "COL/CARTAGENA/BOLI/COL/DG 21 48 81",
        "AGE/CARTAGENA/BOLI/COL/AV PEDRO DE HEREDIA # 31-50",
    ],
];
const TRANSPORTADORAS: [&str; 4] = ["COORDINADORA", "INTERRAPIDISIMO", "ENVIA", "SERVIENTREGA"];
const TRANSPORTADORAS_GT: [&str; 4] = ["FORZA", "CARGO EXPRESO", "GUATEX", "FORZA"];
const PRODUCTOS: [(i64, &str, i64); 4] = [
    (2_240_718, "CREMA FACIAL NOCTURNA", 59_900),
    (2_240_719, "SERUM VITAMINA C", 45_000),
    (2_240_720, "PROTECTOR SOLAR 50", 38_500),
    (2_240_721, "KIT CUIDADO CAPILAR", 89_900),
];
/// En quetzales (Dropi manda el total sin centavos cuando no los tiene: `229`).
const PRODUCTOS_GT: [(i64, &str, i64); 4] = [
    (34_322, "CREMA FACIAL NOCTURNA", 229),
    (34_323, "SERUM VITAMINA C", 150),
    (34_324, "PROTECTOR SOLAR 50", 129),
    (34_325, "KIT CUIDADO CAPILAR", 349),
];
/// Cómo avanza un pedido: estado y horas después de creado.
const RECORRIDOS: [&[(&str, i64)]; 5] = [
    &[
        ("PENDIENTE CONFIRMACION", 0),
        ("PENDIENTE", 3),
        ("GUIA GENERADA", 20),
        ("EN TRANSITO", 40),
        ("ENTREGADO", 96),
    ],
    &[("PENDIENTE CONFIRMACION", 0), ("CANCELADO", 5)],
    &[
        ("PENDIENTE CONFIRMACION", 0),
        ("PENDIENTE", 2),
        ("GUIA GENERADA", 18),
        ("NOVEDAD", 70),
        ("DEVOLUCION", 150),
    ],
    &[("PENDIENTE CONFIRMACION", 0)],
    &[
        ("PENDIENTE CONFIRMACION", 0),
        ("PENDIENTE", 6),
        ("GUIA GENERADA", 26),
        ("EN REPARTO", 60),
        ("ENTREGADO", 80),
    ],
];

/// NOV-01 · Otras maneras de pasar por novedad (en lugar del tercer recorrido, en dos de cada tres pedidos): se
/// soluciona y se entrega, o se soluciona, vuelve a novedad y se devuelve.
const RECORRIDOS_CON_NOVEDAD: [&[(&str, i64)]; 2] = [
    &[
        ("PENDIENTE CONFIRMACION", 0),
        ("PENDIENTE", 2),
        ("GUIA GENERADA", 18),
        ("NOVEDAD", 70),
        ("NOVEDAD SOLUCIONADA", 80),
        ("EN REPARTO", 90),
        ("ENTREGADO", 110),
    ],
    &[
        ("PENDIENTE CONFIRMACION", 0),
        ("PENDIENTE", 2),
        ("GUIA GENERADA", 18),
        ("NOVEDAD", 50),
        ("NOVEDAD SOLUCIONADA", 60),
        ("EN REPARTO", 72),
        ("NOVEDAD", 90),
        ("DEVOLUCION", 160),
    ],
];

/// El recorrido de un pedido según su semilla.
fn recorrido(semilla: u64) -> &'static [(&'static str, i64)] {
    match (semilla % 5, (semilla >> 52) % 3) {
        (2, 1) => RECORRIDOS_CON_NOVEDAD[0],
        (2, 2) => RECORRIDOS_CON_NOVEDAD[1],
        (i, _) => RECORRIDOS[i as usize],
    }
}

/// FNV-1a: la semilla de cada token y de cada pedido (estable entre versiones, a diferencia de `Hash`).
fn huella(partes: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for parte in partes {
        for b in *parte {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Comportamiento {
    Normal,
    Grande,
    /// Paginación inestable: los creados en el mismo segundo salen en otro orden en cada petición.
    Inestable,
    Vencido,
    Falla,
    Desconocido,
}

fn comportamiento(token: &str) -> Comportamiento {
    if !token.starts_with("sim-") {
        Comportamiento::Desconocido
    } else if token.starts_with("sim-vencido-") {
        Comportamiento::Vencido
    } else if token.starts_with("sim-falla-") {
        Comportamiento::Falla
    } else if token.starts_with("sim-grande-") {
        Comportamiento::Grande
    } else if token.starts_with("sim-inestable-") {
        Comportamiento::Inestable
    } else {
        Comportamiento::Normal
    }
}

/// Un pedido del simulador: lo que hace falta para filtrarlo y armar su JSON.
#[derive(Debug, Clone)]
struct PedidoSimulado {
    id: i64,
    pais: PaisSimulado,
    semilla: u64,
    creado: DateTime,
    /// Estados con su hora, hasta ahora.
    historial: Vec<(&'static str, DateTime)>,
}

impl PedidoSimulado {
    fn estado(&self) -> &'static str {
        self.historial.last().map_or("PENDIENTE CONFIRMACION", |(e, _)| e)
    }

    fn cambiado(&self) -> DateTime {
        self.historial.last().map_or(self.creado, |(_, t)| *t)
    }

    fn json(&self, con_historial: bool) -> Value {
        let s = self.semilla;
        let pais = self.pais;
        let transportadora = pais.transportadoras()[((s >> 8) % 4) as usize];
        let (producto, nombre, precio) = pais.productos()[((s >> 16) % 4) as usize];
        let cantidad = (s >> 24) % 3 + 1;
        let total = precio * i64::try_from(cantidad).unwrap_or(1);
        let costo = pais.costo(precio);
        let flete = pais.flete(s);
        let estado = self.estado();
        let con_guia = !matches!(estado, "PENDIENTE CONFIRMACION" | "PENDIENTE" | "CANCELADO");
        // Uno de cada 6 pedidos es de alguno de los 40 clientes que vuelven a pedir, con su celular, su nombre y
        // su dirección de siempre: así hay duplicados en el tablero (CLI-03) y otros pedidos en la ficha.
        let (cliente, apellido, celular, lugar, direccion) = if (s >> 40).is_multiple_of(6) {
            let k = (s >> 44) % 40;
            (
                format!("Cliente frecuente {k}"),
                format!("Simulado {k}"),
                pais.celular(true, k),
                pais.lugares()[(k % 6) as usize],
                format!("Carrera {} # {}-{}", k + 1, k % 50 + 10, k % 90 + 1),
            )
        } else {
            (
                format!("Cliente {}", s % 997),
                format!("Simulado {}", (s >> 12) % 89),
                pais.celular(false, s),
                pais.lugares()[(s % 6) as usize],
                pais.reclamo_en_oficina(s).unwrap_or_else(|| {
                    format!(
                        "Calle {} # {}-{}",
                        s % 120 + 1,
                        (s >> 4) % 90 + 1,
                        (s >> 9) % 99 + 1
                    )
                }),
            )
        };
        let (departamento, ciudad) = lugar;
        let mut pedido = json!({
            "id": self.id,
            "type": "FINAL_ORDER",
            "status": estado,
            "created_at": formato(self.creado),
            "name": cliente,
            "surname": apellido,
            "phone": celular,
            "state": departamento,
            "city": ciudad,
            "dir": direccion,
            "colonia": if s.is_multiple_of(5) { Value::from("Centro") } else { Value::Null },
            "notes": Value::Null,
            "total_order": total,
            "shipping_amount": flete,
            "shipping_company": transportadora,
            "distribution_company": {"id": (s >> 8) % 4 + 1, "name": transportadora},
            "shipping_guide": if con_guia { Value::from(format!("{}", 240_000_000 + s % 1_000_000)) } else { Value::Null },
            "shop": {"id": 1, "name": "Tienda Simulada", "type": "SIMULADOR"},
            "rate_type": if (s >> 36).is_multiple_of(10) { "SIN RECAUDO" } else { "CON RECAUDO" },
            "orderdetails": [{
                "quantity": cantidad,
                "product_id": producto,
                "variation": null,
                "product": {"id": producto, "name": nombre, "sale_price": costo}
            }],
            "tags": []
        });
        // El texto de cada novedad (la primera, la segunda…); el pedido trae el de la última.
        let texto_de = |n: u64| NOVEDADES[((s >> (28 + 4 * n)) % 8) as usize];
        let novedades = self.historial.iter().filter(|(e, _)| *e == "NOVEDAD").count() as u64;
        if novedades > 0 {
            pedido["novedad_servientrega"] = Value::from(texto_de(novedades - 1));
        }
        if con_historial {
            // DIN-03 · Solo en el pedido completo, como en Dropi.
            let comision = if (s >> 50).is_multiple_of(5) {
                (f64::from(i32::try_from(total).unwrap_or(0)) * 0.02 * 100.0).round() / 100.0
            } else {
                0.0
            };
            let unidades = f64::from(u32::try_from(cantidad).unwrap_or(1));
            let ganancia = f64::from(i32::try_from(total).unwrap_or(0)) - costo * unidades - flete - comision;
            pedido["orderdetails"][0]["supplier_price"] = Value::from(costo);
            pedido["orderdetails"][0]["price"] = Value::from(precio);
            pedido["monetary_data"] = json!({
                "order_id": self.id,
                "wb_comission_amount": if comision > 0.0 { Value::from(comision) } else { Value::Null }
            });
            pedido["dropshipper_amount_to_win"] = Value::from((ganancia * 100.0).round() / 100.0);
            let mut vistas = 0;
            pedido["history"] = self
                .historial
                .iter()
                .enumerate()
                .map(|(i, (estado, t))| {
                    let novedad = if *estado == "NOVEDAD" {
                        vistas += 1;
                        Value::from(texto_de(vistas - 1))
                    } else {
                        Value::Null
                    };
                    json!({"id": self.id * 10 + i64::try_from(i).unwrap_or(0), "status": estado,
                           "created_at": formato(*t), "order_id": self.id, "novedad_servientrega": novedad})
                })
                .collect();
        } else {
            pedido["updated_at"] = Value::from(formato(self.cambiado()));
        }
        pedido
    }
}

fn formato(t: DateTime) -> String {
    t.strftime("%Y-%m-%dT%H:%M:%S").to_string()
}

#[derive(Debug, Default)]
struct Estado {
    /// Las peticiones de cada token en el último minuto (para el límite).
    ventanas: HashMap<String, VecDeque<Instant>>,
    /// Todas las peticiones, con su token, para que las pruebas revisen los límites.
    registro: Vec<(String, Instant)>,
    borrados: HashSet<(String, i64)>,
    /// Los cambios de estado hechos a mano, con su hora: mandan sobre el recorrido desde el primero.
    cambios: HashMap<(String, i64), Vec<(&'static str, DateTime)>>,
}

/// El simulador, con su estado. Se clona barato (comparte el estado).
#[derive(Clone)]
pub struct Simulador {
    reloj: Arc<dyn Reloj>,
    estado: Arc<Mutex<Estado>>,
    ventana: Duration,
}

impl fmt::Debug for Simulador {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Simulador").finish_non_exhaustive()
    }
}

#[derive(Debug, Deserialize)]
struct Parametros {
    result_number: Option<u32>,
    start: Option<u32>,
    from: Option<String>,
    until: Option<String>,
    filter_date_by: Option<String>,
    status: Option<String>,
}

impl Simulador {
    /// `reloj`: el «ahora» del simulador (solo existen los pedidos creados hasta entonces).
    pub fn nuevo(reloj: Arc<dyn Reloj>) -> Self {
        Self {
            reloj,
            estado: Arc::new(Mutex::new(Estado::default())),
            ventana: Duration::from_secs(60),
        }
    }

    /// Cambia la ventana del límite de 50 peticiones (60 s en Dropi): las pruebas la acortan junto con la del
    /// limitador del worker.
    #[must_use]
    pub fn con_ventana(mut self, ventana: Duration) -> Self {
        self.ventana = ventana;
        self
    }

    fn con_estado<T>(&self, f: impl FnOnce(&mut Estado) -> T) -> T {
        f(&mut self.estado.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Las rutas, para servirlas (`axum::serve`) en el puerto que se quiera.
    pub fn rutas(&self) -> Router {
        Router::new()
            .route("/integrations/orders/myorders", get(lista))
            .route("/integrations/orders/myorders/{id}", get(detalle))
            .route("/simulador/pedidos/{id}/estado", post(cambiar))
            .with_state(self.clone())
    }

    /// Lo saca de Dropi, como si lo hubieran borrado.
    pub fn borrar(&self, token: &str, id: i64) {
        self.con_estado(|e| e.borrados.insert((token.to_owned(), id)));
    }

    /// Le pone un estado al pedido ahora, como si alguien lo hubiera cambiado en Dropi: desde ese momento el
    /// pedido deja su recorrido. `false` si el pedido no es del token (o no existe todavía) o si el estado no
    /// es uno de [`ESTADOS`].
    pub fn cambiar_estado(&self, token: &str, id: i64, estado: &str) -> bool {
        let Some(estado) = ESTADOS.iter().copied().find(|e| *e == estado) else {
            return false;
        };
        if self.buscar(token, id).is_none() {
            return false;
        }
        let ahora = self.ahora_en(PaisSimulado::del_token(token));
        self.con_estado(|e| {
            e.cambios
                .entry((token.to_owned(), id))
                .or_default()
                .push((estado, ahora));
        });
        true
    }

    /// Cuándo llegó cada petición de un token.
    pub fn peticiones(&self, token: &str) -> Vec<Instant> {
        self.con_estado(|e| {
            e.registro
                .iter()
                .filter(|(t, _)| t == token)
                .map(|(_, i)| *i)
                .collect()
        })
    }

    /// Cuándo llegaron todas las peticiones, de todos los tokens.
    pub fn todas_las_peticiones(&self) -> Vec<Instant> {
        self.con_estado(|e| e.registro.iter().map(|(_, i)| *i).collect())
    }

    /// Los números de los pedidos creados un día (sin los borrados), en orden.
    pub fn pedidos_del_dia(&self, token: &str, dia: Date) -> Vec<i64> {
        self.del_dia(token, dia).into_iter().map(|p| p.id).collect()
    }

    /// Un pedido como lo manda Dropi en la lista (sin su historial), para comparar con lo que se guardó. `None`
    /// si no es del token, todavía no existe o se borró.
    pub fn pedido(&self, token: &str, id: i64) -> Option<Value> {
        self.buscar(token, id).map(|p| p.json(false))
    }

    /// Un pedido completo, como lo manda `GET /myorders/{id}` (con su historial y su dinero).
    pub fn pedido_completo(&self, token: &str, id: i64) -> Option<Value> {
        self.buscar(token, id).map(|p| p.json(true))
    }

    /// Cuenta la petición contra el límite del token. `Err` con los segundos que faltan si se pasó.
    fn contar(&self, token: &str) -> Result<usize, u64> {
        let ahora = Instant::now();
        let ventana = self.ventana;
        self.con_estado(|e| {
            e.registro.push((token.to_owned(), ahora));
            let marcas = e.ventanas.entry(token.to_owned()).or_default();
            while marcas
                .front()
                .is_some_and(|m| ahora.duration_since(*m) >= ventana)
            {
                marcas.pop_front();
            }
            if marcas.len() >= LIMITE_POR_MINUTO {
                let falta = marcas
                    .front()
                    .map_or(ventana, |m| (*m + ventana).saturating_duration_since(ahora));
                return Err(falta.as_secs().max(1));
            }
            marcas.push_back(ahora);
            Ok(LIMITE_POR_MINUTO - marcas.len())
        })
    }

    fn ahora_en(&self, pais: PaisSimulado) -> DateTime {
        pais.zona().to_datetime(self.reloj.ahora())
    }

    /// Los pedidos creados un día, como estaban en el instante del reloj.
    fn del_dia(&self, token: &str, dia: Date) -> Vec<PedidoSimulado> {
        let pais = PaisSimulado::del_token(token);
        let ahora = self.ahora_en(pais);
        if dia < PRIMER_DIA || dia > ahora.date() {
            return Vec::new();
        }
        let semilla_token = huella(&[token.as_bytes()]);
        let (cuantos, por_segundo): (u64, u64) = match comportamiento(token) {
            Comportamiento::Grande => (230, 1),
            Comportamiento::Inestable => (230, POR_SEGUNDO_INESTABLE),
            _ => (
                8 + huella(&[token.as_bytes(), dia.to_string().as_bytes()]) % 25,
                1,
            ),
        };
        let numero_de_dia = i64::from((dia - PRIMER_DIA).get_days());
        let base = i64::try_from(semilla_token % 900 + 100).unwrap_or(100) * 10_000_000;
        let (borrados, cambios) = self.con_estado(|e| {
            let cambios: HashMap<i64, Vec<(&'static str, DateTime)>> = e
                .cambios
                .iter()
                .filter(|((t, _), _)| t == token)
                .map(|((_, id), c)| (*id, c.clone()))
                .collect();
            (e.borrados.clone(), cambios)
        });
        (0..cuantos)
            .filter_map(|i| {
                let id = base + numero_de_dia * 1_000 + i64::try_from(i).ok()?;
                let semilla = huella(&[token.as_bytes(), &id.to_le_bytes()]);
                let segundos = i64::try_from(i / por_segundo * por_segundo * 86_000 / cuantos).ok()? + 60;
                let creado = dia
                    .to_datetime(jiff::civil::Time::midnight())
                    .checked_add(segundos.seconds())
                    .ok()?;
                if creado > ahora || borrados.contains(&(token.to_owned(), id)) {
                    return None;
                }
                let recorrido = recorrido(semilla);
                let a_mano = cambios.get(&id).map_or(&[][..], Vec::as_slice);
                let desde_a_mano = a_mano.first().map(|(_, t)| *t);
                let historial = recorrido
                    .iter()
                    .filter_map(|(estado, horas)| Some((*estado, creado.checked_add(horas.hours()).ok()?)))
                    .filter(|(_, t)| desde_a_mano.is_none_or(|d| *t < d))
                    .chain(a_mano.iter().copied())
                    .filter(|(_, t)| *t <= ahora)
                    .collect();
                Some(PedidoSimulado {
                    id,
                    pais,
                    semilla,
                    creado,
                    historial,
                })
            })
            .collect()
    }

    /// Los pedidos que cumplen un filtro, en orden ascendente de creación. Los creados en el mismo segundo
    /// salen por número, salvo con `sim-inestable-…`: en otro orden en cada petición.
    fn filtrar(&self, token: &str, p: &Parametros, desde: Date, hasta: Date) -> Vec<PedidoSimulado> {
        let por_cambio = p.filter_date_by.as_deref() == Some("FECHA DE CAMBIO DE ESTATUS");
        // Con el filtro de cambios, un pedido de cualquier día anterior que cambió en el rango.
        let primero = if por_cambio {
            desde.saturating_sub(10.days())
        } else {
            desde
        };
        let mut pedidos = Vec::new();
        let mut dia = primero;
        while dia <= hasta {
            pedidos.extend(self.del_dia(token, dia).into_iter().filter(|x| {
                let fecha = if por_cambio {
                    x.cambiado().date()
                } else {
                    x.creado.date()
                };
                (desde..=hasta).contains(&fecha) && p.status.as_deref().is_none_or(|s| x.estado() == s)
            }));
            dia = dia.saturating_add(1.day());
        }
        // Un cambio a mano de un pedido más viejo que la ventana también sale (como en Dropi).
        if por_cambio {
            let viejos: Vec<i64> = self.con_estado(|e| {
                e.cambios
                    .keys()
                    .filter(|(t, _)| t == token)
                    .map(|(_, id)| *id)
                    .collect()
            });
            for id in viejos {
                if let Some(x) = self.buscar(token, id).filter(|x| x.creado.date() < primero)
                    && (desde..=hasta).contains(&x.cambiado().date())
                    && p.status.as_deref().is_none_or(|s| x.estado() == s)
                {
                    pedidos.push(x);
                }
            }
        }
        // El desempate de los inestables cambia con cada petición del token.
        let vuelta = (comportamiento(token) == Comportamiento::Inestable)
            .then(|| self.con_estado(|e| e.registro.iter().filter(|(t, _)| t == token).count()));
        pedidos.sort_by_cached_key(|x| {
            let desempate = vuelta.map_or(0, |v| huella(&[&x.id.to_le_bytes(), &v.to_le_bytes()]));
            (x.creado, desempate, x.id)
        });
        pedidos
    }

    /// El pedido con ese número, si es del token y ya existe.
    fn buscar(&self, token: &str, id: i64) -> Option<PedidoSimulado> {
        let numero_de_dia = (id % 10_000_000) / 1_000;
        let dia = PRIMER_DIA.checked_add(numero_de_dia.days()).ok()?;
        self.del_dia(token, dia).into_iter().find(|p| p.id == id)
    }
}

fn cabeceras_de_limite(restantes: usize) -> HeaderMap {
    let mut cabeceras = HeaderMap::new();
    cabeceras.insert("x-ratelimit-limit", HeaderValue::from(LIMITE_POR_MINUTO));
    cabeceras.insert("x-ratelimit-remaining", HeaderValue::from(restantes));
    cabeceras
}

/// Por qué Dropi no atiende una petición.
#[derive(Debug, Clone, Copy)]
enum Rechazo {
    /// `401 Access denied`: token desconocido o vencido.
    Token,
    /// `429` con los segundos de `Retry-After`.
    Limite(u64),
    /// `500` (con las cabeceras del límite: la petición contó).
    Falla(usize),
}

impl IntoResponse for Rechazo {
    fn into_response(self) -> Response {
        match self {
            Self::Token => (
                StatusCode::UNAUTHORIZED,
                axum::Json(json!({"message": "Access denied"})),
            )
                .into_response(),
            Self::Limite(segundos) => {
                let mut cabeceras = cabeceras_de_limite(0);
                cabeceras.insert("retry-after", HeaderValue::from(segundos));
                (StatusCode::TOO_MANY_REQUESTS, cabeceras, "Too Many Attempts.").into_response()
            }
            Self::Falla(restantes) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                cabeceras_de_limite(restantes),
                "Server Error",
            )
                .into_response(),
        }
    }
}

/// Autenticación y límite, como Dropi. `Ok` con el token y las cabeceras del límite para la respuesta.
fn admitir(sim: &Simulador, cabeceras: &HeaderMap) -> Result<(String, HeaderMap), Rechazo> {
    let token = cabeceras
        .get("dropi-integration-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let comportamiento = comportamiento(&token);
    if matches!(
        comportamiento,
        Comportamiento::Desconocido | Comportamiento::Vencido
    ) {
        return Err(Rechazo::Token);
    }
    let restantes = sim.contar(&token).map_err(Rechazo::Limite)?;
    if comportamiento == Comportamiento::Falla {
        return Err(Rechazo::Falla(restantes));
    }
    Ok((token, cabeceras_de_limite(restantes)))
}

fn error_de_dropi(cabeceras: HeaderMap, estado: u16, mensaje: &str, error: &str) -> Response {
    // Como Dropi: el error llega con HTTP 200.
    let cuerpo = json!({"isSuccess": false, "status": estado, "message": mensaje, "error": error});
    (StatusCode::OK, cabeceras, axum::Json(cuerpo)).into_response()
}

async fn lista(State(sim): State<Simulador>, cabeceras: HeaderMap, Query(p): Query<Parametros>) -> Response {
    let (token, respuesta) = match admitir(&sim, &cabeceras) {
        Ok(admitida) => admitida,
        Err(rechazo) => return rechazo.into_response(),
    };
    let cuantos = p.result_number.unwrap_or(10);
    if cuantos > 100 {
        return error_de_dropi(
            respuesta,
            400,
            "Error getting orders",
            "pageSize can not be greater than 100",
        );
    }
    let fecha = |texto: &Option<String>| texto.as_deref().and_then(|t| t.parse::<Date>().ok());
    let (Some(desde), Some(hasta)) = (fecha(&p.from), fecha(&p.until)) else {
        return error_de_dropi(
            respuesta,
            400,
            "Error getting orders",
            "from and until are required",
        );
    };
    let pedidos: Vec<Value> = sim
        .filtrar(&token, &p, desde, hasta)
        .iter()
        .skip(p.start.unwrap_or(0) as usize)
        .take(cuantos as usize)
        .map(|x| x.json(false))
        .collect();
    let cuerpo = json!({"isSuccess": true, "status": 200, "objects": pedidos});
    (StatusCode::OK, respuesta, axum::Json(cuerpo)).into_response()
}

async fn detalle(State(sim): State<Simulador>, cabeceras: HeaderMap, Path(id): Path<i64>) -> Response {
    let (token, respuesta) = match admitir(&sim, &cabeceras) {
        Ok(admitida) => admitida,
        Err(rechazo) => return rechazo.into_response(),
    };
    match sim.buscar(&token, id) {
        Some(pedido) => {
            let cuerpo = json!({"isSuccess": true, "status": 200, "message": "Order found", "count": 1, "objects": pedido.json(true)});
            (StatusCode::OK, respuesta, axum::Json(cuerpo)).into_response()
        }
        None => error_de_dropi(respuesta, 404, "Order not found", "Order not found"),
    }
}

#[derive(Debug, Deserialize)]
struct CambioDeEstado {
    estado: String,
}

/// `POST /simulador/pedidos/{id}/estado`: no es de Dropi (no cuenta para el límite), pero pide un token del
/// simulador.
async fn cambiar(
    State(sim): State<Simulador>,
    cabeceras: HeaderMap,
    Path(id): Path<i64>,
    axum::Json(cambio): axum::Json<CambioDeEstado>,
) -> Response {
    let token = cabeceras
        .get("dropi-integration-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if matches!(
        comportamiento(token),
        Comportamiento::Desconocido | Comportamiento::Vencido
    ) {
        return Rechazo::Token.into_response();
    }
    if !ESTADOS.contains(&cambio.estado.as_str()) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            axum::Json(json!({"message": "Estado desconocido", "estados": ESTADOS})),
        )
            .into_response();
    }
    if sim.cambiar_estado(token, id, &cambio.estado) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"message": "Order not found"})),
        )
            .into_response()
    }
}

/// La zona de las fechas del simulador (Colombia).
pub fn zona() -> TimeZone {
    ZONA_HORARIA.clone()
}

/// Un instante del simulador a partir de una hora de Colombia (para las pruebas).
pub fn hora_de_colombia(dia: Date, hora: i8, minuto: i8) -> Timestamp {
    ZONA_HORARIA
        .to_ambiguous_timestamp(dia.at(hora, minuto, 0, 0))
        .compatible()
        .unwrap_or(Timestamp::UNIX_EPOCH)
}

#[cfg(test)]
mod pruebas {
    use nucleo::RelojFijo;

    use super::*;

    fn simulador() -> Simulador {
        Simulador::nuevo(Arc::new(RelojFijo(hora_de_colombia(date(2026, 12, 3), 10, 0))))
    }

    fn parametros(desde: &str, hasta: &str, por: &str) -> Parametros {
        Parametros {
            result_number: Some(100),
            start: Some(0),
            from: Some(desde.into()),
            until: Some(hasta.into()),
            filter_date_by: Some(por.into()),
            status: None,
        }
    }

    #[test]
    fn los_pedidos_salen_iguales_cada_vez_y_solo_los_ya_creados() {
        let sim = simulador();
        let hoy = date(2026, 12, 3);
        let ayer = sim.pedidos_del_dia("sim-empresa-a-0001", hoy.yesterday().unwrap());
        assert!((8..=32).contains(&ayer.len()), "{}", ayer.len());
        assert_eq!(
            ayer,
            sim.pedidos_del_dia("sim-empresa-a-0001", hoy.yesterday().unwrap())
        );
        let de_hoy = sim.del_dia("sim-empresa-a-0001", hoy);
        assert!(de_hoy.len() < ayer.len() || de_hoy.iter().all(|p| p.creado.hour() < 10));
        assert!(de_hoy.iter().all(|p| p.creado <= hoy.at(10, 0, 0, 0)));
        assert!(
            sim.del_dia("sim-empresa-a-0001", hoy.tomorrow().unwrap())
                .is_empty()
        );
        assert_ne!(
            ayer,
            sim.pedidos_del_dia("sim-empresa-b-0001", hoy.yesterday().unwrap())
        );
        assert_eq!(
            sim.pedidos_del_dia("sim-grande-0001", hoy.yesterday().unwrap())
                .len(),
            230
        );
        let viejo = &sim.del_dia("sim-empresa-a-0001", date(2026, 11, 1))[0];
        assert_eq!(
            viejo.historial.len(),
            recorrido(viejo.semilla).len(),
            "ya recorrió todo"
        );
        assert_eq!(
            sim.buscar("sim-empresa-a-0001", viejo.id).map(|p| p.id),
            Some(viejo.id)
        );
        assert!(
            sim.buscar("sim-empresa-b-0001", viejo.id).is_none(),
            "no es de otro token"
        );
    }

    #[test]
    fn filtra_por_creacion_o_por_cambio_de_estado_y_borra() {
        let sim = simulador();
        let token = "sim-empresa-a-0001";
        let creados = sim.filtrar(
            token,
            &parametros("2026-12-01", "2026-12-01", "FECHA DE CREADO"),
            date(2026, 12, 1),
            date(2026, 12, 1),
        );
        assert!(creados.iter().all(|p| p.creado.date() == date(2026, 12, 1)));
        let cambios = sim.filtrar(
            token,
            &parametros("2026-12-02", "2026-12-02", "FECHA DE CAMBIO DE ESTATUS"),
            date(2026, 12, 2),
            date(2026, 12, 2),
        );
        assert!(!cambios.is_empty());
        assert!(cambios.iter().all(|p| p.cambiado().date() == date(2026, 12, 2)));
        assert!(
            cambios.iter().any(|p| p.creado.date() < date(2026, 12, 2)),
            "trae pedidos viejos que cambiaron"
        );
        sim.borrar(token, creados[0].id);
        assert!(
            !sim.pedidos_del_dia(token, date(2026, 12, 1))
                .contains(&creados[0].id)
        );
    }

    /// Recorre un día por páginas de 100 avanzando `avance`, con una petición por página. Devuelve los
    /// pedidos distintos que vio.
    fn recorrer(sim: &Simulador, token: &str, dia: &str, avance: usize) -> HashSet<i64> {
        let p = parametros(dia, dia, "FECHA DE CREADO");
        let fecha: Date = dia.parse().unwrap();
        let mut vistos = HashSet::new();
        let mut inicio = 0;
        loop {
            sim.contar(token).unwrap();
            let pagina: Vec<i64> = sim
                .filtrar(token, &p, fecha, fecha)
                .iter()
                .skip(inicio)
                .take(100)
                .map(|x| x.id)
                .collect();
            vistos.extend(&pagina);
            if pagina.len() < 100 {
                return vistos;
            }
            inicio += avance;
        }
    }

    #[test]
    fn la_paginacion_inestable_pierde_pedidos_sin_solapamiento_y_ninguno_con_el() {
        let sim = simulador();
        let token = "sim-inestable-0001";
        let dia = date(2026, 11, 20);
        let todos: HashSet<i64> = sim.pedidos_del_dia(token, dia).into_iter().collect();
        assert_eq!(todos.len(), 230);
        let p = parametros("2026-11-20", "2026-11-20", "FECHA DE CREADO");
        let orden =
            |sim: &Simulador| -> Vec<i64> { sim.filtrar(token, &p, dia, dia).iter().map(|x| x.id).collect() };
        let primero = orden(&sim);
        sim.contar(token).unwrap();
        assert_ne!(
            primero,
            orden(&sim),
            "cada petición cambia el orden de los del mismo segundo"
        );

        // Varios días: sin solapamiento alguno se pierde; con 10 de solapamiento (avance de 90), ninguno.
        let dias = [
            "2026-11-10",
            "2026-11-11",
            "2026-11-12",
            "2026-11-13",
            "2026-11-14",
        ];
        let perdidos: usize = dias
            .iter()
            .map(|d| {
                sim.pedidos_del_dia(token, d.parse().unwrap()).len() - recorrer(&sim, token, d, 100).len()
            })
            .sum();
        assert!(perdidos > 0, "la prueba no muestra la inestabilidad");
        for d in dias {
            assert_eq!(recorrer(&sim, token, d, 90).len(), 230, "{d}");
        }
        let estable = |sim: &Simulador| -> Vec<i64> {
            sim.contar("sim-grande-0001").unwrap();
            sim.filtrar("sim-grande-0001", &p, dia, dia)
                .iter()
                .map(|x| x.id)
                .collect()
        };
        assert_eq!(
            estable(&sim),
            estable(&sim),
            "los demás tokens paginan siempre igual"
        );
    }

    #[test]
    fn cuenta_50_por_minuto_por_token() {
        let sim = simulador();
        for i in 0..50 {
            assert_eq!(sim.contar("sim-a-0000000001"), Ok(49 - i));
        }
        assert!(sim.contar("sim-a-0000000001").is_err());
        assert_eq!(sim.contar("sim-b-0000000001"), Ok(49), "cada token tiene lo suyo");
        assert_eq!(sim.peticiones("sim-a-0000000001").len(), 51);
    }

    #[test]
    fn un_cambio_a_mano_manda_sobre_el_recorrido_y_sale_en_los_cambios_del_dia() {
        let sim = simulador();
        let token = "sim-empresa-a-0001";
        // Uno que se queda pendiente para siempre (recorrido 3), creado hace más de 10 días.
        let viejo = sim
            .del_dia(token, date(2026, 11, 1))
            .into_iter()
            .find(|p| p.estado() == "PENDIENTE CONFIRMACION")
            .unwrap();
        assert!(!sim.cambiar_estado(token, viejo.id, "CONFIRMADO A MEDIAS"));
        assert!(!sim.cambiar_estado("sim-empresa-b-0001", viejo.id, "PENDIENTE"));
        assert!(sim.cambiar_estado(token, viejo.id, "PENDIENTE"));

        let ahora = sim.buscar(token, viejo.id).unwrap();
        assert_eq!(ahora.estado(), "PENDIENTE");
        assert_eq!(ahora.cambiado(), date(2026, 12, 3).at(10, 0, 0, 0));
        assert_eq!(ahora.historial.len(), viejo.historial.len() + 1);
        let hoy = date(2026, 12, 3);
        let cambios = sim.filtrar(
            token,
            &parametros("2026-12-03", "2026-12-03", "FECHA DE CAMBIO DE ESTATUS"),
            hoy,
            hoy,
        );
        assert!(cambios.iter().any(|p| p.id == viejo.id), "sale aunque sea viejo");
        let creados = sim.filtrar(
            token,
            &parametros("2026-12-03", "2026-12-03", "FECHA DE CREADO"),
            hoy,
            hoy,
        );
        assert!(creados.iter().all(|p| p.id != viejo.id));
    }

    #[test]
    fn el_pedido_completo_trae_la_ganancia_de_la_tienda_y_la_lista_solo_el_costo_de_hoy() {
        let sim = simulador();
        let semana: Vec<PedidoSimulado> = (1..=7)
            .flat_map(|d| sim.del_dia("sim-empresa-a-0001", date(2026, 11, d)))
            .collect();
        let mut con_comision = 0;
        let mut sin_recaudo = 0;
        for pedido in &semana {
            let lista = pedido.json(false);
            assert!(
                lista.get("dropshipper_amount_to_win").is_none(),
                "la lista no trae la ganancia"
            );
            assert!(lista["orderdetails"][0].get("supplier_price").is_none());
            let completo = pedido.json(true);
            let total = completo["total_order"].as_f64().unwrap();
            let detalle = &completo["orderdetails"][0];
            let costo = detalle["supplier_price"].as_f64().unwrap();
            assert_eq!(costo, detalle["product"]["sale_price"].as_f64().unwrap());
            assert!(costo > 0.0 && costo < total, "el costo es el 40 % del precio");
            let unidades = detalle["quantity"].as_f64().unwrap();
            let flete = completo["shipping_amount"].as_f64().unwrap();
            let comision = completo["monetary_data"]["wb_comission_amount"]
                .as_f64()
                .unwrap_or(0.0);
            if comision > 0.0 {
                con_comision += 1;
            }
            if completo["rate_type"] == "SIN RECAUDO" {
                sin_recaudo += 1;
            }
            let ganancia = completo["dropshipper_amount_to_win"].as_f64().unwrap();
            assert!(
                (ganancia - (total - costo * unidades - flete - comision)).abs() < 0.01,
                "{completo}"
            );
        }
        assert!(semana.len() > 50);
        assert!(con_comision > 0 && con_comision < semana.len(), "{con_comision}");
        assert!(sin_recaudo < semana.len() / 4, "{sin_recaudo}");
    }

    #[test]
    fn el_pedido_completo_trae_el_texto_de_cada_novedad_y_la_lista_el_de_la_ultima() {
        let sim = simulador();
        let mes: Vec<PedidoSimulado> = (1..=30)
            .flat_map(|d| sim.del_dia("sim-empresa-a-0001", date(2026, 11, d)))
            .collect();
        let mut solucionadas = 0;
        let mut con_dos = 0;
        for pedido in &mes {
            let completo = pedido.json(true);
            let historial = completo["history"].as_array().unwrap();
            let textos: Vec<&str> = historial
                .iter()
                .filter(|h| h["status"] == "NOVEDAD")
                .map(|h| h["novedad_servientrega"].as_str().unwrap())
                .collect();
            assert!(
                historial
                    .iter()
                    .filter(|h| h["status"] != "NOVEDAD")
                    .all(|h| h["novedad_servientrega"].is_null())
            );
            let lista = pedido.json(false);
            assert_eq!(
                lista["novedad_servientrega"].as_str(),
                textos.last().copied(),
                "{lista}"
            );
            assert!(textos.iter().all(|t| NOVEDADES.contains(t)));
            if historial.iter().any(|h| h["status"] == "NOVEDAD SOLUCIONADA") {
                solucionadas += 1;
            }
            if textos.len() == 2 {
                con_dos += 1;
            }
        }
        assert!(solucionadas > 0 && con_dos > 0, "{solucionadas} {con_dos}");
    }

    #[test]
    fn una_cuenta_de_guatemala_trae_su_hora_quetzales_con_centavos_y_celulares_de_8_digitos() {
        let sim = simulador();
        let hoy = date(2026, 12, 3);
        // Las 10:00 de Colombia son las 9:00 de Guatemala.
        assert_eq!(sim.ahora_en(PaisSimulado::Guatemala), hoy.at(9, 0, 0, 0));
        let pedidos = sim.del_dia("sim-gt-tienda-0001", hoy);
        assert!(!pedidos.is_empty());
        assert!(pedidos.iter().all(|p| p.creado <= hoy.at(9, 0, 0, 0)));
        for pedido in &pedidos {
            let json = pedido.json(false);
            assert_eq!(json["phone"].as_str().unwrap().len(), 8, "{json}");
            assert!(
                LUGARES_GT
                    .iter()
                    .any(|(d, c)| json["state"] == *d && json["city"] == *c)
            );
            assert!(TRANSPORTADORAS_GT.contains(&json["shipping_company"].as_str().unwrap()));
            let flete = json["shipping_amount"].as_f64().unwrap();
            assert!((30.0..39.0).contains(&flete), "{flete}");
            assert_eq!(flete, (flete * 100.0).round() / 100.0, "con centavos: {flete}");
        }
        let colombia = sim.del_dia("sim-empresa-a-0001", hoy)[0].json(false);
        assert_eq!(colombia["phone"].as_str().unwrap().len(), 10);
        let semana = (1..=7).flat_map(|d| sim.del_dia("sim-gt-tienda-0001", date(2026, 11, d)));
        assert!(
            semana
                .map(|p| p.json(false))
                .all(|j| !j["dir"].as_str().unwrap().contains("OFICINA")),
            "en Guatemala no se reclama en oficina"
        );
    }

    #[test]
    fn algunos_pedidos_de_colombia_se_reclaman_en_una_oficina_de_su_ciudad() {
        let sim = simulador();
        let pedidos: Vec<Value> = (1..=14)
            .flat_map(|d| sim.del_dia("sim-empresa-a-0001", date(2026, 11, d)))
            .map(|p| p.json(false))
            .collect();
        let en_oficina: Vec<&Value> = pedidos
            .iter()
            .filter(|j| j["dir"].as_str().unwrap().starts_with("RECLAMA EN OFICINA - "))
            .collect();
        let parte = en_oficina.len() * 100 / pedidos.len();
        assert!(
            (10..=30).contains(&parte),
            "{parte} % de {} pedidos",
            pedidos.len()
        );
        for j in &en_oficina {
            let lugar = LUGARES
                .iter()
                .position(|(d, c)| j["state"] == *d && j["city"] == *c)
                .unwrap();
            let oficina = j["dir"]
                .as_str()
                .unwrap()
                .trim_start_matches("RECLAMA EN OFICINA - ");
            assert!(OFICINAS[lugar].contains(&oficina), "{j}");
        }
        let mut distintas: Vec<&str> = en_oficina.iter().map(|j| j["dir"].as_str().unwrap()).collect();
        distintas.sort_unstable();
        distintas.dedup();
        assert!(
            distintas.len() < en_oficina.len(),
            "hay direcciones repetidas: se pueden proponer"
        );
    }
}
