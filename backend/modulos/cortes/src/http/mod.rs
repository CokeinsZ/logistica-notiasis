//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traduce entre HTTP y los
//! casos de uso: sin reglas de negocio.
//!
//! - `GET /cortes` (COR-03, `ver_desempeno`) y `POST /cortes` (COR-02, administradores).
//! - `GET /cortes/horas` (`ver_desempeno`) y `PUT /cortes/horas` (CFG-02, administradores).

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use jiff::civil::Date;
use nucleo::texto::normalizar;
use nucleo::{ErrorDeCampo, IdUsuario};
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::{ConEmpresa, Consulta, ContextoDeAcceso, CuerpoJson, ErrorHttp};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::{CasosDeUso, CortesDelPeriodo, ErrorCortes, HorasConVersion};
use crate::dominio::{Cuentas, Fila, texto};

pub(crate) type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI: las dos salen de la misma lista. Cada `routes!` junta solo
/// los métodos de una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(cortes_del_periodo, tomar_corte))
        .routes(routes!(horas_de_cortes, cambiar_horas_de_cortes))
}

#[derive(OpenApi)]
#[openapi(tags((name = "cortes", description = "Cortes: fotos de los números de la empresa a horas programadas (o cuando un administrador lo pide), de la plataforma y de la gestión por persona")))]
struct Documentacion;

/// Las horas a las que se toman solos los cortes, en la zona de la empresa. Al guardar se envía la `version` que
/// se leyó.
#[derive(Serialize, Deserialize, ToSchema)]
pub(crate) struct HorasDeCortesCuerpo {
    /// «HH:MM», de la más temprana a la más tarde (hasta 12).
    #[schema(example = json!(["08:00", "12:00", "18:00"]))]
    gestion: Vec<String>,
    #[schema(example = json!(["08:00", "12:00", "18:00", "23:55"]))]
    plataforma: Vec<String>,
    version: String,
}

impl From<HorasConVersion> for HorasDeCortesCuerpo {
    fn from(h: HorasConVersion) -> Self {
        let lista = |horas: &[jiff::civil::Time]| horas.iter().map(|x| texto(*x)).collect();
        Self {
            gestion: lista(&h.horas.gestion),
            plataforma: lista(&h.horas.plataforma),
            version: h.version,
        }
    }
}

/// Las horas de los cortes (CFG-02). Pide `ver_desempeno`.
#[utoipa::path(get, path = "/cortes/horas", tag = "cortes",
    responses((status = 200, description = "Correcto", body = HorasDeCortesCuerpo),
              (status = 403, description = "Sin `ver_desempeno` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn horas_de_cortes(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<HorasDeCortesCuerpo>, ErrorHttp> {
    Ok(Json(casos.horas(&actor).await?.into()))
}

/// Cambiar las horas de los cortes (CFG-02, administradores). Si otra persona las cambió antes, 409.
#[utoipa::path(put, path = "/cortes/horas", tag = "cortes", request_body = HorasDeCortesCuerpo,
    responses((status = 200, description = "Correcto", body = HorasDeCortesCuerpo),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona las cambió (registro_cambiado)", content_type = "application/problem+json"),
              (status = 422, description = "Una hora mal escrita o más de 12 (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn cambiar_horas_de_cortes(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(h): CuerpoJson<HorasDeCortesCuerpo>,
) -> Result<Json<HorasDeCortesCuerpo>, ErrorHttp> {
    Ok(Json(
        casos
            .cambiar_horas(&actor, &h.gestion, &h.plataforma, &h.version, acceso.ip)
            .await?
            .into(),
    ))
}

/// Un periodo de días (los dos incluidos), en la zona de la empresa.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct PeriodoDeCortesPeticion {
    /// El primer día (AAAA-MM-DD). Sin él, 6 días antes de hoy.
    desde: Option<String>,
    /// El último día (AAAA-MM-DD). Sin él, hoy.
    hasta: Option<String>,
}

fn fecha(texto: Option<&str>, campo: &str) -> Result<Option<Date>, ErrorDeCampo> {
    match texto.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some(t) => t
            .parse::<Date>()
            .map(Some)
            .map_err(|_| ErrorDeCampo::nuevo(campo, "Escribe la fecha como AAAA-MM-DD.")),
    }
}

