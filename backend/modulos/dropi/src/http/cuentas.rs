//! Las cuentas de Dropi de la empresa (DRO-01, DRO-02 y DRO-14, solo administradores). El token se pega al
//! conectar o al cambiarlo y nunca vuelve a salir: la respuesta trae sus últimos 4 caracteres.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use jiff::civil::Date;
use nucleo::ErrorDeCampo;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::Estado;
use crate::aplicacion::puertos::{Cuenta, Pais};
use crate::aplicacion::{DatosDeCuenta, DatosDeEdicion, ErrorDropi};
use crate::dominio::Configuracion;

/// Un país donde opera Dropi, con su moneda y su zona horaria (ADR 0014).
#[derive(Serialize, ToSchema)]
pub(crate) struct PaisDropiRespuesta {
    #[schema(example = "CO")]
    codigo: String,
    #[schema(example = "Colombia")]
    nombre: String,
    #[schema(example = "COP")]
    moneda: String,
    #[schema(example = "America/Bogota")]
    zona_horaria: String,
}

impl From<Pais> for PaisDropiRespuesta {
    fn from(p: Pais) -> Self {
        Self {
            codigo: p.codigo,
            nombre: p.nombre,
            moneda: p.moneda,
            zona_horaria: p.zona_horaria,
        }
    }
}

/// Cada cuánto corre cada estrategia (minutos) y qué horas son «el día» en la zona de la cuenta (DRO-02).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
pub(crate) struct ConfiguracionDeCuenta {
    /// Pedidos creados hoy, de día (1 a 60).
    #[schema(example = 2)]
    nuevos_dia_min: u16,
    /// De noche (5 a 240).
    #[schema(example = 15)]
    nuevos_noche_min: u16,
    /// Pedidos que cambiaron de estado hoy, de día (2 a 60).
    #[schema(example = 5)]
    cambios_dia_min: u16,
    /// De noche (5 a 240).
    #[schema(example = 30)]
    cambios_noche_min: u16,
    /// «PENDIENTE CONFIRMACION» de los últimos 7 días, solo de día (1 a 60).
    #[schema(example = 2)]
    pendientes_dia_min: u16,
    /// Hora en que empieza el día (0 a 23).
    #[schema(example = 7)]
    dia_desde: u8,
    /// Hora en que termina (1 a 24, sin incluirla).
    #[schema(example = 21)]
    dia_hasta: u8,
}

impl From<Configuracion> for ConfiguracionDeCuenta {
    fn from(c: Configuracion) -> Self {
        Self {
            nuevos_dia_min: c.nuevos_dia_min,
            nuevos_noche_min: c.nuevos_noche_min,
            cambios_dia_min: c.cambios_dia_min,
            cambios_noche_min: c.cambios_noche_min,
            pendientes_dia_min: c.pendientes_dia_min,
            dia_desde: c.dia_desde,
            dia_hasta: c.dia_hasta,
        }
    }
}

impl From<ConfiguracionDeCuenta> for Configuracion {
    fn from(c: ConfiguracionDeCuenta) -> Self {
        Self {
            nuevos_dia_min: c.nuevos_dia_min,
            nuevos_noche_min: c.nuevos_noche_min,
            cambios_dia_min: c.cambios_dia_min,
            cambios_noche_min: c.cambios_noche_min,
            pendientes_dia_min: c.pendientes_dia_min,
            dia_desde: c.dia_desde,
            dia_hasta: c.dia_hasta,
        }
    }
}

/// La última prueba del token.
#[derive(Serialize, ToSchema)]
pub(crate) struct PruebaDeCuentaRespuesta {
    /// RFC 3339.
    en: String,
    ok: bool,
    /// Qué respondió Dropi, para el diagnóstico.
    detalle: Option<String>,
}

