//! El estado de la sincronización y sus ejecuciones (DRO-09), y lo que una persona pide sin quedarse
//! esperando (`202`): «Traer de Dropi» (DRO-06), conciliar (DRO-08), recargar el historial (DRO-10) y
//! actualizar un pedido desde su ficha (DRO-07). Lo hace el worker; las pantallas se enteran por el tema
//! `dropi` de los eventos.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConEmpresa, Consulta, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::Estado;
use crate::aplicacion::puertos::{Conciliacion, Cuenta, Ejecucion};
use crate::aplicacion::{EstadoDeSincronizacion, TipoDeSincronizacion};

/// Cómo va una cuenta.
#[derive(Serialize, ToSchema)]
pub(crate) struct EstadoDeCuentaRespuesta {
    id: i64,
    nombre: String,
    #[schema(example = "CO")]
    pais: String,
    #[schema(example = "America/Bogota")]
    zona_horaria: String,
    activa: bool,
    /// Dropi rechazó el token (RFC 3339): no sincroniza hasta que un administrador ponga otro.
    token_rechazado_en: Option<String>,
    /// En pausa por fallas seguidas hasta (RFC 3339).
    pausada_hasta: Option<String>,
    fallos_seguidos: u16,
    ultimo_error: Option<String>,
    /// Tiene una vuelta en curso.
    sincronizando: bool,
    /// Cuándo empezó la última pasada completa de cada estrategia (RFC 3339).
    pendientes_en: Option<String>,
    nuevos_en: Option<String>,
    cambios_en: Option<String>,
    conciliacion_en: Option<String>,
    /// Días que le faltan a la conciliación en curso.
    conciliacion_pendiente: u32,
    /// El historial: desde qué día, por cuál va y cuándo terminó (AAAA-MM-DD y RFC 3339).
    historial_desde: Option<String>,
    historial_cursor: Option<String>,
    historial_completo_en: Option<String>,
    /// DIN-03 · Los pedidos que esperan que se pida su detalle a Dropi (su ganancia exacta), al terminar la última
    /// vuelta: mientras tanto van con la ganancia estimada.
    detalles_pendientes: u32,
}

impl From<Cuenta> for EstadoDeCuentaRespuesta {
    fn from(c: Cuenta) -> Self {
        let ts = |t: Option<jiff::Timestamp>| t.map(|t| t.to_string());
        Self {
            id: c.id,
            nombre: c.nombre,
            pais: c.pais,
            zona_horaria: c.zona_horaria,
            activa: c.activa,
            token_rechazado_en: ts(c.token_rechazado_en),
            pausada_hasta: ts(c.pausada_hasta),
            fallos_seguidos: c.fallos_seguidos,
            ultimo_error: c.ultimo_error,
            sincronizando: c.sincronizando,
            pendientes_en: ts(c.ultimas.pendientes_en),
            nuevos_en: ts(c.ultimas.nuevos_en),
            cambios_en: ts(c.ultimas.cambios_en),
            conciliacion_en: ts(c.ultimas.conciliacion_en),
            conciliacion_pendiente: c.conciliacion_pendiente,
            historial_desde: c.historial_desde.map(|d| d.to_string()),
            historial_cursor: c.historial_cursor.map(|d| d.to_string()),
            historial_completo_en: ts(c.historial_completo_en),
            detalles_pendientes: c.detalles_pendientes,
        }
    }
}

/// La conciliación de un día (DRO-08): cuántos pedidos creados ese día tenía Dropi y cuántos había
/// guardados, y qué se corrigió. Sin diferencias: `nuevos` y `retirados` en cero.
#[derive(Serialize, ToSchema)]
pub(crate) struct ConciliacionRespuesta {
    cuenta: i64,
    /// AAAA-MM-DD.
    dia: String,
    en_dropi: u32,
    guardados: u32,
    nuevos: u32,
    actualizados: u32,
    retirados: u32,
    revisado_en: String,
}

