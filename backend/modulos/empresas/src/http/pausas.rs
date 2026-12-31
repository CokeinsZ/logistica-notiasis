//! Rutas de las pausas activas (EMP-21): las programa, ve y cancela un administrador.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::Estado;
use crate::aplicacion::{ErrorEmpresas, PausasDeLaEmpresa};
use crate::dominio::pausa::DatosPausa;

/// La pausa activa de una persona.
#[derive(Serialize, ToSchema)]
pub(crate) struct PausaRespuesta {
    id: i64,
    usuario_id: i64,
    /// Su nombre visible en la empresa.
    #[schema(example = "Dalia")]
    nombre: String,
    inicio: String,
    fin: String,
    /// El día y las horas como se programaron (en la zona de la empresa).
    #[schema(example = "2026-12-17")]
    dia: String,
    #[schema(example = "15:00")]
    desde: String,
    #[schema(example = "15:15")]
    hasta: String,
    #[schema(example = 15)]
    minutos: i64,
    /// Ya empezó: la persona no está trabajando.
    en_curso: bool,
}

/// Las pausas activas de la empresa, con su zona horaria.
#[derive(Serialize, ToSchema)]
pub(crate) struct PausasRespuesta {
    pausas: Vec<PausaRespuesta>,
    /// La zona horaria de la empresa (IANA): la fecha y la hora de una pausa se escriben en ella.
    #[schema(example = "America/Bogota")]
    zona: String,
}

fn respuestas(p: PausasDeLaEmpresa) -> Vec<PausaRespuesta> {
    p.pausas
        .into_iter()
        .map(|x| {
            let (inicio, fin) = (p.zona.to_datetime(x.inicio), p.zona.to_datetime(x.fin));
            PausaRespuesta {
                id: x.id,
                usuario_id: x.usuario.valor(),
                nombre: x.nombre,
                inicio: x.inicio.to_string(),
                fin: x.fin.to_string(),
                dia: inicio.date().to_string(),
                desde: inicio.strftime("%H:%M").to_string(),
                hasta: fin.strftime("%H:%M").to_string(),
                minutos: x.fin.duration_since(x.inicio).as_mins(),
                en_curso: x.inicio <= p.ahora,
            }
        })
        .collect()
}

/// Una pausa para unas personas que confirman.
#[derive(Deserialize, ToSchema)]
pub(crate) struct PausaPeticion {
    /// AAAA-MM-DD, en la zona de la empresa.
    #[schema(example = "2026-12-17")]
    fecha: String,
    /// HH:MM, en la zona de la empresa: desde el minuto en curso y hasta 90 días después.
    #[schema(example = "15:00")]
    hora: String,
    /// De 1 a 240.
    #[schema(example = 15)]
    minutos: i64,
    /// Quienes confirman (activas en la empresa), hasta 50.
    usuarios: Vec<i64>,
}

/// Las pausas activas en curso y programadas de la empresa, por inicio, y la zona horaria en la que se programan
/// (EMP-21). Solo el administrador.
#[utoipa::path(get, path = "/pausas", tag = "empresas",
    responses((status = 200, description = "Correcto", body = PausasRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn pausas(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<PausasRespuesta>, ErrorHttp> {
    let pausas = casos.pausas(&actor).await?;
    // La de la configuración siempre es un nombre IANA (si no la conoce, usa la de Colombia).
    let zona = pausas.zona.iana_name().unwrap_or("America/Bogota").to_owned();
    Ok(Json(PausasRespuesta {
        pausas: respuestas(pausas),
        zona,
    }))
}

/// Programar una pausa activa a unas personas que confirman (EMP-21): mientras dura, no trabajan en la empresa. Al
/// empezar se les cierra la sesión y no vuelven a entrar hasta que termine (la API les responde 401 `pausa_activa`); a
/// quien tiene otra empresa donde trabajar solo se le cierra esta (403 `pausa_activa`). Ninguna puede tener otra que se
/// cruce. Solo el administrador.
#[utoipa::path(post, path = "/pausas", tag = "empresas", request_body = PausaPeticion,
    responses((status = 201, description = "Programadas, una por persona", body = [PausaRespuesta]),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Otra pausa se cruzó al mismo tiempo (pausa_cruzada)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos, hora pasada, personas que no confirman o con otra pausa a esa hora (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn programar_pausas(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<PausaPeticion>,
) -> Result<(StatusCode, Json<Vec<PausaRespuesta>>), ErrorHttp> {
    let datos =
        DatosPausa::nuevos(&p.fecha, &p.hora, p.minutos, &p.usuarios).map_err(ErrorEmpresas::Datos)?;
    let programadas = casos.programar_pausas(&actor, datos, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(respuestas(programadas))))
}

/// Cancelar una pausa programada, o terminar ya la que está en curso (EMP-21). Solo el administrador.
#[utoipa::path(delete, path = "/pausas/{id}", tag = "empresas", params(("id" = i64, Path)),
    responses((status = 204, description = "Hecho"),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe o ya terminó (pausa_no_encontrada)", content_type = "application/problem+json")))]
pub(crate) async fn cancelar_pausa(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.cancelar_pausa(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}
