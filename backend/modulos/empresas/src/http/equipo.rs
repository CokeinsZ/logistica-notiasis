//! Rutas del equipo: miembros, permisos, enlaces de acceso, invitaciones y perfiles.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use contratos::acceso::{Permiso, Rol};
use nucleo::IdUsuario;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{EnlaceGeneradoRespuesta, Estado, InvitacionRespuesta, perfil_respuesta, tipo_invitacion};
use crate::aplicacion::equipo_dto::{
    AccionMiembro, CambiosMiembro, DatosPerfil, MiembroDetalle, NuevosPermisos,
};

/// Un miembro de la empresa.
#[derive(Serialize, ToSchema)]
pub(crate) struct MiembroRespuesta {
    usuario_id: i64,
    /// Con lo que entra (usuario o correo).
    usuario: Option<String>,
    /// Nombre de la cuenta.
    nombre: Option<String>,
    /// Cómo lo ve el equipo.
    nombre_visible: String,
    rol: Rol,
    /// `pendiente`, `activo` o `bloqueado`.
    estado: String,
    es_propietario: bool,
    permisos: Vec<Permiso>,
    /// La cuenta ya tiene contraseña (si no, necesita su enlace de activación).
    cuenta_activada: bool,
    ultimo_acceso_en: Option<String>,
    creado_en: String,
}