impl From<Conciliacion> for ConciliacionRespuesta {
    fn from(k: Conciliacion) -> Self {
        Self {
            cuenta: k.cuenta,
            dia: k.dia.to_string(),
            en_dropi: k.en_dropi,
            guardados: k.guardados,
            nuevos: k.nuevos,
            actualizados: k.actualizados,
            retirados: k.retirados,
            revisado_en: k.revisado_en.to_string(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct EstadoDeSincronizacionRespuesta {
    cuentas: Vec<EstadoDeCuentaRespuesta>,
    /// Las de los últimos 14 días, del más nuevo al más viejo.
    conciliaciones: Vec<ConciliacionRespuesta>,
}

impl From<EstadoDeSincronizacion> for EstadoDeSincronizacionRespuesta {
    fn from(e: EstadoDeSincronizacion) -> Self {
        Self {
            cuentas: e.cuentas.into_iter().map(Into::into).collect(),
            conciliaciones: e.conciliaciones.into_iter().map(Into::into).collect(),
        }
    }
}

/// Una vuelta de la sincronización de una cuenta.
#[derive(Serialize, ToSchema)]
pub(crate) struct EjecucionRespuesta {
    id: i64,
    cuenta: i64,
    /// `pedidos`, `pendientes`, `nuevos`, `cambios`, `conciliacion` o `historial`.
    estrategias: Vec<String>,
    /// La pidió una persona.
    solicitada: bool,
    /// `en_curso`, `exitosa`, `parcial` (se le acabó el turno: sigue en la siguiente) o `fallida`.
    estado: String,
    iniciada_en: String,
    terminada_en: Option<String>,
    peticiones: u32,
    pedidos_recibidos: u32,
    pedidos_nuevos: u32,
    pedidos_actualizados: u32,
    pedidos_retirados: u32,
    cambios_de_grupo: u32,
    /// Veces que esperó por el límite de Dropi.
    esperas_por_limite: u32,
    error: Option<String>,
}

impl From<Ejecucion> for EjecucionRespuesta {
    fn from(e: Ejecucion) -> Self {
        Self {
            id: e.id,
            cuenta: e.cuenta,
            estrategias: e.estrategias.iter().map(|x| x.clave().to_owned()).collect(),
            solicitada: e.solicitada,
            estado: e.estado.clave().to_owned(),
            iniciada_en: e.iniciada_en.to_string(),
            terminada_en: e.terminada_en.map(|t| t.to_string()),
            peticiones: e.conteos.peticiones,
            pedidos_recibidos: e.conteos.pedidos_recibidos,
            pedidos_nuevos: e.conteos.pedidos_nuevos,
            pedidos_actualizados: e.conteos.pedidos_actualizados,
            pedidos_retirados: e.conteos.pedidos_retirados,
            cambios_de_grupo: e.conteos.cambios_de_grupo,
            esperas_por_limite: e.conteos.esperas_por_limite,
            error: e.error,
        }
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct FiltroEjecuciones {
    /// Solo las de esta cuenta.
    #[serde(default)]
    cuenta: Option<i64>,
}

/// Qué sincronización se pide.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TipoDeSincronizacionPeticion {
    /// «Traer de Dropi»: pendientes, nuevos y cambios ya (`ver_pedidos` o `gestionar_pedidos`).
    Rapida,
    /// Revisar los 7 días anteriores y corregir (administradores).
    Conciliacion,
    /// Volver a traer el historial desde hoy hasta su fecha (administradores).
    Historial,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct SincronizacionPeticion {
    tipo: TipoDeSincronizacionPeticion,
    /// Sin ella, todas las cuentas que sincronizan.
    #[serde(default)]
    cuenta: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct SincronizacionPedidaRespuesta {
    /// A cuántas cuentas se les pidió.
    cuentas: u32,
}

/// Cómo va la sincronización de cada cuenta y las conciliaciones de los últimos 14 días (DRO-09).
#[utoipa::path(get, path = "/dropi/estado", tag = "dropi",
    responses((status = 200, description = "Correcto", body = EstadoDeSincronizacionRespuesta),
              (status = 403, description = "Sin `ver_pedidos` ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn estado_de_sincronizacion(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<EstadoDeSincronizacionRespuesta>, ErrorHttp> {
    let estado = casos.estado(&actor).await?;
    Ok(Json(estado.into()))
}

/// Las últimas 50 vueltas de la sincronización, de la más nueva a la más vieja (DRO-09).
#[utoipa::path(get, path = "/dropi/ejecuciones", tag = "dropi", params(FiltroEjecuciones),
    responses((status = 200, description = "Correcto", body = [EjecucionRespuesta]),
              (status = 403, description = "Sin `ver_pedidos` ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn ejecuciones_dropi(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(filtro): Consulta<FiltroEjecuciones>,
) -> Result<Json<Vec<EjecucionRespuesta>>, ErrorHttp> {
    let ejecuciones = casos.ejecuciones(&actor, filtro.cuenta).await?;
    Ok(Json(ejecuciones.into_iter().map(Into::into).collect()))
}

/// Pedir una sincronización sin quedarse esperando (DRO-06, DRO-08 y DRO-10). Responde `202` en seguida;
/// lo hace el worker, primero que lo planificado.
#[utoipa::path(post, path = "/dropi/sincronizaciones", tag = "dropi", request_body = SincronizacionPeticion,
    responses((status = 202, description = "Quedó en la cola", body = SincronizacionPedidaRespuesta),
              (status = 403, description = "Sin permiso para ese tipo (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe la cuenta (cuenta_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "La cuenta no sincroniza (cuenta_detenida) o no hay cuentas que sincronicen (sin_cuentas_dropi)", content_type = "application/problem+json"),
              (status = 422, description = "La cuenta no tiene fecha de historial (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn pedir_sincronizacion(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    CuerpoJson(p): CuerpoJson<SincronizacionPeticion>,
) -> Result<(StatusCode, Json<SincronizacionPedidaRespuesta>), ErrorHttp> {
    let tipo = match p.tipo {
        TipoDeSincronizacionPeticion::Rapida => TipoDeSincronizacion::Rapida,
        TipoDeSincronizacionPeticion::Conciliacion => TipoDeSincronizacion::Conciliacion,
        TipoDeSincronizacionPeticion::Historial => TipoDeSincronizacion::Historial,
    };
    let cuentas = casos.sincronizar(&actor, tipo, p.cuenta).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(SincronizacionPedidaRespuesta { cuentas }),
    ))
}

/// «Actualizar de Dropi» desde la ficha (DRO-07, `gestionar_pedidos`): trae el pedido con su historial de
/// estados en la siguiente vuelta de su cuenta. Responde `202` en seguida.
#[utoipa::path(post, path = "/pedidos/{id}/refresco", tag = "dropi", params(("id" = i64, Path)),
    responses((status = 202, description = "Quedó en la cola"),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe o no es de Dropi (pedido_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Su cuenta no sincroniza (cuenta_detenida)", content_type = "application/problem+json")))]
pub(crate) async fn refrescar_pedido(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.refrescar_pedido(&actor, id).await?;
    Ok(StatusCode::ACCEPTED)
}
