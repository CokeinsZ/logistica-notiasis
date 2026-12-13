//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traduce entre HTTP y los
//! casos de uso: sin reglas de negocio.
//!
//! - `mi_dia`: `GET /mi-dia` y `GET /por-pasar-a-dropi`.
//! - `gestiones`: `POST /pedidos/{id}/gestiones`, `DELETE /gestiones/{id}`, `POST /pedidos/{id}/anticipos` y
//!   `DELETE /anticipos/{id}`.
//! - `ficha`: `GET /pedidos/{id}/gestion` (con la línea de tiempo) y `GET /pedidos/{id}/whatsapp`.
//! - `notas`: `POST /pedidos/{id}/notas`, `DELETE /notas/{id}` y las etiquetas (`/etiquetas`).
//! - `motivos`: los motivos de cancelación (`/motivos`, fase 8).
//! - `reparto`: `GET`, `POST` y `DELETE /reparto`, `PUT /reparto/carteras/{usuario}`, `POST` y
//!   `DELETE /pedidos/{id}/toma` y `PUT /pedidos/{id}/asignacion` (fase 8).
//! - `seguimiento`: `GET /seguimiento` y `POST /pedidos/{id}/seguimientos` (novedades y oficina, fase 8).
//!
//! Los datos del cliente y los valores salen según la [`Vista`] de quien pregunta: `null` si no los ve.

mod ficha;
mod gestiones;
mod mi_dia;
mod motivos;
mod notas;
mod reparto;
mod seguimiento;

use std::collections::HashMap;
use std::sync::Arc;

use nucleo::IdUsuario;
use plataforma::base_datos::UnidadDeTrabajo;
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::puertos::{Anticipo, Comprobante, Nota};
use crate::aplicacion::{CasosDeUso, Vista};
use crate::dominio::alertas::Alertas;
use crate::dominio::asignacion::{Asignacion, Cuenta};
use crate::dominio::precio::AlertaDePrecio;
use crate::dominio::{Color, EstadoDeGestion, Gestion, Pedido};

pub(crate) type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI: las dos salen de la misma lista. Cada `routes!` junta solo
/// los métodos de una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(mi_dia::mi_dia))
        .routes(routes!(mi_dia::por_pasar))
        .routes(routes!(gestiones::registrar))
        .routes(routes!(gestiones::anular))
        .routes(routes!(gestiones::registrar_anticipo))
        .routes(routes!(gestiones::anular_anticipo))
        .routes(routes!(ficha::ficha))
        .routes(routes!(ficha::whatsapp))
        .routes(routes!(notas::agregar))
        .routes(routes!(notas::borrar))
        .routes(routes!(notas::etiquetas, notas::crear_etiqueta))
        .routes(routes!(notas::editar_etiqueta, notas::borrar_etiqueta))
        .routes(routes!(motivos::motivos, motivos::crear_motivo))
        .routes(routes!(motivos::editar_motivo, motivos::borrar_motivo))
        .routes(routes!(
            reparto::reparto,
            reparto::repartir,
            reparto::quitar_reparto
        ))
        .routes(routes!(reparto::guardar_cartera))
        .routes(routes!(reparto::tomar, reparto::soltar))
        .routes(routes!(reparto::asignar))
        .routes(routes!(seguimiento::seguimiento))
        .routes(routes!(seguimiento::registrar_seguimiento))
}

#[derive(OpenApi)]
#[openapi(tags((name = "gestion", description = "Mi día: gestiones, notas con etiquetas, los motivos de cancelación, la ficha de gestión con su línea de tiempo, el WhatsApp, anticipos, la bandeja «Por pasar a Dropi», quién trabaja cada pedido (carteras, toma, reparto y asignación a mano) y el seguimiento de novedades y oficina")))]
struct Documentacion;

