//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI: avisos y cambios en vivo, y
//! las plantillas de WhatsApp (`plantillas`).

mod plantillas;

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Sse;
use axum::response::sse::{Event, KeepAlive};
use futures_util::Stream;
use futures_util::StreamExt;
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::{ConEmpresa, ConSesion, ContextoDeAcceso, EmpresaPedida, ErrorHttp, Ruta};
use serde::Serialize;
use tokio_stream::wrappers::BroadcastStream;
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::CasosDeUso;
use crate::infraestructura::oyente::{CentralDeEventos, TEMA_TODO};

#[derive(Debug, Clone)]
pub(crate) struct Estado {
    pub(crate) casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
    pub(crate) central: CentralDeEventos,
}

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda
/// sin documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de
/// una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(mis_avisos))
        .routes(routes!(marcar_leido))
        .routes(routes!(eventos))
        .routes(routes!(plantillas::plantillas, plantillas::crear_plantilla))
        .routes(routes!(
            plantillas::editar_plantilla,
            plantillas::borrar_plantilla
        ))
}

#[derive(OpenApi)]
#[openapi(tags((name = "avisos", description = "Avisos internos, cambios en vivo y plantillas de WhatsApp")))]
struct Documentacion;

/// Un aviso para la persona.
#[derive(Serialize, ToSchema)]
struct AvisoRespuesta {
    id: i64,
    empresa_id: Option<i64>,
    #[schema(example = "miembro_pendiente")]
    tipo: String,
    titulo: String,
    detalle: Option<String>,
    /// Ruta de la app a la que lleva el aviso.
    enlace: Option<String>,
    creado_en: String,
    leido: bool,
}

/// Mis avisos (NOT-05): los de la empresa de `X-Notiasis-Empresa` y los de plataforma, sin leer primero.
#[utoipa::path(get, path = "/avisos", tag = "avisos", responses((status = 200, description = "Correcto", body = [AvisoRespuesta])))]
async fn mis_avisos(
    State(estado): State<Estado>,
    ConSesion(sesion): ConSesion,
    acceso: ContextoDeAcceso,
) -> Result<Json<Vec<AvisoRespuesta>>, ErrorHttp> {
    let empresa = match acceso.empresa {
        EmpresaPedida::Actor(actor) => Some(actor.empresa),
        EmpresaPedida::Ninguna | EmpresaPedida::NoEncontrada | EmpresaPedida::EnPausa => None,
    };
    let avisos = estado.casos.mis_avisos(&sesion, empresa).await?;
    Ok(Json(
        avisos
            .into_iter()
            .map(|a| AvisoRespuesta {
                id: a.id,
                empresa_id: a.empresa_id,
                tipo: a.tipo,
                titulo: a.titulo,
                detalle: a.detalle,
                enlace: a.enlace,
                creado_en: a.creado_en.to_string(),
                leido: a.leido,
            })
            .collect(),
    ))
}

/// Marcar un aviso como leído.
#[utoipa::path(post, path = "/avisos/{id}/leido", tag = "avisos", params(("id" = i64, Path)),
    responses((status = 204, description = "Hecho"), (status = 404, description = "No existe", content_type = "application/problem+json")))]
async fn marcar_leido(
    State(estado): State<Estado>,
    ConSesion(sesion): ConSesion,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    estado.casos.marcar_leido(&sesion, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Cada conexión de eventos en vivo se corta a los 15 minutos: el navegador se reconecta solo y la
/// sesión y la membresía se vuelven a comprobar (si se cerró la sesión o bloquearon a la persona,
/// deja de recibir).
const DURACION_DE_UNA_CONEXION: Duration = Duration::from_secs(15 * 60);
/// Cuánto espera el navegador para reconectarse.
const ESPERA_PARA_RECONECTAR: Duration = Duration::from_secs(2);

/// Cambios en vivo de la empresa (NOT-04), por SSE. La empresa va en `?empresa=` porque
/// `EventSource` no envía cabeceras. Cada evento `cambio` trae el tema que cambió.
#[utoipa::path(get, path = "/eventos", tag = "avisos",
    params(("empresa" = i64, Query, description = "Empresa (como X-Notiasis-Empresa)")),
    responses((status = 200, description = "Correcto", content_type = "text/event-stream")))]
async fn eventos(
    State(estado): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let empresa = actor.empresa.valor();
    let cambios = BroadcastStream::new(estado.central.suscribir()).filter_map(move |recibido| async move {
        match recibido {
            Ok(evento) if evento.es_para(empresa) => {
                Some(Ok(Event::default().event("cambio").data(evento.tema)))
            }
            Ok(_) => None,
            // Se perdieron eventos (la conexión iba lenta): que la pantalla recargue todo.
            Err(_) => Some(Ok(Event::default().event("cambio").data(TEMA_TODO))),
        }
    });
    let saludo = futures_util::stream::once(async {
        Ok(Event::default()
            .event("conectado")
            .data("ok")
            .retry(ESPERA_PARA_RECONECTAR))
    });
    let corte = tokio::time::sleep(DURACION_DE_UNA_CONEXION);
    Sse::new(saludo.chain(cambios).take_until(corte))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(25)))
}
