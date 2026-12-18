//! Lo de la gestión en la ficha del pedido, con su línea de tiempo (GES-11, GES-13, GES-17), su seguimiento
//! (GES-18, GES-19) y las oficinas de su ciudad (ENV-08), y el WhatsApp (NOT-02, NOT-03; también el de novedades y
//! oficina).

use axum::Json;
use axum::extract::State;
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::seguimiento::{GestionSeguimientoRespuesta, SeguimientoDelPedidoRespuesta};
use super::{
    AlertaPrecioRespuesta, AlertasDelPedidoRespuesta, AnticipoRespuesta, AsignacionRespuesta, Estado,
    EstadoGestionRespuesta, GestionRespuesta, NotaRespuesta, PedidoGestionRespuesta, PersonaRespuesta, color,
    nombre,
};
use crate::aplicacion::ErrorGestion;
use crate::aplicacion::ficha::{ConsultaWhatsApp as Para, Suceso};
use crate::aplicacion::puertos::{Atribucion, CambioDeEstado, OficinaSugerida};
use crate::dominio::recomendada::RecomendacionDelPedido;
use crate::dominio::seguimiento::Proceso;

#[derive(Serialize, ToSchema)]
pub(crate) struct PrecioRespuesta {
    cantidad: u32,
    precio: i64,
}

/// Un producto del catálogo que está en el pedido. Los precios son `null` para quien no ve valores.
#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoGestionRespuesta {
    id: i64,
    nombre: String,
    especificaciones: Option<String>,
    activo: bool,
    proveedor: Option<String>,
    ciudad_bodega: Option<String>,
    /// Los vigentes hoy, de menor a mayor cantidad.
    precios: Option<Vec<PrecioRespuesta>>,
}

/// A quién se atribuyó una salida de pendiente: `usuario_id` `null` es «sin marcar».
#[derive(Serialize, ToSchema)]
pub(crate) struct AtribucionRespuesta {
    /// Lo que hizo Dropi: `confirmado` o `cancelado`.
    resultado: &'static str,
    usuario_id: Option<i64>,
    usuario: Option<String>,
    gestion_id: Option<i64>,
}

/// Un cambio de grupo que trajo la sincronización.
#[derive(Serialize, ToSchema)]
pub(crate) struct CambioRespuesta {
    /// El estado en el origen.
    estado: String,
    grupo: String,
    grupo_anterior: Option<String>,
    /// Solo en las salidas de pendiente.
    atribucion: Option<AtribucionRespuesta>,
}

/// ENV-08 · Una oficina de la empresa en la ciudad del cliente.
#[derive(Serialize, ToSchema)]
pub(crate) struct OficinaSugeridaRespuesta {
    id: i64,
    /// Como se copia en Dropi.
    #[schema(example = "RECLAMA EN OFICINA - AGE/MEDELLIN/ANT/COL/CR 50 50 10")]
    direccion: String,
    ciudad: String,
    departamento: String,
    transportadora: Option<String>,
    /// Es de la transportadora del pedido (salen primero).
    del_pedido: bool,
    nota: Option<String>,
}

/// ENV-12 · Lo que la empresa recomienda para un pedido en su ciudad.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct RecomendadaDelPedidoRespuesta {
    /// La ciudad como la escribió la empresa.
    #[schema(example = "Medellín")]
    ciudad: String,
    /// Primero las de los productos del pedido que van con otra transportadora en esa ciudad; al final, la de la
    /// ciudad si algo del pedido va con ella.
    lineas: Vec<LineaRecomendadaRespuesta>,
    /// Todo el pedido va con una transportadora y la que tiene en Dropi no es esa ni su alterna.
    otra_en_dropi: bool,
}

/// Una transportadora recomendada para todo el pedido o para algunos de sus productos.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct LineaRecomendadaRespuesta {
    /// Los nombres de los productos del pedido que van con ella; `null`: la de la ciudad (los demás).
    productos: Option<Vec<String>>,
    #[schema(example = "TCC")]
    transportadora: String,
    alterna: Option<String>,
    nota: Option<String>,
}

impl From<RecomendacionDelPedido> for RecomendadaDelPedidoRespuesta {
    fn from(r: RecomendacionDelPedido) -> Self {
        Self {
            ciudad: r.ciudad,
            lineas: r
                .lineas
                .into_iter()
                .map(|(productos, recomendada)| LineaRecomendadaRespuesta {
                    productos,
                    transportadora: recomendada.transportadora.nombre,
                    alterna: recomendada.alterna.map(|a| a.nombre),
                    nota: recomendada.nota,
                })
                .collect(),
            otra_en_dropi: r.otra_en_dropi,
        }
    }
}