/// Una cuenta de Dropi de la empresa. El token nunca sale: solo sus últimos 4 caracteres.
#[derive(Serialize, ToSchema)]
pub(crate) struct CuentaDropiRespuesta {
    id: i64,
    nombre: String,
    #[schema(example = "CO")]
    pais: String,
    #[schema(example = "COP")]
    moneda: String,
    #[schema(example = "America/Bogota")]
    zona_horaria: String,
    #[schema(example = "a1b2")]
    token_final: String,
    /// Cuándo Dropi rechazó el token (RFC 3339): la cuenta no sincroniza hasta que le pongan otro.
    token_rechazado_en: Option<String>,
    activa: bool,
    configuracion: ConfiguracionDeCuenta,
    /// Desde qué día (AAAA-MM-DD) se trae el historial.
    historial_desde: Option<String>,
    /// El siguiente día que va a traer el historial (AAAA-MM-DD).
    historial_cursor: Option<String>,
    historial_completo_en: Option<String>,
    /// DIN-03 · Los pedidos que esperan que se pida su detalle a Dropi (la ganancia exacta y el costo del día del
    /// pedido), al terminar la última vuelta: mientras tanto van con la ganancia estimada.
    detalles_pendientes: u32,
    prueba: Option<PruebaDeCuentaRespuesta>,
    fallos_seguidos: u16,
    /// En pausa por fallas seguidas hasta (RFC 3339).
    pausada_hasta: Option<String>,
    ultimo_error: Option<String>,
    version: i32,
    creado_en: String,
}

impl From<Cuenta> for CuentaDropiRespuesta {
    fn from(c: Cuenta) -> Self {
        Self {
            id: c.id,
            nombre: c.nombre,
            pais: c.pais,
            moneda: c.moneda,
            zona_horaria: c.zona_horaria,
            token_final: c.token_final,
            token_rechazado_en: c.token_rechazado_en.map(|t| t.to_string()),
            activa: c.activa,
            configuracion: c.configuracion.into(),
            historial_desde: c.historial_desde.map(|d| d.to_string()),
            historial_cursor: c.historial_cursor.map(|d| d.to_string()),
            historial_completo_en: c.historial_completo_en.map(|t| t.to_string()),
            detalles_pendientes: c.detalles_pendientes,
            prueba: c.prueba.map(|p| PruebaDeCuentaRespuesta {
                en: p.en.to_string(),
                ok: p.ok,
                detalle: p.detalle,
            }),
            fallos_seguidos: c.fallos_seguidos,
            pausada_hasta: c.pausada_hasta.map(|t| t.to_string()),
            ultimo_error: c.ultimo_error,
            version: c.version,
            creado_en: c.creado_en.to_string(),
        }
    }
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

/// Conectar una cuenta: el token se prueba en seguida (el resultado llega a la cuenta en segundos).
#[derive(Deserialize, ToSchema)]
pub(crate) struct CuentaDropiPeticion {
    #[schema(example = "Tienda principal")]
    nombre: String,
    #[schema(example = "CO")]
    pais: String,
    /// El token de integración, como se copia de Dropi.
    token: String,
    /// Desde qué día traer el historial (AAAA-MM-DD); sin él, solo desde hoy.
    #[serde(default)]
    #[schema(example = "2026-01-01")]
    historial_desde: Option<String>,
    /// Sin ella, la de siempre (2, 15, 5, 30 y 2 minutos; el día de 7 a 21).
    #[serde(default)]
    configuracion: Option<ConfiguracionDeCuenta>,
}

/// Cambiar una cuenta, con la `version` que se leyó. Sin `token` (o vacío) queda el que tiene.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionCuentaDropiPeticion {
    version: i32,
    nombre: String,
    #[serde(default)]
    token: Option<String>,
    activa: bool,
    #[serde(default)]
    historial_desde: Option<String>,
    configuracion: ConfiguracionDeCuenta,
}

