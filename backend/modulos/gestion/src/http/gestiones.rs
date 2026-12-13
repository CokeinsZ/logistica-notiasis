//! Registrar y anular gestiones (GES-05 a GES-07) y anticipos (GES-17).

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use jiff::civil::Date;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{AnticipoRespuesta, Estado, EstadoGestionRespuesta, GestionRespuesta};
use crate::aplicacion::gestiones::GestionEscrita;
use crate::aplicacion::{ErrorGestion, Vista};
use crate::dominio::Resultado;
use crate::dominio::anticipo::{DatosAnticipo, MedioDePago};

#[derive(Deserialize, ToSchema)]
pub(crate) struct GestionPeticion {
    /// `aviso_1`, `aviso_2`, `programado`, `confirmado` o `cancelado`.
    #[schema(example = "aviso_1")]
    resultado: String,
    /// Solo con `programado`: de mañana a 90 días (AAAA-MM-DD).
    #[schema(value_type = Option<String>, format = Date, example = "2026-12-06")]
    programada_para: Option<Date>,
    /// En un aviso o un programado: el cliente va a pagar un anticipo.
    #[serde(default)]
    esperando_anticipo: bool,
    nota: Option<String>,
    /// Solo con `cancelado`: uno de los motivos activos (`GET /motivos`). Si la empresa tiene alguno, es
    /// obligatorio.
    motivo_id: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct GestionRegistradaRespuesta {
    gestion: GestionRespuesta,
    /// Cómo quedó el pedido.
    estado: EstadoGestionRespuesta,
    /// Se marcó después de que Dropi lo sacó de pendiente: la salida quedó a nombre de quien marcó.
    tardia: bool,
}

/// Registrar una gestión (GES-05, GES-06): un aviso o un programado con el pedido pendiente; una marca
/// (confirmado o cancelado) con el pedido pendiente o, si Dropi lo sacó de pendiente hace menos de 24 horas y
/// esa salida quedó sin marcar, como marca tardía. Pide `gestionar_pedidos`.
#[utoipa::path(post, path = "/pedidos/{id}/gestiones", tag = "gestion", params(("id" = i64, Path)),
    request_body = GestionPeticion,
    responses((status = 201, description = "Registrada", body = GestionRegistradaRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "El pedido no existe o se retiró (pedido_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Ya no está pendiente (pedido_no_pendiente)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos, o un cancelado sin motivo cuando la empresa tiene motivos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn registrar(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(pedido): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<GestionPeticion>,
) -> Result<(StatusCode, Json<GestionRegistradaRespuesta>), ErrorHttp> {
    let resultado = Resultado::desde_clave(&p.resultado).ok_or_else(|| {
        ErrorGestion::de_campo(
            "resultado",
            "Elige aviso 1, aviso 2, programado, confirmado o cancelado.",
        )
    })?;
    let registrada = casos
        .registrar_gestion(
            &actor,
            pedido,
            GestionEscrita {
                resultado,
                programada_para: p.programada_para,
                esperando_anticipo: p.esperando_anticipo,
                nota: p.nota,
                motivo: p.motivo_id,
            },
        )
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(GestionRegistradaRespuesta {
            gestion: GestionRespuesta::de(registrada.gestion, &registrada.nombres),
            estado: EstadoGestionRespuesta::de(registrada.estado, &registrada.nombres),
            tardia: registrada.tardia,
        }),
    ))
}

/// Anular una gestión (GES-07): la de quien la registró o, siendo administrador, cualquiera. Si era una marca
/// con salidas atribuidas, pasan a la marca anterior o quedan sin marcar.
#[utoipa::path(delete, path = "/gestiones/{id}", tag = "gestion", params(("id" = i64, Path)),
    responses((status = 204, description = "Anulada"),
              (status = 403, description = "Es de otra persona (registro_ajeno) o sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe o ya se anuló (gestion_no_encontrada)", content_type = "application/problem+json")))]
pub(crate) async fn anular(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.anular_gestion(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct AnticipoPeticion {
    /// En la unidad menor de la moneda del pedido (en pesos colombianos, pesos).
    monto: i64,
    /// `nequi`, `daviplata`, `bancolombia`, `transferencia`, `efectivo` u `otro`.
    #[schema(example = "nequi")]
    medio: String,
    referencia: Option<String>,
    /// El comprobante ya subido con `POST /archivos`.
    comprobante_id: Option<i64>,
}

/// Registrar un anticipo recibido (GES-17), con su comprobante si se tiene. Uno vigente por pedido. Pide
/// `gestionar_pedidos`; queda en la auditoría.
#[utoipa::path(post, path = "/pedidos/{id}/anticipos", tag = "gestion", params(("id" = i64, Path)),
    request_body = AnticipoPeticion,
    responses((status = 201, description = "Registrado", body = AnticipoRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "El pedido no existe (pedido_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Ya tiene un anticipo vigente (anticipo_vigente)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos o un comprobante que no existe (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn registrar_anticipo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(pedido): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<AnticipoPeticion>,
) -> Result<(StatusCode, Json<AnticipoRespuesta>), ErrorHttp> {
    let medio = MedioDePago::desde_clave(&p.medio).ok_or_else(|| {
        ErrorGestion::de_campo(
            "medio",
            "Elige Nequi, Daviplata, Bancolombia, transferencia, efectivo u otro.",
        )
    })?;
    let datos = DatosAnticipo::nuevos(p.monto, medio, p.referencia.as_deref(), p.comprobante_id)
        .map_err(ErrorGestion::Datos)?;
    let (anticipo, nombre) = casos.registrar_anticipo(&actor, pedido, datos, acceso.ip).await?;
    let nombres = HashMap::from([(actor.usuario, nombre)]);
    Ok((
        StatusCode::CREATED,
        Json(AnticipoRespuesta::de(anticipo, None, Vista::de(&actor), &nombres)),
    ))
}

/// Anular un anticipo (GES-17): el de quien lo registró o, siendo administrador, cualquiera. Queda en la
/// auditoría.
#[utoipa::path(delete, path = "/anticipos/{id}", tag = "gestion", params(("id" = i64, Path)),
    responses((status = 204, description = "Anulado"),
              (status = 403, description = "Es de otra persona (registro_ajeno) o sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe o ya se anuló (anticipo_no_encontrado)", content_type = "application/problem+json")))]
pub(crate) async fn anular_anticipo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.anular_anticipo(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}