impl From<OficinaSugerida> for OficinaSugeridaRespuesta {
    fn from(o: OficinaSugerida) -> Self {
        Self {
            id: o.id,
            direccion: o.direccion,
            ciudad: o.ciudad,
            departamento: o.departamento,
            transportadora: o.transportadora,
            del_pedido: o.del_pedido,
            nota: o.nota,
        }
    }
}

/// Algo que pasó con el pedido. Según `tipo` viene `gestion`, `seguimiento`, `nota`, `cambio` o `anticipo`.
#[derive(Serialize, ToSchema)]
pub(crate) struct SucesoRespuesta {
    /// `gestion`, `seguimiento` (de una novedad u oficina), `nota`, `cambio`, `anticipo_registrado` o
    /// `anticipo_anulado`.
    #[schema(example = "gestion")]
    tipo: &'static str,
    /// RFC 3339.
    en: String,
    gestion: Option<GestionRespuesta>,
    seguimiento: Option<GestionSeguimientoRespuesta>,
    nota: Option<NotaRespuesta>,
    cambio: Option<CambioRespuesta>,
    anticipo: Option<AnticipoRespuesta>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct FichaGestionRespuesta {
    pedido: PedidoGestionRespuesta,
    /// El día de la empresa.
    hoy: String,
    estado: EstadoGestionRespuesta,
    /// El semáforo (`dia_1`, `dia_2`, `dia_3`), si está pendiente.
    color: Option<&'static str>,
    dias: Option<i32>,
    /// Se le pueden registrar avisos y marcas.
    se_puede_gestionar: bool,
    /// Dropi lo sacó de pendiente hace poco sin marca: todavía se puede marcar.
    se_puede_marcar_tarde: bool,
    alerta_precio: Option<AlertaPrecioRespuesta>,
    /// GES-14 · Las demás alertas; las del cliente, solo para quien lo ve.
    alertas: AlertasDelPedidoRespuesta,
    productos: Vec<ProductoGestionRespuesta>,
    /// El vigente, con su comprobante.
    anticipo: Option<AnticipoRespuesta>,
    /// De lo más nuevo a lo más viejo.
    linea_de_tiempo: Vec<SucesoRespuesta>,
    /// El anticipo que se pide (ajustes); `null` para quien no ve valores.
    monto_anticipo: Option<i64>,
    /// Quién lo tiene, si está pendiente: tomado, repartido o asignado a mano.
    asignacion: Option<AsignacionRespuesta>,
    /// A quiénes se lo puede dar un administrador (quienes confirman), si está pendiente; vacío para los demás.
    asignables: Vec<PersonaRespuesta>,
    /// GES-18 y GES-19 · Su seguimiento, si está en novedad o en oficina.
    seguimiento: Option<SeguimientoDelPedidoRespuesta>,
    /// Se le pueden registrar gestiones de seguimiento (está en novedad u oficina y quien pregunta lo sigue).
    se_puede_seguir: bool,
    /// ENV-08 · Las oficinas de la empresa en la ciudad del cliente: primero las de su transportadora.
    oficinas: Vec<OficinaSugeridaRespuesta>,
    /// ENV-12 · La transportadora que la empresa recomienda para el pedido; `null` si no recomienda ninguna
    /// en su ciudad.
    recomendada: Option<RecomendadaDelPedidoRespuesta>,
}

/// Lo de la gestión de un pedido (GES-11): su estado, el semáforo, la alerta de precio, los productos del
/// catálogo, el anticipo vigente y la línea de tiempo (gestiones, notas, cambios de Dropi con su atribución y
/// anticipos). Pide `gestionar_pedidos` o `ver_pedidos`.
#[utoipa::path(get, path = "/pedidos/{id}/gestion", tag = "gestion", params(("id" = i64, Path)),
    responses((status = 200, description = "Correcto", body = FichaGestionRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` ni `ver_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (pedido_no_encontrado)", content_type = "application/problem+json")))]
pub(crate) async fn ficha(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(pedido): Ruta<i64>,
) -> Result<Json<FichaGestionRespuesta>, ErrorHttp> {
    let f = casos.ficha(&actor, pedido).await?;
    let vista = f.vista;
    let nombres = &f.nombres;
    let atribucion = |a: Atribucion| AtribucionRespuesta {
        resultado: a.resultado.clave(),
        usuario_id: a.marca.map(|(u, _)| u.valor()),
        usuario: a.marca.map(|(u, _)| nombre(nombres, u)),
        gestion_id: a.marca.map(|(_, g)| g),
    };
    let cambio = |c: CambioDeEstado, a: Option<Atribucion>| CambioRespuesta {
        estado: c.estado,
        grupo: c.grupo,
        grupo_anterior: c.grupo_anterior,
        atribucion: a.map(atribucion),
    };
    let linea_de_tiempo = f
        .linea_de_tiempo
        .into_iter()
        .map(|s| {
            let en = s.en().to_string();
            let mut r = SucesoRespuesta {
                tipo: "gestion",
                en,
                gestion: None,
                seguimiento: None,
                nota: None,
                cambio: None,
                anticipo: None,
            };
            match s {
                Suceso::Gestion(g) => r.gestion = Some(GestionRespuesta::de(g, nombres)),
                Suceso::Seguimiento(g) => {
                    r.tipo = "seguimiento";
                    r.seguimiento = Some(GestionSeguimientoRespuesta::de(g, nombres));
                }
                Suceso::Nota(n, estado) => {
                    r.tipo = "nota";
                    r.nota = Some(NotaRespuesta::de(n, estado, nombres));
                }
                Suceso::Cambio(c, a) => {
                    r.tipo = "cambio";
                    r.cambio = Some(cambio(c, a));
                }
                Suceso::AnticipoRegistrado(a) => {
                    r.tipo = "anticipo_registrado";
                    r.anticipo = Some(AnticipoRespuesta::de(a, None, vista, nombres));
                }
                Suceso::AnticipoAnulado(a) => {
                    r.tipo = "anticipo_anulado";
                    r.anticipo = Some(AnticipoRespuesta::de(a, None, vista, nombres));
                }
            }
            r
        })
        .collect();
    Ok(Json(FichaGestionRespuesta {
        hoy: f.hoy.to_string(),
        estado: EstadoGestionRespuesta::de(f.estado, nombres),
        color: f.color.map(|(c, _)| color(c)),
        dias: f.color.map(|(_, d)| d),
        se_puede_gestionar: f.se_puede_gestionar,
        se_puede_marcar_tarde: f.se_puede_marcar_tarde,
        alerta_precio: f.alerta_precio.map(Into::into),
        alertas: f.alertas.into(),
        productos: f
            .productos
            .into_iter()
            .map(|p| ProductoGestionRespuesta {
                id: p.id,
                nombre: p.nombre,
                especificaciones: p.especificaciones,
                activo: p.activo,
                proveedor: p.proveedor,
                ciudad_bodega: p.ciudad_bodega,
                precios: vista.valores.then(|| {
                    p.precios
                        .into_iter()
                        .map(|(cantidad, precio)| PrecioRespuesta { cantidad, precio })
                        .collect()
                }),
            })
            .collect(),
        anticipo: f
            .anticipo
            .map(|(a, comprobante)| AnticipoRespuesta::de(a, comprobante, vista, nombres)),
        linea_de_tiempo,
        monto_anticipo: vista.valores.then_some(f.monto_anticipo),
        asignacion: f.asignacion.map(|a| AsignacionRespuesta::de(a, nombres)),
        asignables: f.asignables.into_iter().map(PersonaRespuesta::de).collect(),
        seguimiento: f.seguimiento.map(|s| {
            SeguimientoDelPedidoRespuesta::de(s.proceso, s.desde, s.color, s.turno, s.estado, nombres)
        }),
        se_puede_seguir: f.se_puede_seguir,
        oficinas: f.oficinas.into_iter().map(Into::into).collect(),
        recomendada: f.recomendada.map(Into::into),
        pedido: PedidoGestionRespuesta::de(f.pedido, vista),
    }))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct ConsultaWhatsApp {
    /// 1 o 2: el aviso que se va a guardar (por defecto, el último que tiene el pedido).
    aviso: Option<u8>,
    /// Se espera anticipo (por defecto, lo que dice su última gestión).
    anticipo: Option<bool>,
    /// GES-18 y GES-19 · `novedad` u `oficina`: las plantillas de ese proceso (pide `gestionar_seguimiento`). Sin
    /// él, las de confirmación.
    proceso: Option<String>,
    /// GES-19 · La oficina para `{oficina}` (una de `oficinas` de la ficha). Sin ella, la primera de la ciudad.
    oficina: Option<i64>,
}

/// Una plantilla rellena con los datos del pedido.
#[derive(Serialize, ToSchema)]
pub(crate) struct MensajeRespuesta {
    plantilla_id: i64,
    nombre: String,
    /// Con las variables rellenas. Si dice `{datos}`, ahí van las líneas de los datos marcados; si no, van al
    /// final después de una línea en blanco. NOT-11 · `{precio_2}`… son los precios por cantidad de hoy del
    /// producto del pedido (en una plantilla de productos, de los suyos) y `{precios}`, todos en varias líneas.
    #[schema(example = "Hola Laura, recibimos tu pedido:\n{datos}\n¿Lo confirmas?")]
    texto: String,
    /// NOT-10 · Las claves de los datos que salen marcados (de `datos` en la respuesta).
    #[schema(example = json!(["detalle", "valor", "direccion"]))]
    datos: Vec<String>,
    /// Es de un producto del pedido (sale primero).
    de_producto: bool,
}

/// NOT-10 · Un dato del pedido que se puede marcar para el mensaje.
#[derive(Serialize, ToSchema)]
pub(crate) struct DatoDelPedidoRespuesta {
    #[schema(example = "direccion")]
    clave: &'static str,
    #[schema(example = "Dirección")]
    etiqueta: &'static str,
    /// Vacío si el pedido no lo tiene (p. ej. la guía antes de que Dropi la genere): no se puede marcar.
    #[schema(example = "Calle 10 # 20-30")]
    valor: String,
    /// La línea que va en el mensaje; vacía si no hay valor.
    #[schema(example = "*Dirección:* Calle 10 # 20-30")]
    linea: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct WhatsAppRespuesta {
    /// El celular con el prefijo de su país, solo dígitos (para `https://wa.me/<numero>`): el del cliente o, si es
    /// de otro país (p. ej. +58), el del pedido tal cual. `null` si no se pudo leer (p. ej. le falta un dígito):
    /// se muestra `telefono` para escribirlo a mano.
    numero: Option<String>,
    /// Como llegó en el pedido.
    telefono: String,
    nombre_cliente: String,
    /// Primero las del producto del pedido, luego las generales.
    mensajes: Vec<MensajeRespuesta>,
    /// NOT-03 · La que se abre sola: la única que sirve para el aviso en que va el pedido.
    sugerida: Option<i64>,
    /// NOT-10 · Los datos del pedido y del cliente que se pueden marcar, en el orden de sus líneas.
    datos: Vec<DatoDelPedidoRespuesta>,
    /// GES-19 y ENV-08 · Con `proceso=oficina`, las oficinas de la ciudad del cliente (primero las de su
    /// transportadora), para elegir otra; vacía en los demás.
    oficinas: Vec<OficinaSugeridaRespuesta>,
    /// La oficina que va en `{oficina}`: la elegida o la primera. `null` si la ciudad no tiene.
    oficina: Option<i64>,
}

/// Los mensajes de WhatsApp para el pedido (NOT-02, NOT-03, NOT-10, NOT-11): las plantillas activas rellenas con
/// sus datos (y los precios por cantidad de sus productos), la que se abre sola y los datos que se pueden marcar. Pide `gestionar_pedidos`; con `proceso`
/// (novedad u oficina), `gestionar_seguimiento`.
#[utoipa::path(get, path = "/pedidos/{id}/whatsapp", tag = "gestion", params(("id" = i64, Path), ConsultaWhatsApp),
    responses((status = 200, description = "Correcto", body = WhatsAppRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` o, con `proceso`, sin `gestionar_seguimiento` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (pedido_no_encontrado)", content_type = "application/problem+json"),
              (status = 422, description = "Proceso desconocido u oficina de otra ciudad (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn whatsapp(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(pedido): Ruta<i64>,
    Consulta(consulta): Consulta<ConsultaWhatsApp>,
) -> Result<Json<WhatsAppRespuesta>, ErrorHttp> {
    let aviso = consulta.aviso.filter(|a| matches!(a, 1 | 2));
    let proceso = match consulta.proceso.as_deref() {
        None => None,
        Some(clave) => Some(Proceso::desde_clave(clave).ok_or_else(|| {
            ErrorHttp::from(ErrorGestion::de_campo(
                "proceso",
                "El proceso es `novedad` u `oficina`.",
            ))
        })?),
    };
    let w = casos
        .whatsapp(
            &actor,
            pedido,
            Para {
                aviso,
                anticipo: consulta.anticipo,
                proceso,
                oficina: consulta.oficina,
            },
        )
        .await?;
    Ok(Json(WhatsAppRespuesta {
        numero: w.numero,
        telefono: w.telefono,
        nombre_cliente: w.nombre_cliente,
        mensajes: w
            .mensajes
            .into_iter()
            .map(|m| MensajeRespuesta {
                plantilla_id: m.plantilla,
                nombre: m.nombre,
                texto: m.texto,
                datos: m.datos,
                de_producto: m.de_producto,
            })
            .collect(),
        sugerida: w.sugerida,
        datos: w
            .datos
            .into_iter()
            .map(|d| DatoDelPedidoRespuesta {
                clave: d.clave,
                etiqueta: d.etiqueta,
                valor: d.valor,
                linea: d.linea,
            })
            .collect(),
        oficinas: w.oficinas.into_iter().map(Into::into).collect(),
        oficina: w.oficina,
    }))
}
