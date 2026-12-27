//! CAJ-01 · Los costos del mes de cada tienda (fase 14): `GET /costos-del-mes` y `PUT /costos-del-mes`. Solo
//! administradores.

use axum::Json;
use axum::extract::State;
use plataforma::http::{ConEmpresa, Consulta, ContextoDeAcceso, CuerpoJson, ErrorHttp};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{Estado, mes};
use crate::aplicacion::costos::{CostosDeTienda, CostosEscritos};

/// Los costos de una tienda en un mes, en la unidad menor de su moneda.
#[derive(Serialize, ToSchema)]
pub(crate) struct CostosDeTiendaRespuesta {
    tienda_id: i64,
    #[schema(example = "Tienda Colombia")]
    tienda: String,
    #[schema(example = "COP")]
    moneda: String,
    /// `null`: nadie ha escrito los costos de ese mes.
    administrativos: Option<i64>,
    publicidad: Option<i64>,
    /// La que se envía al cambiarlos. `null`: no hay.
    version: Option<i32>,
    /// El valor de los pedidos de la tienda creados en ese mes: la base de los porcentajes.
    valor_creado: i64,
}

impl From<CostosDeTienda> for CostosDeTiendaRespuesta {
    fn from(c: CostosDeTienda) -> Self {
        let g = c.guardado.as_ref();
        Self {
            tienda_id: c.tienda.id,
            tienda: c.tienda.nombre,
            moneda: c.tienda.moneda,
            administrativos: g.map(|g| g.costos.administrativos),
            publicidad: g.map(|g| g.costos.publicidad),
            version: g.map(|g| g.version),
            valor_creado: c.valor_creado,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct CostosDelMesRespuesta {
    /// El día de la empresa.
    hoy: String,
    #[schema(example = "2026-12")]
    mes: String,
    /// Las tiendas de trabajo, por país y nombre.
    tiendas: Vec<CostosDeTiendaRespuesta>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct MesPeticion {
    /// El mes (AAAA-MM). Sin él, el de hoy.
    mes: Option<String>,
}

/// Los costos administrativos y de publicidad que escribe el administrador para una tienda y un mes completo.
#[derive(Deserialize, ToSchema)]
pub(crate) struct CostosDelMesPeticion {
    tienda_id: i64,
    /// Un mes que ya empezó (AAAA-MM).
    #[schema(example = "2026-12")]
    mes: String,
    /// En la unidad menor de la moneda de la tienda.
    administrativos: i64,
    publicidad: i64,
    /// La que se leyó. Sin ella: ese mes no tenía costos.
    version: Option<i32>,
}

/// Los costos de un mes de cada tienda (CAJ-01), con el valor de sus pedidos creados en ese mes. En la tienda de trabajo
/// o en todas. Solo administradores.
#[utoipa::path(get, path = "/costos-del-mes", tag = "reportes", params(MesPeticion),
    responses((status = 200, description = "Correcto", body = CostosDelMesRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Un mes mal escrito (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn costos_del_mes(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(p): Consulta<MesPeticion>,
) -> Result<Json<CostosDelMesRespuesta>, ErrorHttp> {
    let elegido = p
        .mes
        .as_deref()
        .filter(|m| !m.trim().is_empty())
        .map(|m| mes(m, "mes"))
        .transpose()?;
    let c = casos.costos_del_mes(&actor, elegido).await?;
    Ok(Json(CostosDelMesRespuesta {
        hoy: c.hoy.to_string(),
        mes: c.mes.to_string(),
        tiendas: c.tiendas.into_iter().map(Into::into).collect(),
    }))
}

/// Escribir los costos de una tienda en un mes (CAJ-01): los de todo el mes; a un periodo que no lo cubre entero le toca
/// su parte por días. Queda en la auditoría. Si otra persona los cambió antes, 409. Solo administradores.
#[utoipa::path(put, path = "/costos-del-mes", tag = "reportes", request_body = CostosDelMesPeticion,
    responses((status = 200, description = "Correcto", body = CostosDeTiendaRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "Esa tienda no es de la empresa (tienda_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona los cambió (registro_cambiado)", content_type = "application/problem+json"),
              (status = 422, description = "Un valor o un mes inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn guardar_costos_del_mes(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<CostosDelMesPeticion>,
) -> Result<Json<CostosDeTiendaRespuesta>, ErrorHttp> {
    let escritos = CostosEscritos {
        tienda: p.tienda_id,
        mes: mes(&p.mes, "mes")?,
        administrativos: p.administrativos,
        publicidad: p.publicidad,
        version: p.version,
    };
    let c = casos.guardar_costos_del_mes(&actor, escritos, acceso.ip).await?;
    Ok(Json(c.into()))
}
