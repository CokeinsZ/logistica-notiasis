//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traducen entre
//! HTTP y los casos de uso: sin reglas de negocio.
//!
//! - Aquí: lo que consulta cualquier persona con sesión (transportadoras y municipios).
//! - `empresa`: transportadoras, recomendaciones y oficinas de la empresa activa (ENV-01 a ENV-04), y las oficinas
//!   propuestas a partir de los pedidos (ENV-09).
//! - `superadministracion`: la superadministración de los catálogos compartidos (ENV-05, ENV-06).

mod empresa;
mod superadministracion;

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use nucleo::ErrorDeCampo;
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::{ConSesion, Consulta, ErrorHttp};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::puertos::{MunicipioResumen, TransportadoraResumen};
use crate::aplicacion::{CasosDeUso, ErrorEnvios};
use crate::dominio::Transportadora;

type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda
/// sin documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de
/// una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(transportadoras))
        .routes(routes!(municipios))
        .routes(routes!(
            empresa::transportadoras_de_la_empresa,
            empresa::guardar_transportadoras_de_la_empresa
        ))
        .routes(routes!(empresa::productos_para_elegir))
        .routes(routes!(empresa::recomendaciones, empresa::crear_recomendacion))
        .routes(routes!(
            empresa::editar_recomendacion,
            empresa::borrar_recomendacion
        ))
        .routes(routes!(empresa::descargar_envios))
        .routes(routes!(empresa::oficinas, empresa::crear_oficina))
        .routes(routes!(empresa::editar_oficina))
        .routes(routes!(empresa::propuestas))
        .routes(routes!(empresa::revisar_propuestas))
        .routes(routes!(empresa::agregar_propuestas))
        .routes(routes!(empresa::descartar_propuesta))
        .routes(routes!(
            superadministracion::catalogo_de_transportadoras,
            superadministracion::crear_transportadora
        ))
        .routes(routes!(superadministracion::editar_transportadora))
        .routes(routes!(
            superadministracion::alias_de_municipios,
            superadministracion::guardar_alias_municipio,
            superadministracion::borrar_alias_municipio
        ))
        .routes(routes!(superadministracion::ciudades_sin_reconocer))
}

#[derive(OpenApi)]
#[openapi(tags((name = "envios", description = "Transportadoras, municipios, recomendación por ciudad y producto y oficinas")))]
struct Documentacion;

/// Los datos de una petición no son válidos: 422 con los campos (como los demás errores de datos).
fn datos_invalidos(errores: Vec<ErrorDeCampo>) -> ErrorHttp {
    ErrorEnvios::Datos(errores).into()
}

/// Una transportadora del catálogo de su país.
#[derive(Serialize, ToSchema)]
struct TransportadoraRespuesta {
    id: i16,
    #[schema(example = "CO")]
    pais: String,
    #[schema(example = "Interrapidísimo")]
    nombre: String,
    /// Enlace para seguir un envío, con `{guia}` donde va el número de guía.
    url_rastreo: Option<String>,
    activa: bool,
    /// Otros nombres con que llega de Dropi (sin tildes ni mayúsculas).
    alias: Vec<String>,
}

impl From<Transportadora> for TransportadoraRespuesta {
    fn from(t: Transportadora) -> Self {
        Self {
            id: t.id.valor(),
            pais: t.pais.codigo().into(),
            nombre: t.nombre,
            url_rastreo: t.url_rastreo,
            activa: t.activa,
            alias: t.alias,
        }
    }
}

/// La transportadora elegida en una recomendación u oficina.
#[derive(Serialize, ToSchema)]
struct TransportadoraElegida {
    id: i16,
    nombre: String,
    /// `false` si la empresa la quitó de su lista después de elegirla: se conserva hasta que alguien
    /// edite el registro.
    de_la_empresa: bool,
}

impl From<TransportadoraResumen> for TransportadoraElegida {
    fn from(t: TransportadoraResumen) -> Self {
        Self {
            id: t.id,
            nombre: t.nombre,
            de_la_empresa: t.de_la_empresa,
        }
    }
}

/// Un municipio con su departamento.
#[derive(Serialize, ToSchema)]
struct MunicipioRespuesta {
    id: i32,
    /// Código oficial (DANE en Colombia).
    #[schema(example = "05001")]
    codigo: String,
    #[schema(example = "Medellín")]
    nombre: String,
    #[schema(example = "Antioquia")]
    departamento: String,
}

impl From<MunicipioResumen> for MunicipioRespuesta {
    fn from(m: MunicipioResumen) -> Self {
        Self {
            id: m.id,
            codigo: m.codigo,
            nombre: m.nombre,
            departamento: m.departamento,
        }
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct FiltroTransportadoras {
    /// Código del país (`CO`, `GT`…). Sin él, Colombia.
    pais: Option<String>,
    /// Las de todos los países, ordenadas por país y nombre (`pais` no cuenta).
    #[serde(default)]
    todos_los_paises: bool,
    /// Incluir las desactivadas.
    #[serde(default)]
    incluir_inactivas: bool,
}

/// Catálogo de transportadoras de un país (o de todos), ordenado por nombre (cualquier persona con
/// sesión).
#[utoipa::path(get, path = "/envios/transportadoras", tag = "envios", params(FiltroTransportadoras),
    responses((status = 200, description = "Correcto", body = [TransportadoraRespuesta]),
              (status = 401, description = "Sin sesión", content_type = "application/problem+json"),
              (status = 422, description = "País inválido (datos_invalidos)", content_type = "application/problem+json")))]
async fn transportadoras(
    State(casos): State<Estado>,
    ConSesion(_): ConSesion,
    Consulta(filtro): Consulta<FiltroTransportadoras>,
) -> Result<Json<Vec<TransportadoraRespuesta>>, ErrorHttp> {
    let lista = if filtro.todos_los_paises {
        casos
            .transportadoras_de_todos_los_paises(filtro.incluir_inactivas)
            .await?
    } else {
        casos
            .transportadoras_del_pais(filtro.pais.as_deref(), filtro.incluir_inactivas)
            .await?
    };
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct FiltroMunicipios {
    /// Parte del nombre del municipio (o de su departamento, o de un alias). Desde 2 letras.
    #[serde(default)]
    texto: String,
}

/// Municipios para elegir una ciudad: hasta 20, primero los que empiezan por el texto (cualquier
/// persona con sesión).
#[utoipa::path(get, path = "/envios/municipios", tag = "envios", params(FiltroMunicipios),
    responses((status = 200, description = "Correcto", body = [MunicipioRespuesta]),
              (status = 401, description = "Sin sesión", content_type = "application/problem+json")))]
async fn municipios(
    State(casos): State<Estado>,
    ConSesion(_): ConSesion,
    Consulta(filtro): Consulta<FiltroMunicipios>,
) -> Result<Json<Vec<MunicipioRespuesta>>, ErrorHttp> {
    let lista = casos.buscar_municipios(&filtro.texto).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}
