//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traducen entre
//! HTTP y los casos de uso. Los códigos de invitación van en el cuerpo, nunca en la URL.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use contratos::acceso::{Permiso, Rol};
use identidad::api::{EnlaceGenerado, Proposito};
use nucleo::{IdEmpresa, IdUsuario};
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::{
    ConEmpresa, ConSesion, ConSuperadministrador, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta,
};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::puertos::{EmpresaConUso, Invitacion, MiEmpresa, Perfil};
use crate::aplicacion::{CambioDeEstado, CasosDeUso, DatosEmpresaNueva, PersonaNueva, Propietario};
use crate::dominio::{Empresa, TipoInvitacion};

mod equipo;
mod pausas;

type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda
/// sin documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de
/// una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(mis_empresas))
        .routes(routes!(salir))
        .routes(routes!(consultar_invitacion))
        .routes(routes!(aceptar_invitacion))
        .routes(routes!(mi_empresa, editar_empresa))
        .routes(routes!(transferir_propiedad))
        .routes(routes!(equipo::miembros))
        .routes(routes!(equipo::actualizar_miembro))
        .routes(routes!(equipo::asignar_permisos))
        .routes(routes!(equipo::enlace_de_acceso))
        .routes(routes!(equipo::invitaciones, equipo::crear_invitacion))
        .routes(routes!(equipo::revocar_invitacion))
        .routes(routes!(equipo::perfiles, equipo::crear_perfil))
        .routes(routes!(equipo::editar_perfil, equipo::borrar_perfil))
        .routes(routes!(pausas::pausas, pausas::programar_pausas))
        .routes(routes!(pausas::cancelar_pausa))
        .routes(routes!(empresas_de_la_plataforma, crear_empresa))
        .routes(routes!(cambiar_estado_empresa))
}

#[derive(OpenApi)]
#[openapi(tags((name = "empresas", description = "Empresas, equipo, invitaciones, perfiles y superadministración")))]
struct Documentacion;

/// Una empresa donde trabaja la persona (selector).
#[derive(Serialize, ToSchema)]
struct MiEmpresaRespuesta {
    id: i64,
    nombre: String,
    /// `pendiente`, `activa`, `suspendida` o `cerrada`.
    estado_empresa: String,
    /// `pendiente`, `activo` o `bloqueado`.
    estado_miembro: String,
    rol: Rol,
    es_propietario: bool,
    /// Permisos efectivos (el administrador los tiene todos): con ellos se arma el menú.
    permisos: Vec<Permiso>,
    /// Se puede trabajar en ella (miembro activo de una empresa activa).
    disponible: bool,
    /// Por qué la plataforma la inhabilitó. Solo lo ve el propietario (los demás hablan con él).
    motivo_suspension: Option<String>,
    /// EMP-21 · Tu pausa activa en curso o la próxima en esta empresa (si confirmas): mientras dura, no trabajas aquí.
    pausa: Option<MiPausaRespuesta>,
}

/// EMP-21 · Cuándo empieza y termina una pausa activa.
#[derive(Serialize, ToSchema)]
struct MiPausaRespuesta {
    inicio: String,
    fin: String,
}

impl From<MiEmpresa> for MiEmpresaRespuesta {
    fn from(e: MiEmpresa) -> Self {
        Self {
            id: e.id.valor(),
            nombre: e.nombre,
            disponible: e.estado_empresa.clave() == "activa" && e.estado_miembro.clave() == "activo",
            estado_empresa: e.estado_empresa.clave().into(),
            estado_miembro: e.estado_miembro.clave().into(),
            permisos: if e.rol == Rol::Administrador {
                Permiso::TODOS.to_vec()
            } else {
                e.permisos
            },
            rol: e.rol,
            es_propietario: e.es_propietario,
            motivo_suspension: e.motivo_suspension,
            pausa: e.pausa.map(|(inicio, fin)| MiPausaRespuesta {
                inicio: inicio.to_string(),
                fin: fin.to_string(),
            }),
        }
    }
}

/// Datos de la empresa.
#[derive(Serialize, ToSchema)]
struct EmpresaRespuesta {
    id: i64,
    nombre: String,
    nit: Option<String>,
    estado: String,
}

