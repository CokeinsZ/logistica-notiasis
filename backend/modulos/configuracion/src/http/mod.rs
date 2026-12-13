//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use nucleo::ErrorDeCampo;
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::puertos::AjustesGuardados;
use crate::aplicacion::{CasosDeUso, ErrorConfiguracion};
use crate::dominio::{Ajustes, hora, texto_de};

type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda
/// sin documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de
/// una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi()).routes(routes!(obtener, cambiar))
}

#[derive(OpenApi)]
#[openapi(tags((name = "configuracion", description = "Ajustes de la empresa")))]
struct Documentacion;

/// Ajustes de la empresa. Al guardar se envía la `version` que se leyó.
#[derive(Serialize, Deserialize, ToSchema)]
struct AjustesCuerpo {
    #[schema(example = "07:00")]
    horario_dia_inicio: String,
    #[schema(example = "21:00")]
    horario_dia_fin: String,
    /// Pesos.
    monto_anticipo: i64,
    minutos_espera_reflejo: i16,
    alerta_precio: bool,
    alerta_direccion: bool,
    alerta_otro_pedido: bool,
    alerta_historial_cliente: bool,
    alerta_cantidad: bool,
    cantidad_inusual: i16,
    version: i32,
}

impl From<AjustesGuardados> for AjustesCuerpo {
    fn from(g: AjustesGuardados) -> Self {
        let a = g.ajustes;
        Self {
            horario_dia_inicio: texto_de(a.horario_dia_inicio),
            horario_dia_fin: texto_de(a.horario_dia_fin),
            monto_anticipo: a.monto_anticipo,
            minutos_espera_reflejo: a.minutos_espera_reflejo,
            alerta_precio: a.alerta_precio,
            alerta_direccion: a.alerta_direccion,
            alerta_otro_pedido: a.alerta_otro_pedido,
            alerta_historial_cliente: a.alerta_historial_cliente,
            alerta_cantidad: a.alerta_cantidad,
            cantidad_inusual: a.cantidad_inusual,
            version: g.version,
        }
    }
}

/// Los ajustes de la empresa (cualquier miembro).
#[utoipa::path(get, path = "/configuracion", tag = "configuracion", responses((status = 200, description = "Correcto", body = AjustesCuerpo)))]
async fn obtener(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<AjustesCuerpo>, ErrorHttp> {
    Ok(Json(casos.obtener(&actor).await?.into()))
}

/// Cambiar los ajustes (CFG-01, administradores). Si otra persona los cambió antes, 409.
#[utoipa::path(put, path = "/configuracion", tag = "configuracion", request_body = AjustesCuerpo,
    responses((status = 200, description = "Correcto", body = AjustesCuerpo), (status = 409, description = "Otra persona los cambió (registro_cambiado)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
async fn cambiar(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(c): CuerpoJson<AjustesCuerpo>,
) -> Result<Json<AjustesCuerpo>, ErrorHttp> {
    let mut errores: Vec<ErrorDeCampo> = Vec::new();
    let inicio = hora(&c.horario_dia_inicio, "horario_dia_inicio")
        .map_err(|e| errores.push(e))
        .ok();
    let fin = hora(&c.horario_dia_fin, "horario_dia_fin")
        .map_err(|e| errores.push(e))
        .ok();
    let (Some(horario_dia_inicio), Some(horario_dia_fin)) = (inicio, fin) else {
        return Err(ErrorConfiguracion::Datos(errores).into());
    };
    let ajustes = Ajustes {
        horario_dia_inicio,
        horario_dia_fin,
        monto_anticipo: c.monto_anticipo,
        minutos_espera_reflejo: c.minutos_espera_reflejo,
        alerta_precio: c.alerta_precio,
        alerta_direccion: c.alerta_direccion,
        alerta_otro_pedido: c.alerta_otro_pedido,
        alerta_historial_cliente: c.alerta_historial_cliente,
        alerta_cantidad: c.alerta_cantidad,
        cantidad_inusual: c.cantidad_inusual,
    };
    Ok(Json(
        casos.cambiar(&actor, ajustes, c.version, acceso.ip).await?.into(),
    ))
}
