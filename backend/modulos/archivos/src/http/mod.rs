//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traduce entre HTTP y los
//! casos de uso: sin reglas de negocio.
//!
//! - `POST /archivos?nombre=`: el contenido va crudo en el cuerpo (sin `multipart`), hasta 10 MB.
//! - `GET /archivos/{empresa}/{id}?vence=&firma=`: el enlace firmado; no pide sesión ni la cabecera de la
//!   empresa (sirve en un `<img src>`).

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use nucleo::IdEmpresa;
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::{ConEmpresa, Consulta, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::{ArchivoConEnlace, CasosDeUso};
use crate::dominio::{ArchivoInvalido, TipoArchivo};

pub(crate) type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI: las dos salen de la misma lista. Cada `routes!` junta
/// solo los métodos de una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(subir))
        .routes(routes!(descargar))
}

#[derive(OpenApi)]
#[openapi(tags((name = "archivos", description = "Comprobantes de anticipo: imagen o PDF, con enlaces firmados")))]
struct Documentacion;

/// Un archivo subido.
#[derive(Serialize, ToSchema)]
pub(crate) struct ArchivoRespuesta {
    id: i64,
    #[schema(example = "image/jpeg")]
    tipo: &'static str,
    tamano_bytes: u32,
    #[schema(example = "recibo.jpg")]
    nombre: Option<String>,
    /// Enlace de descarga firmado, relativo al sitio; sirve por una hora.
    url: String,
}

impl From<ArchivoConEnlace> for ArchivoRespuesta {
    fn from(a: ArchivoConEnlace) -> Self {
        Self {
            id: a.archivo.id,
            tipo: a.archivo.tipo.mime(),
            tamano_bytes: a.archivo.tamano,
            nombre: a.archivo.nombre,
            url: a.url,
        }
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct SubidaConsulta {
    /// El nombre del archivo en el celular o el computador (solo para mostrarlo).
    nombre: Option<String>,
}

/// El contenido del archivo, crudo (solo describe el cuerpo en OpenAPI).
#[derive(ToSchema)]
#[schema(value_type = String, format = Binary)]
#[expect(dead_code, reason = "solo describe el cuerpo de la subida en OpenAPI")]
pub(crate) struct ContenidoDelArchivo(Vec<u8>);

/// Subir un comprobante de anticipo (GES-17, `gestionar_pedidos`). El contenido va crudo en el cuerpo; el
/// tipo sale de sus primeros bytes: JPEG, PNG, WebP o PDF, hasta 10 MB.
#[utoipa::path(post, path = "/archivos", tag = "archivos", params(SubidaConsulta),
    request_body(content = ContenidoDelArchivo, content_type = "application/octet-stream"),
    responses((status = 201, description = "Subido", body = ArchivoRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 413, description = "Más de 10 MB (archivo_grande)", content_type = "application/problem+json"),
              (status = 422, description = "Vacío (archivo_vacio) o de otro tipo (tipo_de_archivo)", content_type = "application/problem+json")))]
pub(crate) async fn subir(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(consulta): Consulta<SubidaConsulta>,
    cuerpo: Result<Bytes, BytesRejection>,
) -> Result<(StatusCode, Json<ArchivoRespuesta>), ErrorHttp> {
    let cuerpo = cuerpo.map_err(|rechazo| {
        if rechazo.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ErrorHttp::nuevo(
                StatusCode::PAYLOAD_TOO_LARGE,
                "archivo_grande",
                ArchivoInvalido::Grande.to_string(),
            )
        } else {
            ErrorHttp::nuevo(
                StatusCode::BAD_REQUEST,
                "cuerpo_invalido",
                "No se pudo leer el archivo.",
            )
        }
    })?;
    let subido = casos.subir(&actor, &cuerpo, consulta.nombre.as_deref()).await?;
    Ok((StatusCode::CREATED, Json(subido.into())))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct EnlaceConsulta {
    /// Hasta cuándo sirve el enlace (segundos Unix).
    vence: i64,
    firma: String,
}

