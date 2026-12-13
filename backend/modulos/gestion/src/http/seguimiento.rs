//! GES-18 y GES-19 · El seguimiento: `GET /seguimiento` (los pedidos en novedad o en oficina) y
//! `POST /pedidos/{id}/seguimientos` (registrar una gestión de seguimiento). Se anulan con `DELETE /gestiones/{id}`.

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use jiff::civil::Date;
use nucleo::{ErrorDeCampo, IdUsuario};
use plataforma::http::{ConEmpresa, Consulta, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{CuentaDePedidosRespuesta, Estado, PedidoGestionRespuesta, color, nombre};
use crate::aplicacion::ErrorGestion;
use crate::aplicacion::seguimiento::{ConsultaSeguimiento, ConteoDeSeguimiento, SeguimientoEscrito};
use crate::dominio::Color;
use crate::dominio::seguimiento::{
    EstadoDeSeguimiento, GestionDeSeguimiento, Proceso, ResultadoDeSeguimiento, Turno,
};

/// Una gestión de seguimiento: un aviso de oficina, un contacto, un programado, una solución o una devolución
/// pedida.
#[derive(Serialize, ToSchema)]
pub(crate) struct GestionSeguimientoRespuesta {
    id: i64,
    pedido_id: i64,
    /// `novedad` u `oficina`.
    #[schema(example = "novedad")]
    proceso: &'static str,
    /// Novedad: `contactado`, `sin_respuesta`, `programado`, `solucionado` o `devolucion_pedida`. Oficina:
    /// `aviso_1`, `aviso_2`, `contactado`, `sin_respuesta` o `devolucion_pedida`.
    #[schema(example = "contactado")]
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
    nota: Option<String>,
}

impl GestionSeguimientoRespuesta {
    pub(crate) fn de(g: GestionDeSeguimiento, nombres: &HashMap<IdUsuario, String>) -> Self {
        Self {
            id: g.id,
            pedido_id: g.pedido,
            proceso: g.proceso.clave(),
            resultado: g.resultado.clave(),
            usuario_id: g.usuario.valor(),
            usuario: nombre(nombres, g.usuario),
            registrada_en: g.registrada_en.to_string(),
            fecha: g.fecha.to_string(),
            hora: g.hora.strftime("%H:%M").to_string(),
            programada_para: g.programada_para.map(|d| d.to_string()),
            nota: g.nota,
        }
    }
}

/// En qué va el seguimiento de un pedido desde que entró a su grupo.
#[derive(Serialize, ToSchema)]
pub(crate) struct EstadoSeguimientoRespuesta {
    /// Cuántas gestiones tiene desde que entró.
    gestiones: usize,
    /// En oficina, el último aviso que se le dio: 0, 1 o 2.
    aviso: u8,
    /// En oficina, el aviso que sigue (`aviso_1` o `aviso_2`); `null` después del 2.
    siguiente_aviso: Option<&'static str>,
    /// El día que pidió el cliente, si la última gestión es un programado.
    programada_para: Option<String>,
    /// Alguien lo siguió hoy.
    hecha_hoy: bool,
    /// La última es solucionado o devolución pedida: espera que Dropi lo saque de novedad u oficina.
    cerrado: bool,
    ultima: Option<GestionSeguimientoRespuesta>,
}

impl EstadoSeguimientoRespuesta {
    pub(crate) fn de(e: EstadoDeSeguimiento, nombres: &HashMap<IdUsuario, String>) -> Self {
        Self {
            gestiones: e.gestiones,
            aviso: e.aviso,
            siguiente_aviso: e.siguiente_aviso().map(ResultadoDeSeguimiento::clave),
            programada_para: e.programada_para.map(|d| d.to_string()),
            hecha_hoy: e.hecha_hoy,
            cerrado: e.cierre().is_some(),
            ultima: e.ultima.map(|g| GestionSeguimientoRespuesta::de(g, nombres)),
        }
    }
}

/// El seguimiento de un pedido: su proceso, desde cuándo, su semáforo, su turno y su estado.
#[derive(Serialize, ToSchema)]
pub(crate) struct SeguimientoDelPedidoRespuesta {
    /// `novedad` u `oficina`.
    #[schema(example = "novedad")]
    proceso: &'static str,
    /// RFC 3339: la última vez que entró a su grupo.
    desde: String,
    /// El semáforo por los días en el grupo: `dia_1` (entró hoy), `dia_2` o `dia_3` (antier o antes).
    color: &'static str,
    dias: i32,
    /// `por_seguir`, `seguido_hoy`, `programado` (para otro día) o `cerrado` (esperando a Dropi).
    #[schema(example = "por_seguir")]
    turno: &'static str,
    estado: EstadoSeguimientoRespuesta,
}

impl SeguimientoDelPedidoRespuesta {
    pub(crate) fn de(
        proceso: Proceso,
        desde: jiff::Timestamp,
        (c, dias): (Color, i32),
        turno: Turno,
        estado: EstadoDeSeguimiento,
        nombres: &HashMap<IdUsuario, String>,
    ) -> Self {
        Self {
            proceso: proceso.clave(),
            desde: desde.to_string(),
            color: color(c),
            dias,
            turno: turno.clave(),
            estado: EstadoSeguimientoRespuesta::de(estado, nombres),
        }
    }
}

/// Un pedido en novedad o en oficina, con su seguimiento.
#[derive(Serialize, ToSchema)]
pub(crate) struct EnSeguimientoRespuesta {
    pedido: PedidoGestionRespuesta,
    seguimiento: SeguimientoDelPedidoRespuesta,
}

/// Cuántos pedidos de un proceso hay en cada turno.
#[derive(Serialize, ToSchema)]
pub(crate) struct ConteoSeguimientoRespuesta {
    por_seguir: u32,
    seguidos_hoy: u32,
    programados: u32,
    cerrados: u32,
    total: u32,
}

impl From<ConteoDeSeguimiento> for ConteoSeguimientoRespuesta {
    fn from(c: ConteoDeSeguimiento) -> Self {
        Self {
            por_seguir: c.por_seguir,
            seguidos_hoy: c.seguidos_hoy,
            programados: c.programados,
            cerrados: c.cerrados,
            total: c.por_seguir + c.seguidos_hoy + c.programados + c.cerrados,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct SeguimientoRespuesta {
    /// El día de la empresa.
    hoy: String,
    /// El proceso de `pedidos`: `novedad` u `oficina`.
    #[schema(example = "novedad")]
    proceso: &'static str,
    novedades: ConteoSeguimientoRespuesta,
    en_oficina: ConteoSeguimientoRespuesta,
    /// Los del proceso que coinciden con la búsqueda, en su turno: primero lo que falta seguir hoy, del que lleva
    /// más tiempo en el grupo al más nuevo (hasta 300).
    pedidos: Vec<EnSeguimientoRespuesta>,
    /// Cuántos coinciden.
    coinciden: usize,
    /// Las cuentas que atiende quien pregunta, si tiene cartera; `null`: ve todas.
    atiende: Option<Vec<CuentaDePedidosRespuesta>>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct ConsultaSeguimientoHttp {
    /// `novedad` (por defecto) u `oficina`.
    proceso: Option<String>,
    /// Número, nombre, ciudad, producto, dirección, guía, novedad o parte del celular (desde 4 dígitos).
    q: Option<String>,
}

fn proceso(clave: &str) -> Result<Proceso, ErrorHttp> {
    Proceso::desde_clave(clave).ok_or_else(|| {
        ErrorGestion::Datos(vec![ErrorDeCampo::nuevo(
            "proceso",
            "El proceso es `novedad` u `oficina`.",
        )])
        .into()
    })
}

/// GES-18 y GES-19 · Los pedidos en novedad o en oficina, con su seguimiento y los conteos de los dos procesos.
/// Quien tiene cartera ve lo de sus cuentas. Pide `gestionar_seguimiento`.
#[utoipa::path(get, path = "/seguimiento", tag = "gestion", params(ConsultaSeguimientoHttp),
    responses((status = 200, description = "Correcto", body = SeguimientoRespuesta),
              (status = 403, description = "Sin `gestionar_seguimiento` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Proceso desconocido (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn seguimiento(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(consulta): Consulta<ConsultaSeguimientoHttp>,
) -> Result<Json<SeguimientoRespuesta>, ErrorHttp> {
    let proceso = proceso(consulta.proceso.as_deref().unwrap_or("novedad"))?;
    let s = casos
        .seguimiento(
            &actor,
            ConsultaSeguimiento {
                proceso,
                texto: consulta.q.unwrap_or_default(),
            },
        )
        .await?;
    let nombres = &s.nombres;
    let vista = s.vista;
    Ok(Json(SeguimientoRespuesta {
        hoy: s.hoy.to_string(),
        proceso: s.proceso.clave(),
        novedades: s.novedades.into(),
        en_oficina: s.en_oficina.into(),
        pedidos: s
            .pedidos
            .into_iter()
            .map(|p| EnSeguimientoRespuesta {
                seguimiento: SeguimientoDelPedidoRespuesta::de(
                    p.proceso, p.desde, p.color, p.turno, p.estado, nombres,
                ),
                pedido: PedidoGestionRespuesta::de(p.pedido, vista),
            })
            .collect(),
        coinciden: s.coinciden,
        atiende: s
            .atiende
            .map(|cuentas| cuentas.into_iter().map(Into::into).collect()),
    }))
}

/// Una gestión de seguimiento por registrar.
#[derive(Deserialize, ToSchema)]
pub(crate) struct SeguimientoPeticion {
    /// En qué está el pedido para quien la registra: `novedad` u `oficina` (si Dropi ya lo cambió, `409`).
    #[schema(example = "novedad")]
    proceso: String,
    /// Novedad: `contactado`, `sin_respuesta`, `programado`, `solucionado` o `devolucion_pedida`. Oficina:
    /// `aviso_1`, `aviso_2`, `contactado`, `sin_respuesta` o `devolucion_pedida`.
    #[schema(example = "contactado")]
    resultado: String,
    /// Solo en un programado (novedad): de mañana a 90 días (AAAA-MM-DD).
    #[schema(value_type = Option<String>, format = Date, example = "2026-12-14")]
    programada_para: Option<Date>,
    nota: Option<String>,
}

/// La gestión registrada y cómo quedó el seguimiento del pedido.
#[derive(Serialize, ToSchema)]
pub(crate) struct SeguimientoRegistradoRespuesta {
    gestion: GestionSeguimientoRespuesta,
    estado: EstadoSeguimientoRespuesta,
    /// `por_seguir`, `seguido_hoy`, `programado` o `cerrado`.
    #[schema(example = "seguido_hoy")]
    turno: &'static str,
}

/// GES-18 y GES-19 · Registra una gestión de seguimiento de un pedido en novedad o en oficina. Solucionado y
/// devolución pedida se hacen además a mano en dropi.co (el token es de solo lectura). Pide
/// `gestionar_seguimiento`.
#[utoipa::path(post, path = "/pedidos/{id}/seguimientos", tag = "gestion", params(("id" = i64, Path)),
    request_body = SeguimientoPeticion,
    responses((status = 201, description = "Registrada", body = SeguimientoRegistradoRespuesta),
              (status = 403, description = "Sin `gestionar_seguimiento` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (pedido_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Ya no está en ese proceso (pedido_sin_seguimiento)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn registrar_seguimiento(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(pedido): Ruta<i64>,
    CuerpoJson(peticion): CuerpoJson<SeguimientoPeticion>,
) -> Result<(StatusCode, Json<SeguimientoRegistradoRespuesta>), ErrorHttp> {
    let proceso = proceso(&peticion.proceso)?;
    let resultado = ResultadoDeSeguimiento::desde_clave(&peticion.resultado).ok_or_else(|| {
        ErrorHttp::from(ErrorGestion::Datos(vec![ErrorDeCampo::nuevo(
            "resultado",
            "Ese resultado no existe.",
        )]))
    })?;
    let r = casos
        .registrar_seguimiento(
            &actor,
            pedido,
            SeguimientoEscrito {
                proceso,
                resultado,
                programada_para: peticion.programada_para,
                nota: peticion.nota,
            },
        )
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(SeguimientoRegistradoRespuesta {
            turno: r.turno.clave(),
            estado: EstadoSeguimientoRespuesta::de(r.estado, &r.nombres),
            gestion: GestionSeguimientoRespuesta::de(r.gestion, &r.nombres),
        }),
    ))
}