/// Los países donde se puede conectar una cuenta de Dropi (para el asistente).
#[utoipa::path(get, path = "/dropi/paises", tag = "dropi",
    responses((status = 200, description = "Correcto", body = [PaisDropiRespuesta]),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn paises_dropi(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<PaisDropiRespuesta>>, ErrorHttp> {
    let paises = casos.paises(&actor).await?;
    Ok(Json(paises.into_iter().map(Into::into).collect()))
}

/// Las cuentas de Dropi de la empresa (DRO-01). Sin el token: solo sus últimos 4 caracteres.
#[utoipa::path(get, path = "/dropi/cuentas", tag = "dropi",
    responses((status = 200, description = "Correcto", body = [CuentaDropiRespuesta]),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn cuentas_dropi(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<CuentaDropiRespuesta>>, ErrorHttp> {
    let cuentas = casos.cuentas(&actor).await?;
    Ok(Json(cuentas.into_iter().map(Into::into).collect()))
}

/// Conectar una cuenta de Dropi (DRO-01, DRO-02 y DRO-14): guarda el token cifrado y lo prueba. Si trae
/// `historial_desde`, empieza a traer el historial (DRO-05). Queda en la auditoría (sin el token).
#[utoipa::path(post, path = "/dropi/cuentas", tag = "dropi", request_body = CuentaDropiPeticion,
    responses((status = 201, description = "Creada", body = CuentaDropiRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Ya hay una con ese nombre (nombre_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_cuenta_dropi(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<CuentaDropiPeticion>,
) -> Result<(StatusCode, Json<CuentaDropiRespuesta>), ErrorHttp> {
    let historial_desde =
        fecha(p.historial_desde.as_deref(), "historial_desde").map_err(|e| ErrorDropi::Datos(vec![e]))?;
    let datos = DatosDeCuenta {
        nombre: p.nombre,
        pais: p.pais,
        token: p.token,
        historial_desde,
        configuracion: p.configuracion.map(Into::into).unwrap_or_default(),
    };
    let cuenta = casos.crear_cuenta(&actor, datos, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(cuenta.into())))
}

/// Cambiar una cuenta de Dropi (DRO-02): nombre, configuración, historial, si está activa o el token.
/// Guardarla quita la pausa por fallas; con un token nuevo, se vuelve a probar.
#[utoipa::path(put, path = "/dropi/cuentas/{id}", tag = "dropi", params(("id" = i64, Path)),
    request_body = EdicionCuentaDropiPeticion,
    responses((status = 200, description = "Correcto", body = CuentaDropiRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (cuenta_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona la cambió (registro_cambiado) o ya hay otra con ese nombre (nombre_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_cuenta_dropi(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionCuentaDropiPeticion>,
) -> Result<Json<CuentaDropiRespuesta>, ErrorHttp> {
    let historial_desde =
        fecha(p.historial_desde.as_deref(), "historial_desde").map_err(|e| ErrorDropi::Datos(vec![e]))?;
    let datos = DatosDeEdicion {
        nombre: p.nombre,
        token: p.token,
        activa: p.activa,
        historial_desde,
        configuracion: p.configuracion.into(),
    };
    let cuenta = casos
        .editar_cuenta(&actor, id, p.version, datos, acceso.ip)
        .await?;
    Ok(Json(cuenta.into()))
}

/// Probar el token de una cuenta (DRO-14) con la misma consulta del sistema actual. Responde `202` en
/// seguida; el resultado queda en `prueba` de la cuenta (y llega por el tema `dropi` de los eventos).
#[utoipa::path(post, path = "/dropi/cuentas/{id}/prueba", tag = "dropi", params(("id" = i64, Path)),
    responses((status = 202, description = "La prueba quedó en la cola"),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (cuenta_no_encontrada)", content_type = "application/problem+json")))]
pub(crate) async fn probar_cuenta_dropi(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.probar_cuenta(&actor, id).await?;
    Ok(StatusCode::ACCEPTED)
}
