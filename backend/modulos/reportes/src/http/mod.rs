//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traduce entre HTTP y los
//! casos de uso: sin reglas de negocio.
//!
//! - `tablero`: `GET /tablero/ahora`, `GET /tablero/periodo` y `GET /tablero/transportadoras-por-ciudad` (ENV-10)
//!   (`ver_pedidos`).
//! - `desempeno`: `GET /desempeno/hoy`, `GET /desempeno`, `GET /desempeno/motivos` (REP-07) y
//!   `GET /desempeno/efectividad` (REP-06) (`ver_desempeno`).
//! - `calculadora`: `GET /calculadora/cifras` (CAL-05) (`ver_pedidos`; el dinero, con `ver_valores`).
//! - `dinero`: las respuestas del dinero (fase 11) y `GET /tablero/rentabilidad` (DIN-07) (`ver_pedidos` y
//!   `ver_valores`).
//! - `novedades`: `GET /novedades/analisis` (NOV-02 a NOV-05) (`ver_pedidos`).

mod calculadora;
mod desempeno;
mod dinero;
mod novedades;
mod tablero;

use std::sync::Arc;

use jiff::civil::Date;
use nucleo::ErrorDeCampo;
use plataforma::base_datos::UnidadDeTrabajo;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::{CasosDeUso, ErrorReportes};
use crate::dominio::PorGrupo;

pub(crate) type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI: las dos salen de la misma lista. Cada `routes!` junta solo
/// los métodos de una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(tablero::tablero_ahora))
        .routes(routes!(tablero::tablero_del_periodo))
        .routes(routes!(tablero::transportadoras_por_ciudad))
        .routes(routes!(desempeno::desempeno_de_hoy))
        .routes(routes!(desempeno::desempeno_por_dia))
        .routes(routes!(desempeno::motivos_de_cancelacion))
        .routes(routes!(desempeno::efectividad_real))
        .routes(routes!(calculadora::cifras_de_la_calculadora))
        .routes(routes!(dinero::rentabilidad))
        .routes(routes!(novedades::analisis_de_novedades))
}

#[derive(OpenApi)]
#[openapi(tags((name = "reportes", description = "El tablero de pedidos (por grupo, día, transportadora, ciudad y estado, con los duplicados, y cómo le fue a cada transportadora en cada ciudad), el desempeño del equipo con los motivos de cancelación, las cifras reales para la calculadora y el análisis de novedades")))]
struct Documentacion;

/// Un periodo de días (los dos incluidos), en la zona de la empresa.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct PeriodoPeticion {
    /// El primer día (AAAA-MM-DD).
    desde: Option<String>,
    /// El último día (AAAA-MM-DD).
    hasta: Option<String>,
}

/// Una fecha AAAA-MM-DD opcional.
fn fecha(texto: Option<&str>, campo: &str) -> Result<Option<Date>, ErrorDeCampo> {
    match texto.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some(t) => t
            .parse::<Date>()
            .map(Some)
            .map_err(|_| ErrorDeCampo::nuevo(campo, "Escribe la fecha como AAAA-MM-DD.")),
    }
}

impl PeriodoPeticion {
    fn de(desde: Option<String>, hasta: Option<String>) -> Self {
        Self { desde, hasta }
    }

    fn fechas(&self) -> Result<(Option<Date>, Option<Date>), ErrorReportes> {
        let desde = fecha(self.desde.as_deref(), "desde");
        let hasta = fecha(self.hasta.as_deref(), "hasta");
        match (desde, hasta) {
            (Ok(d), Ok(h)) => Ok((d, h)),
            (d, h) => Err(ErrorReportes::Datos(
                [d.err(), h.err()].into_iter().flatten().collect(),
            )),
        }
    }
}

/// Una suma de dinero en una moneda (nunca se suman monedas distintas).
#[derive(Serialize, ToSchema)]
pub(crate) struct ValorPorMonedaRespuesta {
    #[schema(example = "COP")]
    pub(crate) moneda: String,
    /// En la unidad menor de la moneda.
    pub(crate) total: i64,
}

/// Cuántos pedidos hay en cada grupo.
#[derive(Serialize, ToSchema)]
pub(crate) struct ConteoPorGrupo {
    pendiente_confirmacion: u32,
    cancelado: u32,
    por_despachar: u32,
    en_camino: u32,
    en_oficina: u32,
    novedad: u32,
    entregado: u32,
    devolucion: u32,
    indemnizado_perdido: u32,
    sin_estado: u32,
    /// Todos.
    total: u32,
    /// Lo que avanzó: el total sin los pendientes ni los cancelados.
    confirmados: u32,
}

impl From<PorGrupo> for ConteoPorGrupo {
    fn from(g: PorGrupo) -> Self {
        Self {
            total: g.total(),
            confirmados: g.confirmados(),
            pendiente_confirmacion: g.pendiente_confirmacion,
            cancelado: g.cancelado,
            por_despachar: g.por_despachar,
            en_camino: g.en_camino,
            en_oficina: g.en_oficina,
            novedad: g.novedad,
            entregado: g.entregado,
            devolucion: g.devolucion,
            indemnizado_perdido: g.indemnizado_perdido,
            sin_estado: g.sin_estado,
        }
    }
}
