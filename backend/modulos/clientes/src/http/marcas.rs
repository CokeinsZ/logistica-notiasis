//! Las marcas de un cliente (CLI-04): requiere anticipo, no despachar, fraude o preferente.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use jiff::Timestamp;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::Estado;
use crate::aplicacion::ErrorClientes;
use crate::aplicacion::puertos::Marca;
use crate::dominio::marca::DatosMarca;

/// Una marca vigente de un cliente.
#[derive(Serialize, ToSchema)]
pub(crate) struct MarcaDelClienteRespuesta {
    id: i64,
    /// `requiere_anticipo`, `no_despachar`, `fraude` o `preferente`.
    #[schema(example = "requiere_anticipo")]
    tipo: &'static str,
    #[schema(example = "Devolvió dos pedidos: pedirle el anticipo")]
    motivo: String,
    creada_por: i64,
    /// Su nombre visible.
    creada_por_nombre: String,
    #[schema(value_type = String, format = DateTime)]
    creada_en: Timestamp,
    /// Quien pregunta la puede quitar: la puso o es administrador (y gestiona pedidos).
    se_puede_quitar: bool,
}

fn respuesta(m: Marca, nombre: String, se_puede_quitar: bool) -> MarcaDelClienteRespuesta {
    MarcaDelClienteRespuesta {
        id: m.id,
        tipo: m.datos.tipo.clave(),
        motivo: m.datos.motivo,
        creada_por: m.creada_por.valor(),
        creada_por_nombre: nombre,
        creada_en: m.creada_en,
        se_puede_quitar,
    }
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct MarcaPeticion {
    /// `requiere_anticipo`, `no_despachar`, `fraude` o `preferente`.
    tipo: String,
    /// Por qué, de 3 a 500 caracteres: lo leen las demás antes de llamar.
    motivo: String,
}

/// Las marcas vigentes de un cliente de la empresa, en el orden de los tipos (CLI-04). Con `gestionar_pedidos` o
/// `ver_clientes`.
#[utoipa::path(get, path = "/clientes/{id}/marcas", tag = "clientes", params(("id" = i64, Path)),
    responses((status = 200, description = "Las vigentes", body = [MarcaDelClienteRespuesta]),
              (status = 403, description = "Sin `gestionar_pedidos` ni `ver_clientes` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No es un cliente de la empresa (cliente_no_encontrado)", content_type = "application/problem+json")))]
pub(crate) async fn marcas_del_cliente(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(id): Ruta<i64>,
) -> Result<Json<Vec<MarcaDelClienteRespuesta>>, ErrorHttp> {
    let lista = casos.marcas(&actor, id).await?;
    Ok(Json(
        lista
            .marcas
            .into_iter()
            .map(|(m, quitar)| {
                let nombre = lista.nombres.get(&m.creada_por).cloned().unwrap_or_default();
                respuesta(m, nombre, quitar)
            })
            .collect(),
    ))
}

/// Marcar a un cliente (CLI-04, `gestionar_pedidos`): sale como alerta en Mi día y en la ficha de sus pedidos.
#[utoipa::path(post, path = "/clientes/{id}/marcas", tag = "clientes", params(("id" = i64, Path)),
    request_body = MarcaPeticion,
    responses((status = 201, description = "Marcado", body = MarcaDelClienteRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No es un cliente de la empresa (cliente_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Ya tiene esa marca (marca_repetida)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn marcar_cliente(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<MarcaPeticion>,
) -> Result<(StatusCode, Json<MarcaDelClienteRespuesta>), ErrorHttp> {
    let datos = DatosMarca::nueva(&p.tipo, &p.motivo).map_err(ErrorClientes::Datos)?;
    let (marca, nombre) = casos.marcar(&actor, id, datos, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(respuesta(marca, nombre, true))))
}

/// Quitar una marca (CLI-04): quien la puso o un administrador. Queda quién y cuándo.
#[utoipa::path(delete, path = "/clientes/{cliente}/marcas/{id}", tag = "clientes",
    params(("cliente" = i64, Path), ("id" = i64, Path)),
    responses((status = 204, description = "Quitada"),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso) o la puso otra persona (marca_ajena)", content_type = "application/problem+json"),
              (status = 404, description = "No existe o ya se quitó (marca_no_encontrada)", content_type = "application/problem+json")))]
pub(crate) async fn quitar_marca(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta((cliente, id)): Ruta<(i64, i64)>,
) -> Result<StatusCode, ErrorHttp> {
    casos.quitar_marca(&actor, cliente, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}