/// Lo que se cuenta de cada quien en un corte de gestión.
#[derive(Serialize, ToSchema)]
pub(crate) struct FilaDeCorteRespuesta {
    /// `persona`, `sin_marcar` (las salidas que nadie marcó) o `equipo`.
    #[schema(example = "persona")]
    fila: &'static str,
    usuario_id: Option<i64>,
    /// El nombre de la persona; «Sin marcar» o «Equipo» en las otras filas.
    nombre: String,
    /// Pedidos distintos con avisos o programados desde el corte de gestión anterior del día.
    gestionados_corte: u32,
    confirmados_corte: u32,
    cancelados_corte: u32,
    /// Pedidos distintos con avisos o programados en el día.
    gestionados_dia: u32,
    confirmados_dia: u32,
    cancelados_dia: u32,
    /// Cuántos avisos y programados registró en el día.
    registros_dia: u32,
    /// Cuántos registros de cada resultado (`aviso_1`, `aviso_2`, `programado`) y cuántos esperando anticipo
    /// (`esperando_anticipo`).
    resultados: Vec<ResultadoUsadoRespuesta>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct ResultadoUsadoRespuesta {
    #[schema(example = "aviso_1")]
    resultado: String,
    registros: u32,
}

/// Un corte: los números de la plataforma en ese momento y, si es de gestión, una fila por persona.
#[derive(Serialize, ToSchema)]
pub(crate) struct CorteRespuesta {
    id: i64,
    /// `gestion` o `plataforma`.
    #[schema(example = "gestion")]
    tipo: &'static str,
    /// El día del corte en la zona de la empresa.
    fecha: String,
    /// La hora programada («HH:MM»); `null` si lo tomó una persona.
    hora_programada: Option<String>,
    /// La hora a la que se tomó, en la zona de la empresa.
    #[schema(example = "12:00")]
    hora: String,
    /// RFC 3339.
    tomado_en: String,
    /// Quien lo tomó, si lo pidió una persona.
    tomado_por: Option<String>,
    pendientes: u32,
    /// Pendientes creados hoy.
    verde: u32,
    /// Creados hace 1 día.
    amarillo: u32,
    /// Creados hace 2 días.
    naranja: u32,
    /// Creados hace 3 días o más.
    rojo: u32,
    creados_dia: u32,
    /// De los creados hoy, los que avanzaron (ni pendientes ni cancelados).
    confirmados_de_creados: u32,
    cancelados_de_creados: u32,
    por_despachar: u32,
    en_camino: u32,
    en_oficina: u32,
    novedad: u32,
    /// Los que pasaron hoy a entregado.
    entregados_dia: u32,
    devoluciones_dia: u32,
    /// Las salidas de pendiente de hoy, marcadas o no.
    confirmados_dia: u32,
    cancelados_dia: u32,
    /// Solo en los de gestión: las personas por nombre, «Sin marcar» y «Equipo» al final.
    filas: Vec<FilaDeCorteRespuesta>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct CortesRespuesta {
    /// El día de la empresa.
    hoy: String,
    desde: String,
    hasta: String,
    /// Del más nuevo al más viejo.
    cortes: Vec<CorteRespuesta>,
}

/// El orden fijo de los resultados.
const RESULTADOS: [&str; 4] = ["aviso_1", "aviso_2", "programado", "esperando_anticipo"];

fn fila_respuesta(fila: Fila, c: Cuentas, nombres: &HashMap<IdUsuario, String>) -> FilaDeCorteRespuesta {
    let (clave, usuario_id, nombre) = match fila {
        Fila::Persona(u) => (
            "persona",
            Some(u.valor()),
            nombres.get(&u).cloned().unwrap_or_default(),
        ),
        Fila::SinMarcar => ("sin_marcar", None, "Sin marcar".to_owned()),
        Fila::Equipo => ("equipo", None, "Equipo".to_owned()),
    };
    let mut resultados: Vec<ResultadoUsadoRespuesta> = c
        .resultados
        .into_iter()
        .map(|(resultado, registros)| ResultadoUsadoRespuesta { resultado, registros })
        .collect();
    resultados.sort_by_key(|r| {
        RESULTADOS
            .iter()
            .position(|x| *x == r.resultado)
            .unwrap_or(RESULTADOS.len())
    });
    FilaDeCorteRespuesta {
        fila: clave,
        usuario_id,
        nombre,
        gestionados_corte: c.gestionados_corte,
        confirmados_corte: c.confirmados_corte,
        cancelados_corte: c.cancelados_corte,
        gestionados_dia: c.gestionados_dia,
        confirmados_dia: c.confirmados_dia,
        cancelados_dia: c.cancelados_dia,
        registros_dia: c.registros_dia,
        resultados,
    }
}

impl From<CortesDelPeriodo> for CortesRespuesta {
    fn from(p: CortesDelPeriodo) -> Self {
        let nombres = &p.nombres;
        let zona = &p.zona;
        Self {
            hoy: p.hoy.to_string(),
            desde: p.desde.to_string(),
            hasta: p.hasta.to_string(),
            cortes: p
                .cortes
                .into_iter()
                .map(|corte| {
                    let d = corte.datos;
                    let s = d.plataforma.semaforo;
                    let mut filas = d.filas;
                    // Las personas por nombre; «Sin marcar» y «Equipo» al final.
                    filas.sort_by_cached_key(|(fila, _)| match fila {
                        Fila::Persona(u) => (
                            0,
                            normalizar(nombres.get(u).map(String::as_str).unwrap_or_default()),
                            u.valor(),
                        ),
                        Fila::SinMarcar => (1, String::new(), 0),
                        Fila::Equipo => (2, String::new(), 0),
                    });
                    CorteRespuesta {
                        id: corte.id,
                        tipo: d.tipo.clave(),
                        fecha: d.fecha.to_string(),
                        hora_programada: d.hora_programada.map(texto),
                        hora: texto(zona.to_datetime(d.tomado_en).time()),
                        tomado_en: d.tomado_en.to_string(),
                        tomado_por: d.tomado_por.map(|u| nombres.get(&u).cloned().unwrap_or_default()),
                        pendientes: d.plataforma.pendientes,
                        verde: s.verde,
                        amarillo: s.amarillo,
                        naranja: s.naranja,
                        rojo: s.rojo,
                        creados_dia: d.plataforma.creados_dia,
                        confirmados_de_creados: d.plataforma.confirmados_de_creados,
                        cancelados_de_creados: d.plataforma.cancelados_de_creados,
                        por_despachar: d.plataforma.por_despachar,
                        en_camino: d.plataforma.en_camino,
                        en_oficina: d.plataforma.en_oficina,
                        novedad: d.plataforma.novedad,
                        entregados_dia: d.plataforma.entregados_dia,
                        devoluciones_dia: d.plataforma.devoluciones_dia,
                        confirmados_dia: d.plataforma.confirmados_dia,
                        cancelados_dia: d.plataforma.cancelados_dia,
                        filas: filas
                            .into_iter()
                            .map(|(fila, c)| fila_respuesta(fila, c, nombres))
                            .collect(),
                    }
                })
                .collect(),
        }
    }
}

/// Los cortes de un periodo (COR-03), del más nuevo al más viejo. Por omisión, los últimos 7 días; si empieza
/// más de 120 días antes de `hasta`, empieza 120 días antes. Pide `ver_desempeno`.
#[utoipa::path(get, path = "/cortes", tag = "cortes", params(PeriodoDeCortesPeticion),
    responses((status = 200, description = "Correcto", body = CortesRespuesta),
              (status = 403, description = "Sin `ver_desempeno` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Una fecha mal escrita, o la inicial después de la final (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn cortes_del_periodo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(p): Consulta<PeriodoDeCortesPeticion>,
) -> Result<Json<CortesRespuesta>, ErrorHttp> {
    let desde = fecha(p.desde.as_deref(), "desde");
    let hasta = fecha(p.hasta.as_deref(), "hasta");
    let (desde, hasta) = match (desde, hasta) {
        (Ok(d), Ok(h)) => (d, h),
        (d, h) => {
            return Err(ErrorCortes::Datos([d.err(), h.err()].into_iter().flatten().collect()).into());
        }
    };
    Ok(Json(casos.cortes(&actor, desde, hasta).await?.into()))
}

/// Tomar un corte ahora (COR-02, administradores): el de gestión y el de plataforma a la vez, como el botón del
/// sistema anterior. Devuelve los dos cortes.
#[utoipa::path(post, path = "/cortes", tag = "cortes",
    responses((status = 201, description = "Tomados", body = CortesRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn tomar_corte(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
) -> Result<(StatusCode, Json<CortesRespuesta>), ErrorHttp> {
    let tomados = casos.tomar_ahora(&actor, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(tomados.into())))
}
