//! Quién trabaja cada pedido (fase 8): la pantalla del reparto con las carteras (pedido del usuario, 09/12/2026) y
//! el reparto (GES-16), la toma «lo estoy gestionando» (GES-15) y la asignación a mano.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use nucleo::IdUsuario;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::Estado;
use crate::aplicacion::ErrorGestion;
use crate::aplicacion::reparto::CarteraEscrita;

/// Una cuenta de pedidos (una por cuenta de Dropi) en la pantalla del reparto.
#[derive(Serialize, ToSchema)]
pub(crate) struct CuentaEnRepartoRespuesta {
    id: i64,
    nombre: String,
    #[schema(example = "CO")]
    pais: String,
    /// Sus pendientes en la ruta (sin lo programado para otro día ni lo ya marcado).
    pendientes: usize,
    /// Quienes la tienen en su cartera (directamente o por su país). Vacío: la atienden quienes no tienen cartera.
    la_tienen: Vec<i64>,
    /// Nadie de quienes confirman la atiende: sus pedidos no salen en el Mi día de nadie.
    sin_quien: bool,
}

/// Lo que atiende una persona: países enteros (también las cuentas que se conecten después) y cuentas sueltas.
#[derive(Serialize, ToSchema)]
pub(crate) struct CarteraRespuesta {
    #[schema(example = json!(["GT"]))]
    paises: Vec<String>,
    cuentas: Vec<i64>,
}

