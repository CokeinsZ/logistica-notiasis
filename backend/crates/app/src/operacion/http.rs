//! `GET /api/v1/plataforma/operacion` (superadministradores: todo) y `GET /api/salud/operacion` (público: solo si
//! hay algo grave en los respaldos o el worker, sin detalles, para un monitor externo).

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use jiff::Timestamp;
use plataforma::http::{ConSuperadministrador, ErrorHttp};
use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::{LecturaRespaldos, Operacion, Panorama, Paso, Problema};

/// El último resultado de un paso de los respaldos.
#[derive(Serialize, ToSchema)]
pub(crate) struct PasoDeRespaldoRespuesta {
    ok: bool,
    fin: String,
    /// La última vez que salió bien.
    ultimo_ok: Option<String>,
    error: Option<String>,
    archivo: Option<String>,
    bytes: Option<u64>,
    filas: Option<u64>,
}

impl From<&Paso> for PasoDeRespaldoRespuesta {
    fn from(p: &Paso) -> Self {
        Self {
            ok: p.ok,
            fin: p.fin.to_string(),
            ultimo_ok: p.ultimo_ok.map(|t| t.to_string()),
            error: p.error.clone(),
            archivo: p.archivo.clone(),
            bytes: p.bytes,
            filas: p.filas,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RespaldosRespuesta {
    /// `false` si no hay `estado.json` o no se pudo leer.
    leido: bool,
    respaldo: Option<PasoDeRespaldoRespuesta>,
    /// La prueba de restauración (semanal).
    prueba: Option<PasoDeRespaldoRespuesta>,
    /// La copia externa; `null` si no está configurada.
    remoto: Option<PasoDeRespaldoRespuesta>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct FallidosRespuesta {
    tipo: String,
    cuantos: i64,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct WorkerRespuesta {
    /// El último trabajo terminado: el worker termina uno por minuto.
    ultimo_terminado: Option<String>,
    pendientes: i64,
    /// Pendientes que debían salir hace más de 10 minutos.
    atrasados: i64,
    en_proceso: i64,
    /// Los que agotaron sus intentos en las últimas 24 horas.
    fallidos: Vec<FallidosRespuesta>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct CuentaEnOperacionRespuesta {
    id: i64,
    nombre: String,
    activa: bool,
    token_rechazado: bool,
    pausada_hasta: Option<String>,
    fallos_seguidos: i16,
    ultimo_error: Option<String>,
    /// La última vuelta que terminó bien (o en parte).
    ultima_vuelta: Option<String>,
    historial_completo: bool,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct EmpresaEnOperacionRespuesta {
    id: i64,
    nombre: String,
    /// `activa`, `suspendida` o `cerrada`.
    estado: String,
    miembros_activos: i64,
    /// Pedidos creados en los últimos 7 días (hoy incluido).
    pedidos_semana: i64,
    /// Gestiones de los últimos 7 días (hoy incluido).
    gestiones_semana: i64,
    cuentas: Vec<CuentaEnOperacionRespuesta>,
}

/// La operación de la plataforma (OPS-03).
#[derive(Serialize, ToSchema)]
pub(crate) struct OperacionRespuesta {
    revisado_en: String,
    /// Sin problemas graves.
    bien: bool,
    /// Primero los graves.
    problemas: Vec<Problema>,
    respaldos: RespaldosRespuesta,
    worker: WorkerRespuesta,
    empresas: Vec<EmpresaEnOperacionRespuesta>,
}

impl From<&Panorama> for OperacionRespuesta {
    fn from(p: &Panorama) -> Self {
        let problemas = p.problemas();
        let estado = match &p.respaldos {
            LecturaRespaldos::Leido(estado) => Some(estado.as_ref()),
            _ => None,
        };
        let paso = |f: fn(&super::EstadoRespaldos) -> Option<&Paso>| {
            estado.and_then(f).map(PasoDeRespaldoRespuesta::from)
        };
        Self {
            revisado_en: p.revisado_en.to_string(),
            bien: problemas.iter().all(|x| !x.grave),
            respaldos: RespaldosRespuesta {
                leido: estado.is_some(),
                respaldo: paso(|e| e.respaldo.as_ref()),
                prueba: paso(|e| e.prueba.as_ref()),
                remoto: paso(|e| e.remoto.as_ref()),
            },
            problemas,
            worker: WorkerRespuesta {
                ultimo_terminado: p.cola.ultimo_terminado.map(|t| t.to_string()),
                pendientes: p.cola.pendientes,
                atrasados: p.cola.atrasados,
                en_proceso: p.cola.en_proceso,
                fallidos: p
                    .cola
                    .fallidos
                    .iter()
                    .map(|(tipo, cuantos)| FallidosRespuesta {
                        tipo: tipo.clone(),
                        cuantos: *cuantos,
                    })
                    .collect(),
            },
            empresas: p
                .empresas
                .iter()
                .map(|e| EmpresaEnOperacionRespuesta {
                    id: e.empresa.id.valor(),
                    nombre: e.empresa.nombre.clone(),
                    estado: e.empresa.estado.clone(),
                    miembros_activos: e.empresa.miembros_activos,
                    pedidos_semana: e.pedidos_semana,
                    gestiones_semana: e.gestiones_semana,
                    cuentas: e
                        .cuentas
                        .iter()
                        .map(|c| CuentaEnOperacionRespuesta {
                            id: c.id,
                            nombre: c.nombre.clone(),
                            activa: c.activa,
                            token_rechazado: c.token_rechazado_en.is_some(),
                            pausada_hasta: c
                                .pausada_hasta
                                .filter(|h| *h > p.revisado_en)
                                .map(|t| t.to_string()),
                            fallos_seguidos: c.fallos_seguidos,
                            ultimo_error: c.ultimo_error.clone(),
                            ultima_vuelta: c.ultima_vuelta.map(|t| t.to_string()),
                            historial_completo: c.historial_completo,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// Respaldos, worker y, por empresa, su actividad y sus cuentas de Dropi (OPS-03, superadministradores).
#[utoipa::path(get, path = "/api/v1/plataforma/operacion", tag = "operacion",
    responses((status = 200, description = "Correcto", body = OperacionRespuesta)))]
pub(crate) async fn operacion_de_la_plataforma(
    State(operacion): State<Operacion>,
    ConSuperadministrador(_): ConSuperadministrador,
) -> Result<Json<OperacionRespuesta>, ErrorHttp> {
    let panorama = operacion.completa(Timestamp::now()).await.map_err(|error| {
        tracing::error!(error = %error, "no se pudo revisar la operación");
        ErrorHttp::interno()
    })?;
    Ok(Json(OperacionRespuesta::from(&panorama)))
}

/// Los respaldos están al día y el worker trabaja (para un monitor externo). Sin detalles: están en Plataforma →
/// Operación.
#[utoipa::path(get, path = "/api/salud/operacion", tag = "salud",
    responses(
        (status = 200, description = "Nada grave", example = json!({"estado": "bien"})),
        (status = 503, description = "Algo grave en los respaldos o el worker", example = json!({"estado": "revisar"}))
    ))]
pub(crate) async fn salud_de_la_operacion(State(operacion): State<Operacion>) -> (StatusCode, Json<Value>) {
    match operacion.basica(Timestamp::now()).await {
        Ok(panorama) if panorama.problemas().iter().all(|p| !p.grave) => {
            (StatusCode::OK, Json(json!({ "estado": "bien" })))
        }
        Ok(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "estado": "revisar" })),
        ),
        Err(error) => {
            tracing::warn!(error = %error, "no se pudo revisar la operación");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "estado": "sin_base_de_datos" })),
            )
        }
    }
}
