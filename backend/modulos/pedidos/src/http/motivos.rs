//! Los motivos de novedad de la empresa y sus reglas (NOV-01, solo administradores). Cada cambio vuelve a clasificar
//! las novedades.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::Estado;
use crate::aplicacion::puertos::{MotivoDeNovedad, TextoSinMotivo};

/// Un motivo de novedad con sus reglas.
#[derive(Serialize, ToSchema)]
pub(crate) struct MotivoDeNovedadRespuesta {
    id: i64,
    #[schema(example = "No contesta")]
    nombre: String,
    /// Las palabras o frases que lo reconocen en el texto de la novedad, sin contar mayúsculas ni tildes.
    #[schema(example = json!(["no contesta", "apagado"]))]
    palabras: Vec<String>,
    /// El primero, por orden, que reconoce un texto decide.
    orden: i16,
    /// Novedades (de pedidos sin retirar) con este motivo.
    novedades: u32,
    version: i32,
}

impl From<MotivoDeNovedad> for MotivoDeNovedadRespuesta {
    fn from(m: MotivoDeNovedad) -> Self {
        Self {
            id: m.id,
            nombre: m.nombre,
            palabras: m.palabras,
            orden: m.orden,
            novedades: m.novedades,
            version: m.version,
        }
    }
}

/// Un motivo nuevo.
#[derive(Deserialize, ToSchema)]
pub(crate) struct MotivoDeNovedadPeticion {
    /// De 2 a 60 letras; no se repite en la empresa.
    nombre: String,
    /// De 1 a 40 palabras o frases de 2 a 60 letras (las vacías se ignoran; las repetidas quedan una vez).
    palabras: Vec<String>,
}

/// Lo que se cambia de un motivo, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionMotivoDeNovedadPeticion {
    version: i32,
    nombre: String,
    palabras: Vec<String>,
}

/// Todos los motivos de la empresa, en el orden nuevo.
#[derive(Deserialize, ToSchema)]
pub(crate) struct OrdenDeMotivosPeticion {
    ids: Vec<i64>,
}

/// Un texto de novedad que ninguna regla reconoce y se repite.
#[derive(Serialize, ToSchema)]
pub(crate) struct TextoSinMotivoRespuesta {
    #[schema(example = "Se visita, no se logra entrega")]
    texto: String,
    novedades: u32,
}

impl From<TextoSinMotivo> for TextoSinMotivoRespuesta {
    fn from(t: TextoSinMotivo) -> Self {
        Self {
            texto: t.texto,
            novedades: t.novedades,
        }
    }
}

/// Los motivos de novedad, por su orden, con cuántas novedades tiene cada uno (NOV-01).
#[utoipa::path(get, path = "/novedades/motivos", tag = "pedidos",
    responses((status = 200, description = "Por su orden", body = [MotivoDeNovedadRespuesta]),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn motivos_de_novedad(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<MotivoDeNovedadRespuesta>>, ErrorHttp> {
    let motivos = casos.motivos_de_novedad(&actor).await?;
    Ok(Json(motivos.into_iter().map(Into::into).collect()))
}

/// Crear un motivo de novedad, al final (NOV-01). Vuelve a clasificar las novedades; queda en la auditoría.
#[utoipa::path(post, path = "/novedades/motivos", tag = "pedidos", request_body = MotivoDeNovedadPeticion,
    responses((status = 201, description = "Creado", body = MotivoDeNovedadRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Ya hay uno con ese nombre (motivo_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos o ya hay 40 (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_motivo_de_novedad(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<MotivoDeNovedadPeticion>,
) -> Result<(StatusCode, Json<MotivoDeNovedadRespuesta>), ErrorHttp> {
    let creado = casos
        .crear_motivo_de_novedad(&actor, &p.nombre, &p.palabras, acceso.ip)
        .await?;
    Ok((StatusCode::CREATED, Json(creado.into())))
}

/// Cambiar el nombre y las palabras de un motivo de novedad (NOV-01). Vuelve a clasificar las novedades.
#[utoipa::path(put, path = "/novedades/motivos/{id}", tag = "pedidos", params(("id" = i64, Path)),
    request_body = EdicionMotivoDeNovedadPeticion,
    responses((status = 200, description = "Editado", body = MotivoDeNovedadRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (motivo_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona lo cambió (registro_cambiado) o nombre repetido (motivo_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_motivo_de_novedad(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionMotivoDeNovedadPeticion>,
) -> Result<Json<MotivoDeNovedadRespuesta>, ErrorHttp> {
    let editado = casos
        .editar_motivo_de_novedad(&actor, id, p.version, &p.nombre, &p.palabras, acceso.ip)
        .await?;
    Ok(Json(editado.into()))
}

/// Borrar un motivo de novedad (NOV-01): sus novedades pasan al siguiente que las reconozca o quedan sin motivo.
#[utoipa::path(delete, path = "/novedades/motivos/{id}", tag = "pedidos", params(("id" = i64, Path)),
    responses((status = 204, description = "Borrado"),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (motivo_no_encontrado)", content_type = "application/problem+json")))]
pub(crate) async fn borrar_motivo_de_novedad(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.borrar_motivo_de_novedad(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Poner los motivos de novedad en otro orden (NOV-01): el primero que reconoce un texto decide. Trae todos.
#[utoipa::path(put, path = "/novedades/motivos-orden", tag = "pedidos", request_body = OrdenDeMotivosPeticion,
    responses((status = 200, description = "En el orden nuevo", body = [MotivoDeNovedadRespuesta]),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "La lista no tiene los motivos de ahora: alguien agregó o borró uno (registro_cambiado)", content_type = "application/problem+json")))]
pub(crate) async fn ordenar_motivos_de_novedad(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<OrdenDeMotivosPeticion>,
) -> Result<Json<Vec<MotivoDeNovedadRespuesta>>, ErrorHttp> {
    let motivos = casos
        .ordenar_motivos_de_novedad(&actor, &p.ids, acceso.ip)
        .await?;
    Ok(Json(motivos.into_iter().map(Into::into).collect()))
}

/// Los textos de novedad que ninguna regla reconoce y se repiten (dos o más veces), de más a menos, hasta 30
/// (NOV-01). Solo un administrador: el mensajero puede escribir el nombre del cliente.
#[utoipa::path(get, path = "/novedades/textos-sin-motivo", tag = "pedidos",
    responses((status = 200, description = "De más a menos", body = [TextoSinMotivoRespuesta]),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn textos_sin_motivo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<TextoSinMotivoRespuesta>>, ErrorHttp> {
    let textos = casos.textos_sin_motivo(&actor).await?;
    Ok(Json(textos.into_iter().map(Into::into).collect()))
}