/// El nombre de una persona, o vacío si ya no se conoce.
fn nombre(nombres: &HashMap<IdUsuario, String>, usuario: IdUsuario) -> String {
    nombres.get(&usuario).cloned().unwrap_or_default()
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PersonaRespuesta {
    id: i64,
    nombre: String,
}

impl PersonaRespuesta {
    fn de((usuario, nombre): (IdUsuario, String)) -> Self {
        Self {
            id: usuario.valor(),
            nombre,
        }
    }
}

/// Una cuenta de pedidos de la empresa (una por cuenta de Dropi).
#[derive(Serialize, ToSchema)]
pub(crate) struct CuentaDePedidosRespuesta {
    id: i64,
    nombre: String,
    #[schema(example = "CO")]
    pais: String,
}

impl From<Cuenta> for CuentaDePedidosRespuesta {
    fn from(c: Cuenta) -> Self {
        Self {
            id: c.id,
            nombre: c.nombre,
            pais: c.pais,
        }
    }
}

/// Quién tiene un pedido pendiente: lo está gestionando (`toma`, vence sola), se lo repartieron (`reparto`) o se lo
/// dio un administrador (`manual`).
#[derive(Serialize, ToSchema)]
pub(crate) struct AsignacionRespuesta {
    usuario_id: i64,
    usuario: String,
    /// `toma`, `reparto` o `manual`.
    #[schema(example = "toma")]
    origen: &'static str,
    /// RFC 3339.
    asignada_en: String,
    /// RFC 3339; solo la toma.
    vence_en: Option<String>,
}

impl AsignacionRespuesta {
    fn de(a: Asignacion, nombres: &HashMap<IdUsuario, String>) -> Self {
        Self {
            usuario_id: a.usuario.valor(),
            usuario: nombre(nombres, a.usuario),
            origen: a.origen.clave(),
            asignada_en: a.asignada_en.to_string(),
            vence_en: a.vence_en.map(|v| v.to_string()),
        }
    }
}

/// Un producto del pedido como llegó del origen.
#[derive(Serialize, ToSchema)]
pub(crate) struct LineaGestionRespuesta {
    /// El producto del catálogo, si se reconoció.
    producto_id: Option<i64>,
    nombre: String,
    cantidad: u32,
}

/// Lo que se ve de un pedido al gestionarlo. Los datos del cliente y el total son `null` para quien no los ve.
#[derive(Serialize, ToSchema)]
pub(crate) struct PedidoGestionRespuesta {
    id: i64,
    /// El número en el origen (el que se busca en dropi.co).
    id_externo: i64,
    /// RFC 3339.
    creado_en: String,
    /// El día de la creación en la zona de la empresa.
    fecha_creacion: String,
    /// El estado en el origen.
    estado: String,
    grupo: String,
    retirado: bool,
    /// El cliente reconocido por su celular (CLI-01), para sus marcas (CLI-04); `null` para quien no ve clientes.
    cliente_id: Option<i64>,
    nombre_cliente: Option<String>,
    telefono: Option<String>,
    direccion: Option<String>,
    departamento: String,
    ciudad: String,
    transportadora: String,
    guia: Option<String>,
    moneda: String,
    total: Option<i64>,
    /// Las notas que trajo el pedido del origen.
    notas_origen: Option<String>,
    /// GES-18 · Lo que reportó la transportadora, mientras está en novedad (dato personal: `null` para quien no
    /// ve clientes).
    #[schema(example = "No contesta Cliente")]
    novedad: Option<String>,
    /// «2 x CREMA FACIAL + 1 x SERUM».
    productos: String,
    lineas: Vec<LineaGestionRespuesta>,
}

impl PedidoGestionRespuesta {
    fn de(p: Pedido, vista: Vista) -> Self {
        Self {
            novedad: p.novedad_vigente().filter(|_| vista.clientes).map(str::to_owned),
            productos: p.productos_con_cantidad(),
            id: p.id,
            id_externo: p.id_externo,
            creado_en: p.creado_en.to_string(),
            fecha_creacion: p.fecha_creacion.to_string(),
            estado: p.estado,
            grupo: p.grupo,
            retirado: p.retirado,
            cliente_id: p.cliente_id.filter(|_| vista.clientes),
            nombre_cliente: vista.clientes.then_some(p.nombre_cliente),
            telefono: vista.clientes.then_some(p.telefono),
            direccion: vista.clientes.then_some(p.direccion),
            departamento: p.departamento,
            ciudad: p.ciudad,
            transportadora: p.transportadora,
            guia: p.guia,
            moneda: p.moneda,
            total: vista.valores.then_some(p.total),
            notas_origen: vista.clientes.then_some(p.notas_origen).flatten(),
            lineas: p
                .lineas
                .into_iter()
                .map(|l| LineaGestionRespuesta {
                    producto_id: l.producto,
                    nombre: l.nombre,
                    cantidad: l.cantidad,
                })
                .collect(),
        }
    }
}

/// Una gestión: un aviso, un programado o una marca.
#[derive(Serialize, ToSchema)]
pub(crate) struct GestionRespuesta {
    id: i64,
    pedido_id: i64,
    /// `aviso_1`, `aviso_2`, `programado`, `confirmado` o `cancelado`.
    #[schema(example = "aviso_1")]
    resultado: &'static str,
    usuario_id: i64,
    /// El nombre de quien la registró.
    usuario: String,
    /// RFC 3339.
    registrada_en: String,
    /// El día y la hora en la zona de la empresa.
    fecha: String,
    #[schema(example = "09:41")]
    hora: String,
    programada_para: Option<String>,
    esperando_anticipo: bool,
    nota: Option<String>,
    /// Solo en un cancelado: por qué se canceló (CFG-04).
    motivo_id: Option<i64>,
    #[schema(example = "Ya no lo quiere")]
    motivo: Option<String>,
}

impl GestionRespuesta {
    fn de(g: Gestion, nombres: &HashMap<IdUsuario, String>) -> Self {
        Self {
            id: g.id,
            pedido_id: g.pedido,
            resultado: g.resultado.clave(),
            usuario_id: g.usuario.valor(),
            usuario: nombre(nombres, g.usuario),
            registrada_en: g.registrada_en.to_string(),
            fecha: g.fecha.to_string(),
            hora: g.hora.strftime("%H:%M").to_string(),
            programada_para: g.programada_para.map(|d| d.to_string()),
            esperando_anticipo: g.esperando_anticipo,
            nota: g.nota,
            motivo_id: g.motivo.as_ref().map(|(id, _)| *id),
            motivo: g.motivo.map(|(_, nombre)| nombre),
        }
    }
}

/// En qué va un pedido según sus gestiones vigentes.
#[derive(Serialize, ToSchema)]
pub(crate) struct EstadoGestionRespuesta {
    /// Cuántas gestiones vigentes tiene.
    gestiones: usize,
    /// El último aviso que se le dio: 0, 1 o 2.
    aviso: u8,
    /// El aviso que sigue (`aviso_1` o `aviso_2`); `null` después del 2.
    siguiente_aviso: Option<&'static str>,
    esperando_anticipo: bool,
    programada_para: Option<String>,
    /// Alguien lo trabajó hoy.
    hecha_hoy: bool,
    /// La última gestión si es una marca: espera que Dropi lo refleje.
    marca: Option<GestionRespuesta>,
    ultima: Option<GestionRespuesta>,
}

impl EstadoGestionRespuesta {
    fn de(e: EstadoDeGestion, nombres: &HashMap<IdUsuario, String>) -> Self {
        Self {
            gestiones: e.gestiones,
            aviso: e.aviso,
            siguiente_aviso: e.siguiente_aviso().map(|r| r.clave()),
            esperando_anticipo: e.esperando_anticipo,
            programada_para: e.programada_para.map(|d| d.to_string()),
            hecha_hoy: e.hecha_hoy,
            marca: e.marca.map(|g| GestionRespuesta::de(g, nombres)),
            ultima: e.ultima.map(|g| GestionRespuesta::de(g, nombres)),
        }
    }
}

/// GES-13 · Lo cobrado no es lo que dice el catálogo.
#[derive(Serialize, ToSchema)]
pub(crate) struct AlertaPrecioRespuesta {
    cobrado: i64,
    esperado: i64,
    #[schema(example = "2 x CREMA FACIAL + 1 x SERUM")]
    detalle: String,
}

impl From<AlertaDePrecio> for AlertaPrecioRespuesta {
    fn from(a: AlertaDePrecio) -> Self {
        Self {
            cobrado: a.cobrado,
            esperado: a.esperado,
            detalle: a.detalle,
        }
    }
}

/// GES-14 · Otro pedido del cliente que todavía no termina.
#[derive(Serialize, ToSchema)]
pub(crate) struct OtroPedidoActivoRespuesta {
    id: i64,
    id_externo: i64,
    /// La clave de su grupo (`pendiente_confirmacion`, `en_camino`…).
    grupo: String,
}

/// GES-14 · Los demás pedidos del cliente, si alguno terminó devuelto o cancelado.
#[derive(Serialize, ToSchema)]
pub(crate) struct HistorialDeDevolucionesRespuesta {
    pedidos: u32,
    devoluciones: u32,
    cancelados: u32,
}

/// CLI-04 · Una marca vigente del cliente.
#[derive(Serialize, ToSchema)]
pub(crate) struct MarcaEnAlertaRespuesta {
    /// `requiere_anticipo`, `no_despachar`, `fraude` o `preferente`.
    tipo: &'static str,
    motivo: String,
}

/// GES-14 · Las alertas encendidas en los ajustes que aplican al pedido, y las marcas de su cliente (salen siempre).
/// Las del cliente, solo para quien lo ve.
#[derive(Serialize, ToSchema, Default)]
pub(crate) struct AlertasDelPedidoRespuesta {
    direccion_incompleta: bool,
    /// Los demás pedidos activos del cliente, del más nuevo al más viejo.
    otros_pedidos: Vec<OtroPedidoActivoRespuesta>,
    historial: Option<HistorialDeDevolucionesRespuesta>,
    /// Las unidades del pedido, si son la cantidad inusual o más.
    unidades: Option<u32>,
    marcas: Vec<MarcaEnAlertaRespuesta>,
}

impl From<Alertas> for AlertasDelPedidoRespuesta {
    fn from(a: Alertas) -> Self {
        Self {
            direccion_incompleta: a.direccion_incompleta,
            otros_pedidos: a
                .otros_activos
                .into_iter()
                .map(|p| OtroPedidoActivoRespuesta {
                    id: p.id,
                    id_externo: p.id_externo,
                    grupo: p.grupo,
                })
                .collect(),
            historial: a.historial.map(|h| HistorialDeDevolucionesRespuesta {
                pedidos: h.pedidos,
                devoluciones: h.devoluciones,
                cancelados: h.cancelados,
            }),
            unidades: a.unidades,
            marcas: a
                .marcas
                .into_iter()
                .map(|m| MarcaEnAlertaRespuesta {
                    tipo: m.tipo,
                    motivo: m.motivo,
                })
                .collect(),
        }
    }
}

/// El semáforo: `dia_1` (verde, creado hoy), `dia_2` (amarillo) o `dia_3` (rojo, antier o antes).
fn color(c: Color) -> &'static str {
    c.clave()
}