impl From<Empresa> for EmpresaRespuesta {
    fn from(e: Empresa) -> Self {
        Self {
            id: e.id.valor(),
            nombre: e.nombre,
            nit: e.nit,
            estado: e.estado.clave().into(),
        }
    }
}

/// Datos de una cuenta nueva (para quien no tiene sesión).
#[derive(Deserialize, ToSchema)]
struct PersonaPeticion {
    usuario: String,
    nombre: String,
    contrasena: String,
}

impl From<PersonaPeticion> for PersonaNueva {
    fn from(p: PersonaPeticion) -> Self {
        Self {
            usuario: p.usuario,
            nombre: p.nombre,
            contrasena: p.contrasena,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct CreadaRespuesta {
    empresa_id: i64,
}

#[derive(Deserialize, ToSchema)]
struct CodigoInvitacionPeticion {
    codigo: String,
}

#[derive(Serialize, ToSchema)]
struct InvitacionPublicaRespuesta {
    empresa: String,
    /// `personal` (entra activa) o `abierta` (queda pendiente de aprobación).
    tipo: String,
    nombre_sugerido: Option<String>,
}

#[derive(Deserialize, ToSchema)]
struct AceptarInvitacionPeticion {
    codigo: String,
    /// Sin sesión, los datos de la cuenta nueva.
    persona: Option<PersonaPeticion>,
    /// Cómo te verá el equipo (por omisión, tu nombre).
    nombre_visible: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct UnidoRespuesta {
    empresa_id: i64,
    /// `activo` (invitación personal) o `pendiente` (enlace abierto).
    estado: String,
}

#[derive(Deserialize, ToSchema)]
struct EdicionEmpresaPeticion {
    nombre: String,
    nit: Option<String>,
}

#[derive(Deserialize, ToSchema)]
struct PropietarioPeticion {
    usuario_id: i64,
}

/// Una empresa con su uso (superadministración).
#[derive(Serialize, ToSchema)]
struct EmpresaPlataformaRespuesta {
    id: i64,
    nombre: String,
    nit: Option<String>,
    estado: String,
    motivo_suspension: Option<String>,
    creado_en: String,
    miembros_activos: i64,
    miembros_pendientes: i64,
}

impl From<EmpresaConUso> for EmpresaPlataformaRespuesta {
    fn from(u: EmpresaConUso) -> Self {
        Self {
            id: u.empresa.id.valor(),
            nombre: u.empresa.nombre,
            nit: u.empresa.nit,
            estado: u.empresa.estado.clave().into(),
            motivo_suspension: u.empresa.motivo_suspension,
            creado_en: u.empresa.creado_en.to_string(),
            miembros_activos: u.miembros_activos,
            miembros_pendientes: u.miembros_pendientes,
        }
    }
}

#[derive(Deserialize, ToSchema)]
struct PropietarioNuevoPeticion {
    usuario: String,
    /// Si llega, se crea la cuenta (sin contraseña: se devuelve su enlace de activación).
    nombre: Option<String>,
}

#[derive(Deserialize, ToSchema)]
struct NuevaEmpresaPeticion {
    nombre: String,
    nit: Option<String>,
    propietario: PropietarioNuevoPeticion,
    /// Llenar Envíos con las transportadoras, recomendaciones por ciudad y oficinas de ejemplo (las de la
    /// tienda con que empezó la plataforma, en Colombia). Si no viene, sí.
    #[serde(default = "con_ejemplos_por_omision")]
    con_ejemplos: bool,
}

fn con_ejemplos_por_omision() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum AccionEmpresa {
    /// Inhabilitar (p. ej. por falta de pago): nadie de la empresa puede entrar; los datos se conservan.
    Suspender,
    /// Volver a habilitar una empresa inhabilitada.
    Reactivar,
    Cerrar,
}

#[derive(Deserialize, ToSchema)]
struct CambioEstadoPeticion {
    accion: AccionEmpresa,
    /// Obligatorio al inhabilitar (p. ej. «Falta de pago»).
    motivo: Option<String>,
}

/// Un enlace de activación o restablecimiento (el código solo se muestra esta vez).
#[derive(Serialize, ToSchema)]
pub(crate) struct EnlaceGeneradoRespuesta {
    codigo: String,
    proposito: Proposito,
    expira_en: String,
}

impl From<EnlaceGenerado> for EnlaceGeneradoRespuesta {
    fn from(e: EnlaceGenerado) -> Self {
        Self {
            codigo: e.codigo,
            proposito: e.proposito,
            expira_en: e.expira_en.to_string(),
        }
    }
}

/// Una invitación vigente.
#[derive(Serialize, ToSchema)]
pub(crate) struct InvitacionRespuesta {
    id: i64,
    tipo: String,
    rol: Rol,
    perfil_id: Option<i64>,
    nombre_sugerido: Option<String>,
    usos: i32,
    creada_en: String,
    expira_en: String,
}

impl From<Invitacion> for InvitacionRespuesta {
    fn from(i: Invitacion) -> Self {
        Self {
            id: i.id,
            tipo: i.tipo.clave().into(),
            rol: i.rol,
            perfil_id: i.perfil,
            nombre_sugerido: i.nombre_sugerido,
            usos: i.usos,
            creada_en: i.creada_en.to_string(),
            expira_en: i.expira_en.to_string(),
        }
    }
}

/// Las empresas donde trabajo (EMP-05), para elegir con cuál.
#[utoipa::path(get, path = "/yo/empresas", tag = "empresas", responses((status = 200, description = "Correcto", body = [MiEmpresaRespuesta])))]
async fn mis_empresas(
    State(casos): State<Estado>,
    ConSesion(sesion): ConSesion,
) -> Result<Json<Vec<MiEmpresaRespuesta>>, ErrorHttp> {
    Ok(Json(
        casos
            .mis_empresas(&sesion)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

/// Salir de una empresa (EMP-18).
#[utoipa::path(delete, path = "/yo/empresas/{id}", tag = "empresas", params(("id" = i64, Path)),
    responses((status = 204, description = "Hecho"), (status = 409, description = "El propietario no puede salir", content_type = "application/problem+json")))]
async fn salir(
    State(casos): State<Estado>,
    ConSesion(sesion): ConSesion,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.salir(&sesion, IdEmpresa::nuevo(id), acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A qué empresa invita un enlace (no lo gasta).
#[utoipa::path(post, path = "/registro/invitacion/consulta", tag = "empresas", request_body = CodigoInvitacionPeticion,
    responses((status = 200, description = "Correcto", body = InvitacionPublicaRespuesta), (status = 404, description = "invitacion_invalida", content_type = "application/problem+json")))]
async fn consultar_invitacion(
    State(casos): State<Estado>,
    CuerpoJson(p): CuerpoJson<CodigoInvitacionPeticion>,
) -> Result<Json<InvitacionPublicaRespuesta>, ErrorHttp> {
    let invitacion = casos.consultar_invitacion(&p.codigo).await?;
    Ok(Json(InvitacionPublicaRespuesta {
        empresa: invitacion.empresa,
        tipo: invitacion.tipo.clave().into(),
        nombre_sugerido: invitacion.nombre_sugerido,
    }))
}

/// Aceptar una invitación (EMP-07, EMP-09), con la sesión abierta o con una cuenta nueva.
#[utoipa::path(post, path = "/registro/invitacion", tag = "empresas", request_body = AceptarInvitacionPeticion,
    responses((status = 200, description = "Correcto", body = UnidoRespuesta), (status = 404, description = "No existe", content_type = "application/problem+json"),
              (status = 409, description = "Conflicto con el estado actual", content_type = "application/problem+json"), (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
async fn aceptar_invitacion(
    State(casos): State<Estado>,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<AceptarInvitacionPeticion>,
) -> Result<Json<UnidoRespuesta>, ErrorHttp> {
    let (empresa, estado) = casos
        .aceptar_invitacion(
            &p.codigo,
            acceso.sesion.as_ref(),
            p.persona.map(Into::into),
            p.nombre_visible,
            acceso.ip,
        )
        .await?;
    Ok(Json(UnidoRespuesta {
        empresa_id: empresa.valor(),
        estado: estado.clave().into(),
    }))
}

/// La empresa con la que se trabaja.
#[utoipa::path(get, path = "/empresa", tag = "empresas", responses((status = 200, description = "Correcto", body = EmpresaRespuesta)))]
async fn mi_empresa(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<EmpresaRespuesta>, ErrorHttp> {
    Ok(Json(casos.mi_empresa(&actor).await?.into()))
}

/// Editar el nombre y el NIT (EMP-06, administradores).
#[utoipa::path(put, path = "/empresa", tag = "empresas", request_body = EdicionEmpresaPeticion,
    responses((status = 200, description = "Correcto", body = EmpresaRespuesta), (status = 403, description = "Sin permiso", content_type = "application/problem+json")))]
async fn editar_empresa(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<EdicionEmpresaPeticion>,
) -> Result<Json<EmpresaRespuesta>, ErrorHttp> {
    Ok(Json(
        casos
            .editar_empresa(&actor, &p.nombre, p.nit.as_deref(), acceso.ip)
            .await?
            .into(),
    ))
}

/// Transferir la propiedad (EMP-17, solo el propietario).
#[utoipa::path(post, path = "/empresa/propietario", tag = "empresas", request_body = PropietarioPeticion,
    responses((status = 204, description = "Hecho"), (status = 403, description = "Sin permiso", content_type = "application/problem+json")))]
async fn transferir_propiedad(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<PropietarioPeticion>,
) -> Result<StatusCode, ErrorHttp> {
    casos
        .transferir_propiedad(&actor, IdUsuario::nuevo(p.usuario_id), acceso.ip)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Las empresas de la plataforma con su uso (EMP-04, superadministradores).
#[utoipa::path(get, path = "/plataforma/empresas", tag = "empresas", responses((status = 200, description = "Correcto", body = [EmpresaPlataformaRespuesta])))]
async fn empresas_de_la_plataforma(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
) -> Result<Json<Vec<EmpresaPlataformaRespuesta>>, ErrorHttp> {
    Ok(Json(
        casos
            .empresas_de_la_plataforma(&sesion)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

/// Crear una empresa activa con su propietario (EMP-01, superadministradores).
#[utoipa::path(post, path = "/plataforma/empresas", tag = "empresas", request_body = NuevaEmpresaPeticion,
    responses((status = 201, body = CreadaRespuesta, description = "Si el propietario es nuevo, `enlace` trae su activación"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
async fn crear_empresa(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<NuevaEmpresaPeticion>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorHttp> {
    let propietario = match p.propietario.nombre {
        Some(nombre) => Propietario::Nuevo {
            usuario: p.propietario.usuario,
            nombre,
        },
        None => Propietario::Existente {
            usuario: p.propietario.usuario,
        },
    };
    let (empresa, enlace) = casos
        .crear_empresa(
            Some(&sesion),
            DatosEmpresaNueva {
                nombre: p.nombre,
                nit: p.nit,
                propietario,
                con_ejemplos: p.con_ejemplos,
            },
            Some(acceso.ip),
        )
        .await?;
    let enlace = enlace.map(EnlaceGeneradoRespuesta::from);
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({ "empresa_id": empresa.valor(), "enlace": enlace })),
    ))
}

/// Inhabilitar, habilitar o cerrar una empresa (EMP-03, superadministradores).
#[utoipa::path(patch, path = "/plataforma/empresas/{id}", tag = "empresas", params(("id" = i64, Path)),
    request_body = CambioEstadoPeticion,
    responses((status = 204, description = "Hecho"), (status = 409, description = "Conflicto con el estado actual", content_type = "application/problem+json")))]
async fn cambiar_estado_empresa(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<CambioEstadoPeticion>,
) -> Result<StatusCode, ErrorHttp> {
    let cambio = match p.accion {
        AccionEmpresa::Suspender => CambioDeEstado::Suspender {
            motivo: p.motivo.unwrap_or_default(),
        },
        AccionEmpresa::Reactivar => CambioDeEstado::Reactivar,
        AccionEmpresa::Cerrar => CambioDeEstado::Cerrar,
    };
    casos
        .cambiar_estado_empresa(&sesion, IdEmpresa::nuevo(id), cambio, acceso.ip)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn perfil_respuesta(p: Perfil) -> equipo::PerfilRespuesta {
    equipo::PerfilRespuesta {
        id: p.id,
        nombre: p.nombre,
        descripcion: p.descripcion,
        permisos: p.permisos,
    }
}

fn tipo_invitacion(tipo: equipo::TipoInvitacionPeticion) -> TipoInvitacion {
    match tipo {
        equipo::TipoInvitacionPeticion::Personal => TipoInvitacion::Personal,
        equipo::TipoInvitacionPeticion::Abierta => TipoInvitacion::Abierta,
    }
}