/// Una persona que confirma, con su cartera y su carga.
#[derive(Serialize, ToSchema)]
pub(crate) struct PersonaEnRepartoRespuesta {
    id: i64,
    nombre: String,
    /// Vacía: atiende las cuentas que nadie tiene.
    cartera: CarteraRespuesta,
    /// Las cuentas que atiende.
    atiende: Vec<i64>,
    /// Los pendientes de la ruta en su Mi día.
    en_su_dia: usize,
    /// De esos, los que le repartieron o le dieron a mano.
    asignados: usize,
    /// Los que está gestionando ahora.
    tomados: usize,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RepartoRespuesta {
    /// Por país y nombre.
    cuentas: Vec<CuentaEnRepartoRespuesta>,
    /// Los países de las cuentas.
    paises: Vec<String>,
    /// Quienes confirman, por nombre.
    personas: Vec<PersonaEnRepartoRespuesta>,
    /// Los pendientes de la ruta sin nadie (los que reparte «Repartir»).
    libres: usize,
    /// De esos, los de cuentas que nadie atiende: no se pueden repartir.
    sin_quien: usize,
    /// Los repartidos que siguen pendientes (los que quita «Quitar el reparto»).
    repartidos: usize,
    /// La de las carteras: se manda al cambiar una.
    version: String,
}

/// Quién atiende qué (las carteras) y cuántos pendientes tiene cada persona: la pantalla del reparto. Solo
/// administradores.
#[utoipa::path(get, path = "/reparto", tag = "gestion",
    responses((status = 200, description = "Correcto", body = RepartoRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn reparto(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<RepartoRespuesta>, ErrorHttp> {
    let v = casos.reparto(&actor).await?;
    Ok(Json(RepartoRespuesta {
        cuentas: v
            .cuentas
            .into_iter()
            .map(|c| CuentaEnRepartoRespuesta {
                id: c.cuenta.id,
                nombre: c.cuenta.nombre,
                pais: c.cuenta.pais,
                pendientes: c.pendientes,
                la_tienen: c.la_tienen.iter().map(|u| u.valor()).collect(),
                sin_quien: c.sin_quien,
            })
            .collect(),
        paises: v.paises,
        personas: v
            .personas
            .into_iter()
            .map(|p| PersonaEnRepartoRespuesta {
                id: p.usuario.valor(),
                nombre: p.nombre,
                cartera: CarteraRespuesta {
                    paises: p.cartera.paises.into_iter().collect(),
                    cuentas: p.cartera.cuentas.into_iter().collect(),
                },
                atiende: p.atiende,
                en_su_dia: p.en_su_dia,
                asignados: p.asignados,
                tomados: p.tomados,
            })
            .collect(),
        libres: v.libres,
        sin_quien: v.sin_quien,
        repartidos: v.repartidos,
        version: v.version,
    }))
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RepartidoRespuesta {
    repartidos: u64,
    /// Los libres de cuentas que nadie atiende.
    sin_quien: usize,
}

/// Repartir (GES-16) los pendientes libres de la ruta entre quienes confirman: cada uno vuelve a quien lo gestionó
/// por última vez, si atiende su cuenta; los demás van a quien menos tiene. Lo que alguien está gestionando no se
/// toca. Solo administradores.
#[utoipa::path(post, path = "/reparto", tag = "gestion",
    responses((status = 200, description = "Repartidos", body = RepartidoRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn repartir(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
) -> Result<Json<RepartidoRespuesta>, ErrorHttp> {
    let r = casos.repartir(&actor, acceso.ip).await?;
    Ok(Json(RepartidoRespuesta {
        repartidos: r.repartidos,
        sin_quien: r.sin_quien,
    }))
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RepartoQuitadoRespuesta {
    quitados: u64,
}

/// Quitar el reparto: lo repartido vuelve a ser de quienes atienden su cuenta. Lo asignado a mano y lo que alguien
/// está gestionando siguen. Solo administradores.
#[utoipa::path(delete, path = "/reparto", tag = "gestion",
    responses((status = 200, description = "Quitado", body = RepartoQuitadoRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn quitar_reparto(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
) -> Result<Json<RepartoQuitadoRespuesta>, ErrorHttp> {
    let quitados = casos.quitar_reparto(&actor, acceso.ip).await?;
    Ok(Json(RepartoQuitadoRespuesta { quitados }))
}

/// La cartera entera de una persona, con la `version` de la pantalla del reparto.
#[derive(Deserialize, ToSchema)]
pub(crate) struct CarteraPeticion {
    /// Países enteros (ISO 3166-1 alfa-2) de las cuentas de la empresa.
    #[serde(default)]
    #[schema(example = json!(["GT"]))]
    paises: Vec<String>,
    /// Cuentas sueltas.
    #[serde(default)]
    cuentas: Vec<i64>,
    version: String,
}

/// Cambiar la cartera de una persona que confirma: los países o las cuentas cuyos pedidos atiende. Vacía, atiende
/// las cuentas que nadie tiene. Solo administradores.
#[utoipa::path(put, path = "/reparto/carteras/{usuario}", tag = "gestion", params(("usuario" = i64, Path)),
    request_body = CarteraPeticion,
    responses((status = 204, description = "Guardada"),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Otro administrador cambió las carteras (registro_cambiado)", content_type = "application/problem+json"),
              (status = 422, description = "La persona no confirma, o un país o una cuenta que la empresa no tiene (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn guardar_cartera(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(usuario): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<CarteraPeticion>,
) -> Result<StatusCode, ErrorHttp> {
    if p.paises.len() > 250 || p.cuentas.len() > 1000 {
        return Err(ErrorGestion::de_campo("cuentas", "Son demasiados.").into());
    }
    let escrita = CarteraEscrita {
        paises: p.paises,
        cuentas: p.cuentas,
        version: p.version,
    };
    casos
        .guardar_cartera(&actor, IdUsuario::nuevo(usuario), escrita, acceso.ip)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Cómo quedó el pedido para quien lo abrió.
#[derive(Serialize, ToSchema)]
pub(crate) struct TomaRespuesta {
    /// `toma`: lo tiene hasta `vence_en`. `reparto` o `manual`: ya era suyo.
    #[schema(example = "toma")]
    origen: &'static str,
    /// RFC 3339; solo la toma.
    vence_en: Option<String>,
}

/// «Lo estoy gestionando» (GES-15): quien abre un pedido pendiente lo toma por 15 minutos (o renueva su toma). Las
/// demás lo ven al final de su Mi día, con quién lo tiene. Registrar una gestión lo suelta. Pide
/// `gestionar_pedidos`.
#[utoipa::path(post, path = "/pedidos/{id}/toma", tag = "gestion", params(("id" = i64, Path)),
    responses((status = 200, description = "Tomado, o ya era suyo", body = TomaRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (pedido_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Ya no está pendiente (pedido_no_pendiente), otra persona lo está gestionando (pedido_tomado) o se lo asignaron a otra (pedido_asignado)", content_type = "application/problem+json")))]
pub(crate) async fn tomar(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(pedido): Ruta<i64>,
) -> Result<Json<TomaRespuesta>, ErrorHttp> {
    let a = casos.tomar(&actor, pedido).await?;
    Ok(Json(TomaRespuesta {
        origen: a.origen.clave(),
        vence_en: a.vence_en.map(|v| v.to_string()),
    }))
}

/// Soltar la toma (se cerró el pedido sin registrar nada). Pide `gestionar_pedidos`.
#[utoipa::path(delete, path = "/pedidos/{id}/toma", tag = "gestion", params(("id" = i64, Path)),
    responses((status = 204, description = "Suelto (o no lo tenía)"),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn soltar(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(pedido): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.soltar(&actor, pedido).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct AsignacionPeticion {
    /// Quien confirma; `null` lo deja libre.
    usuario_id: Option<i64>,
}

/// Darle un pedido pendiente a una persona que confirma, o quitárselo (`usuario_id` `null`). Pisa la toma o el
/// reparto que tuviera. Solo administradores.
#[utoipa::path(put, path = "/pedidos/{id}/asignacion", tag = "gestion", params(("id" = i64, Path)),
    request_body = AsignacionPeticion,
    responses((status = 204, description = "Guardada"),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (pedido_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Ya no está pendiente (pedido_no_pendiente)", content_type = "application/problem+json"),
              (status = 422, description = "La persona no confirma (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn asignar(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(pedido): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<AsignacionPeticion>,
) -> Result<StatusCode, ErrorHttp> {
    casos
        .asignar_pedido(&actor, pedido, p.usuario_id.map(IdUsuario::nuevo), acceso.ip)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