/// `inline; filename="…"` con solo caracteres seguros (el nombre completo va en `filename*`). La extensión es la
/// del tipo que se vio en el contenido: «factura.html» con un PDF adentro baja como «factura.html.pdf» (ASVS 5.2.2).
fn disposicion(nombre: Option<&str>, tipo: TipoArchivo) -> HeaderValue {
    let (extension, otra) = match tipo {
        TipoArchivo::Jpeg => ("jpg", Some("jpeg")),
        TipoArchivo::Png => ("png", None),
        TipoArchivo::Webp => ("webp", None),
        TipoArchivo::Pdf => ("pdf", None),
    };
    let nombre = nombre.unwrap_or("comprobante");
    let propia = nombre
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .is_some_and(|e| e == extension || Some(e.as_str()) == otra);
    let nombre = if propia {
        nombre.to_owned()
    } else {
        format!("{nombre}.{extension}")
    };
    let simple: String = nombre
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let codificado: String = nombre
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    HeaderValue::from_str(&format!(
        "inline; filename=\"{simple}\"; filename*=UTF-8''{codificado}"
    ))
    .unwrap_or(HeaderValue::from_static("inline"))
}

/// Descargar un comprobante con su enlace firmado (el que entregan la subida y la ficha del pedido). No pide
/// sesión: la firma ata la empresa, el archivo y el vencimiento.
#[utoipa::path(get, path = "/archivos/{empresa}/{id}", tag = "archivos", params(
        ("empresa" = i64, Path, description = "Empresa del archivo"),
        ("id" = i64, Path, description = "Archivo"),
        EnlaceConsulta),
    responses((status = 200, description = "El archivo (imagen o PDF)", content_type = "application/octet-stream"),
              (status = 403, description = "El enlace venció (enlace_vencido)", content_type = "application/problem+json"),
              (status = 404, description = "No existe o la firma no corresponde (archivo_no_encontrado)", content_type = "application/problem+json")))]
pub(crate) async fn descargar(
    State(casos): State<Estado>,
    Ruta((empresa, id)): Ruta<(i64, i64)>,
    Consulta(consulta): Consulta<EnlaceConsulta>,
) -> Result<Response, ErrorHttp> {
    let descarga = casos
        .descargar(IdEmpresa::nuevo(empresa), id, consulta.vence, &consulta.firma)
        .await?;
    let tipo = descarga.archivo.tipo;
    let cabeceras = [
        (header::CONTENT_TYPE, HeaderValue::from_static(tipo.mime())),
        (
            header::CONTENT_DISPOSITION,
            disposicion(descarga.archivo.nombre.as_deref(), tipo),
        ),
        // Lo guarda solo el navegador, mientras sirve el enlace.
        (
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=3600"),
        ),
        // El PDF se abre en el visor del navegador, sin ejecutar nada del documento.
        (
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'none'; img-src 'self'; style-src 'unsafe-inline'; sandbox",
            ),
        ),
    ];
    Ok((cabeceras, descarga.contenido).into_response())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_nombre_baja_con_la_extension_del_contenido() {
        for (nombre, tipo, esperado) in [
            (
                Some("recibo de Laura"),
                TipoArchivo::Jpeg,
                "inline; filename=\"recibo_de_Laura.jpg\"; filename*=UTF-8''recibo%20de%20Laura.jpg",
            ),
            (
                Some("foto.JPEG"),
                TipoArchivo::Jpeg,
                "inline; filename=\"foto.JPEG\"; filename*=UTF-8''foto.JPEG",
            ),
            (
                Some("factura.html"),
                TipoArchivo::Pdf,
                "inline; filename=\"factura.html.pdf\"; filename*=UTF-8''factura.html.pdf",
            ),
            (
                Some("pago.png"),
                TipoArchivo::Webp,
                "inline; filename=\"pago.png.webp\"; filename*=UTF-8''pago.png.webp",
            ),
            (
                None,
                TipoArchivo::Png,
                "inline; filename=\"comprobante.png\"; filename*=UTF-8''comprobante.png",
            ),
        ] {
            assert_eq!(disposicion(nombre, tipo), esperado, "{nombre:?}");
        }
    }
}