impl From<MiembroDetalle> for MiembroRespuesta {
    fn from(d: MiembroDetalle) -> Self {
        Self {
            usuario_id: d.miembro.usuario.valor(),
            usuario: d.cuenta.as_ref().map(|c| c.usuario.clone()),
            nombre: d.cuenta.as_ref().map(|c| c.nombre.clone()),
            cuenta_activada: d.cuenta.as_ref().is_some_and(|c| c.tiene_contrasena),
            nombre_visible: d.miembro.nombre_visible,
            rol: d.miembro.rol,
            estado: d.miembro.estado.clave().into(),
            es_propietario: d.miembro.es_propietario,
            permisos: d.permisos,
            ultimo_acceso_en: d.miembro.ultimo_acceso_en.map(|t| t.to_string()),
            creado_en: d.miembro.creado_en.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AccionMiembroPeticion {
    Aprobar,
    Bloquear,
    Reactivar,
}

/// Lo que llegue se cambia; lo demás queda igual.
#[derive(Deserialize, ToSchema)]
pub(crate) struct CambiosMiembroPeticion {
    accion: Option<AccionMiembroPeticion>,
    rol: Option<Rol>,
    nombre_visible: Option<String>,
}

/// Una lista de permisos o un perfil (reemplaza los permisos del miembro).
#[derive(Deserialize, ToSchema)]
pub(crate) struct PermisosPeticion {
    permisos: Option<Vec<Permiso>>,
    perfil: Option<i64>,
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TipoInvitacionPeticion {
    Personal,
    Abierta,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct InvitacionPeticion {
    tipo: TipoInvitacionPeticion,
    /// Solo en las personales (las abiertas entran como confirmadores pendientes).
    rol: Option<Rol>,
    perfil: Option<i64>,
    nombre_sugerido: Option<String>,
}

/// Una invitación nueva. El código solo se entrega esta vez: con él se arma el enlace.
#[derive(Serialize, ToSchema)]
pub(crate) struct InvitacionCreadaRespuesta {
    invitacion: InvitacionRespuesta,
    codigo: String,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct PerfilPeticion {
    nombre: String,
    descripcion: Option<String>,
    permisos: Vec<Permiso>,
}

impl From<PerfilPeticion> for DatosPerfil {
    fn from(p: PerfilPeticion) -> Self {
        Self {
            nombre: p.nombre,
            descripcion: p.descripcion,
            permisos: p.permisos,
        }
    }
}

/// Un perfil de permisos.
#[derive(Serialize, ToSchema)]
pub(crate) struct PerfilRespuesta {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    pub(crate) descripcion: Option<String>,
    pub(crate) permisos: Vec<Permiso>,
}

/// Los miembros, pendientes primero (EMP-10, administradores).
#[utoipa::path(get, path = "/miembros", tag = "empresas",
    responses((status = 200, description = "Correcto", body = [MiembroRespuesta]), (status = 403, description = "Sin permiso", content_type = "application/problem+json")))]
pub(crate) async fn miembros(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<MiembroRespuesta>>, ErrorHttp> {
    Ok(Json(
        casos
            .miembros(&actor)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

/// Aprobar, bloquear o reactivar; cambiar el rol o el nombre visible (EMP-11, EMP-12, EMP-16).
#[utoipa::path(patch, path = "/miembros/{usuario}", tag = "empresas", params(("usuario" = i64, Path)),
    request_body = CambiosMiembroPeticion,
    responses((status = 204, description = "Hecho"), (status = 404, description = "No existe", content_type = "application/problem+json"), (status = 409, description = "Conflicto con el estado actual", content_type = "application/problem+json")))]
pub(crate) async fn actualizar_miembro(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(usuario): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<CambiosMiembroPeticion>,
) -> Result<StatusCode, ErrorHttp> {
    let cambios = CambiosMiembro {
        accion: p.accion.map(|a| match a {
            AccionMiembroPeticion::Aprobar => AccionMiembro::Aprobar,
            AccionMiembroPeticion::Bloquear => AccionMiembro::Bloquear,
            AccionMiembroPeticion::Reactivar => AccionMiembro::Reactivar,
        }),
        rol: p.rol,
        nombre_visible: p.nombre_visible,
    };
    casos
        .actualizar_miembro(&actor, IdUsuario::nuevo(usuario), cambios, acceso.ip)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Reemplazar los permisos por una lista o por un perfil (EMP-13, EMP-14).
#[utoipa::path(put, path = "/miembros/{usuario}/permisos", tag = "empresas", params(("usuario" = i64, Path)),
    request_body = PermisosPeticion,
    responses((status = 200, description = "Correcto", body = [Permiso]), (status = 404, description = "No existe", content_type = "application/problem+json")))]
pub(crate) async fn asignar_permisos(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(usuario): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<PermisosPeticion>,
) -> Result<Json<Vec<Permiso>>, ErrorHttp> {
    let nuevos = match (p.perfil, p.permisos) {
        (Some(perfil), _) => NuevosPermisos::Perfil(perfil),
        (None, Some(lista)) => NuevosPermisos::Lista(lista),
        (None, None) => NuevosPermisos::Lista(Vec::new()),
    };
    Ok(Json(
        casos
            .asignar_permisos(&actor, IdUsuario::nuevo(usuario), nuevos, acceso.ip)
            .await?,
    ))
}

/// Enlace de activación o de restablecimiento para un miembro (IDN-07).
#[utoipa::path(post, path = "/miembros/{usuario}/enlace-acceso", tag = "empresas", params(("usuario" = i64, Path)),
    responses((status = 200, description = "Correcto", body = EnlaceGeneradoRespuesta), (status = 403, description = "enlace_no_permitido", content_type = "application/problem+json")))]
pub(crate) async fn enlace_de_acceso(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(usuario): Ruta<i64>,
) -> Result<Json<EnlaceGeneradoRespuesta>, ErrorHttp> {
    Ok(Json(
        casos
            .enlace_de_acceso(&actor, IdUsuario::nuevo(usuario), acceso.ip)
            .await?
            .into(),
    ))
}

/// Invitaciones vigentes (EMP-07, EMP-08).
#[utoipa::path(get, path = "/invitaciones", tag = "empresas", responses((status = 200, description = "Correcto", body = [InvitacionRespuesta])))]
pub(crate) async fn invitaciones(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<InvitacionRespuesta>>, ErrorHttp> {
    Ok(Json(
        casos
            .invitaciones(&actor)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

/// Crear una invitación personal o el enlace abierto de la empresa (EMP-07, EMP-08).
#[utoipa::path(post, path = "/invitaciones", tag = "empresas", request_body = InvitacionPeticion,
    responses((status = 201, description = "Creado", body = InvitacionCreadaRespuesta), (status = 404, description = "No existe", content_type = "application/problem+json")))]
pub(crate) async fn crear_invitacion(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<InvitacionPeticion>,
) -> Result<(StatusCode, Json<InvitacionCreadaRespuesta>), ErrorHttp> {
    let creada = casos
        .crear_invitacion(
            &actor,
            tipo_invitacion(p.tipo),
            p.rol.unwrap_or(Rol::Confirmador),
            p.perfil,
            p.nombre_sugerido,
            acceso.ip,
        )
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(InvitacionCreadaRespuesta {
            invitacion: creada.invitacion.into(),
            codigo: creada.codigo,
        }),
    ))
}

/// Revocar una invitación.
#[utoipa::path(delete, path = "/invitaciones/{id}", tag = "empresas", params(("id" = i64, Path)),
    responses((status = 204, description = "Hecho"), (status = 404, description = "No existe", content_type = "application/problem+json")))]
pub(crate) async fn revocar_invitacion(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.revocar_invitacion(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Perfiles de permisos (EMP-15).
#[utoipa::path(get, path = "/perfiles", tag = "empresas", responses((status = 200, description = "Correcto", body = [PerfilRespuesta])))]
pub(crate) async fn perfiles(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<PerfilRespuesta>>, ErrorHttp> {
    Ok(Json(
        casos
            .perfiles(&actor)
            .await?
            .into_iter()
            .map(perfil_respuesta)
            .collect(),
    ))
}

#[utoipa::path(post, path = "/perfiles", tag = "empresas", request_body = PerfilPeticion,
    responses((status = 201, description = "Creado", body = PerfilRespuesta), (status = 409, description = "Conflicto con el estado actual", content_type = "application/problem+json")))]
pub(crate) async fn crear_perfil(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<PerfilPeticion>,
) -> Result<(StatusCode, Json<PerfilRespuesta>), ErrorHttp> {
    let perfil = casos.crear_perfil(&actor, p.into(), acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(perfil_respuesta(perfil))))
}

#[utoipa::path(put, path = "/perfiles/{id}", tag = "empresas", params(("id" = i64, Path)), request_body = PerfilPeticion,
    responses((status = 200, description = "Correcto", body = PerfilRespuesta), (status = 404, description = "No existe", content_type = "application/problem+json")))]
pub(crate) async fn editar_perfil(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<PerfilPeticion>,
) -> Result<Json<PerfilRespuesta>, ErrorHttp> {
    Ok(Json(perfil_respuesta(
        casos.editar_perfil(&actor, id, p.into(), acceso.ip).await?,
    )))
}

#[utoipa::path(delete, path = "/perfiles/{id}", tag = "empresas", params(("id" = i64, Path)),
    responses((status = 204, description = "Hecho"), (status = 404, description = "No existe", content_type = "application/problem+json")))]
pub(crate) async fn borrar_perfil(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.borrar_perfil(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}