#[derive(Serialize, ToSchema)]
pub(crate) struct EtiquetaDeNotaRespuesta {
    id: i64,
    nombre: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct NotaRespuesta {
    id: i64,
    pedido_id: i64,
    usuario_id: i64,
    usuario: String,
    texto: Option<String>,
    etiquetas: Vec<EtiquetaDeNotaRespuesta>,
    /// El estado del pedido en el origen cuando se escribió.
    estado: Option<String>,
    /// RFC 3339.
    creada_en: String,
}

impl NotaRespuesta {
    fn de(n: Nota, estado: Option<String>, nombres: &HashMap<IdUsuario, String>) -> Self {
        Self {
            id: n.id,
            pedido_id: n.pedido,
            usuario_id: n.usuario.valor(),
            usuario: nombre(nombres, n.usuario),
            texto: n.texto,
            etiquetas: n
                .etiquetas
                .into_iter()
                .map(|(id, nombre)| EtiquetaDeNotaRespuesta { id, nombre })
                .collect(),
            estado,
            creada_en: n.creada_en.to_string(),
        }
    }
}

/// El comprobante de un anticipo, con un enlace firmado que sirve por una hora.
#[derive(Serialize, ToSchema)]
pub(crate) struct ComprobanteRespuesta {
    #[schema(example = "image/jpeg")]
    tipo: String,
    nombre: Option<String>,
    url: String,
}

impl From<Comprobante> for ComprobanteRespuesta {
    fn from(c: Comprobante) -> Self {
        Self {
            tipo: c.tipo,
            nombre: c.nombre,
            url: c.url,
        }
    }
}

/// Un anticipo recibido. `monto` es `null` para quien no ve valores.
#[derive(Serialize, ToSchema)]
pub(crate) struct AnticipoRespuesta {
    id: i64,
    pedido_id: i64,
    monto: Option<i64>,
    /// `nequi`, `daviplata`, `bancolombia`, `transferencia`, `efectivo` u `otro`.
    #[schema(example = "nequi")]
    medio: &'static str,
    referencia: Option<String>,
    comprobante_id: Option<i64>,
    /// Solo en el anticipo vigente de la ficha.
    comprobante: Option<ComprobanteRespuesta>,
    registrado_por_id: i64,
    registrado_por: String,
    /// RFC 3339.
    registrado_en: String,
    anulado_por_id: Option<i64>,
    anulado_por: Option<String>,
    anulado_en: Option<String>,
}

impl AnticipoRespuesta {
    fn de(
        a: Anticipo,
        comprobante: Option<Comprobante>,
        vista: Vista,
        nombres: &HashMap<IdUsuario, String>,
    ) -> Self {
        Self {
            id: a.id,
            pedido_id: a.pedido,
            monto: vista.valores.then_some(a.datos.monto),
            medio: a.datos.medio.clave(),
            referencia: a.datos.referencia,
            comprobante_id: a.datos.comprobante,
            comprobante: comprobante.map(Into::into),
            registrado_por_id: a.registrado_por.valor(),
            registrado_por: nombre(nombres, a.registrado_por),
            registrado_en: a.registrado_en.to_string(),
            anulado_por_id: a.anulado.map(|(u, _)| u.valor()),
            anulado_por: a.anulado.map(|(u, _)| nombre(nombres, u)),
            anulado_en: a.anulado.map(|(_, en)| en.to_string()),
        }
    }
}
