//! La superadministración de los catálogos compartidos: transportadoras de cada país (ENV-05) y los
//! alias de las ciudades que no se reconocen (ENV-06).

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConSuperadministrador, Consulta, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{Estado, MunicipioRespuesta, TransportadoraRespuesta, datos_invalidos};
use crate::aplicacion::CiudadEscrita;
use crate::aplicacion::puertos::{AliasMunicipio, CiudadSinReconocer};
use crate::dominio::DatosTransportadora;

fn activa_por_omision() -> bool {
    true
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct TransportadoraPeticion {
    #[schema(example = "Interrapidísimo")]
    nombre: String,
    /// `https://…` con `{guia}` donde va el número de guía.
    url_rastreo: Option<String>,
    /// `false` la desactiva: las empresas ya no la eligen. Si no viene, activa.
    #[serde(default = "activa_por_omision")]
    activa: bool,
    /// Reemplazan los que tenía. Uno que ya es de otra transportadora del país: 409 `alias_repetido`.
    #[serde(default)]
    alias: Vec<String>,
}

impl TransportadoraPeticion {
    fn datos(&self) -> Result<DatosTransportadora, ErrorHttp> {
        DatosTransportadora::nuevos(
            &self.nombre,
            self.url_rastreo.as_deref(),
            self.activa,
            &self.alias,
        )
        .map_err(datos_invalidos)
    }
}

/// Una transportadora nueva, con su país (no cambia después).
#[derive(Deserialize, ToSchema)]
pub(crate) struct NuevaTransportadoraPeticion {
    #[schema(example = "CO")]
    pais: String,
    #[serde(flatten)]
    transportadora: TransportadoraPeticion,
}

/// Todas las transportadoras de todos los países, con las desactivadas (ENV-05, superadministradores).
#[utoipa::path(get, path = "/plataforma/transportadoras", tag = "envios",
    responses((status = 200, description = "Correcto", body = [TransportadoraRespuesta])))]
pub(crate) async fn catalogo_de_transportadoras(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
) -> Result<Json<Vec<TransportadoraRespuesta>>, ErrorHttp> {
    let lista = casos.transportadoras_de_la_plataforma(&sesion).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Agregar una transportadora a un país (ENV-05, superadministradores).
#[utoipa::path(post, path = "/plataforma/transportadoras", tag = "envios", request_body = NuevaTransportadoraPeticion,
    responses((status = 201, description = "Creada", body = TransportadoraRespuesta),
              (status = 409, description = "Nombre o alias repetido (transportadora_repetida, alias_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_transportadora(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<NuevaTransportadoraPeticion>,
) -> Result<(StatusCode, Json<TransportadoraRespuesta>), ErrorHttp> {
    let datos = p.transportadora.datos()?;
    let creada = casos
        .crear_transportadora(&sesion, &p.pais, datos, acceso.ip)
        .await?;
    Ok((StatusCode::CREATED, Json(creada.into())))
}

/// Editar una transportadora: nombre, enlace de rastreo, si está activa y sus alias (ENV-05,
/// superadministradores).
#[utoipa::path(put, path = "/plataforma/transportadoras/{id}", tag = "envios", params(("id" = i16, Path)),
    request_body = TransportadoraPeticion,
    responses((status = 200, description = "Correcto", body = TransportadoraRespuesta),
              (status = 404, description = "No existe (transportadora_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "Nombre o alias repetido (transportadora_repetida, alias_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_transportadora(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i16>,
    CuerpoJson(p): CuerpoJson<TransportadoraPeticion>,
) -> Result<Json<TransportadoraRespuesta>, ErrorHttp> {
    let datos = p.datos()?;
    let editada = casos.editar_transportadora(&sesion, id, datos, acceso.ip).await?;
    Ok(Json(editada.into()))
}

/// Otro nombre de una ciudad: cómo la escriben Dropi o las personas.
#[derive(Serialize, ToSchema)]
pub(crate) struct AliasMunicipioRespuesta {
    #[schema(example = "CO")]
    pais: String,
    /// Sin tildes ni mayúsculas. Vacío: vale en cualquier departamento.
    #[schema(example = "meta")]
    departamento: String,
    /// Sin tildes ni mayúsculas.
    #[schema(example = "granada (m)")]
    ciudad: String,
    municipio: MunicipioRespuesta,
}

impl From<AliasMunicipio> for AliasMunicipioRespuesta {
    fn from(a: AliasMunicipio) -> Self {
        Self {
            pais: a.pais,
            departamento: a.departamento,
            ciudad: a.ciudad,
            municipio: a.municipio.into(),
        }
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct FiltroAlias {
    /// Código del país. Sin él, Colombia.
    pais: Option<String>,
}

/// Los alias de ciudades de un país (ENV-06, superadministradores).
#[utoipa::path(get, path = "/plataforma/municipios/alias", tag = "envios", params(FiltroAlias),
    responses((status = 200, description = "Correcto", body = [AliasMunicipioRespuesta])))]
pub(crate) async fn alias_de_municipios(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
    Consulta(filtro): Consulta<FiltroAlias>,
) -> Result<Json<Vec<AliasMunicipioRespuesta>>, ErrorHttp> {
    let lista = casos.alias_de_municipios(&sesion, filtro.pais.as_deref()).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct AliasMunicipioPeticion {
    #[schema(example = "CO")]
    pais: String,
    /// Sin departamento: el alias vale en cualquiera.
    #[schema(example = "META")]
    departamento: Option<String>,
    #[schema(example = "GRANADA (M)")]
    ciudad: String,
    municipio_id: i32,
}

/// El alias guardado y cuántas recomendaciones y oficinas (de todas las empresas) se reconocieron con él.
#[derive(Serialize, ToSchema)]
pub(crate) struct AliasGuardadoRespuesta {
    alias: AliasMunicipioRespuesta,
    reconocidas: u64,
}

/// Decir a qué municipio corresponde una ciudad escrita de otra forma (ENV-06, superadministradores).
/// Si el alias ya existía, cambia de municipio.
#[utoipa::path(put, path = "/plataforma/municipios/alias", tag = "envios", request_body = AliasMunicipioPeticion,
    responses((status = 200, description = "Correcto", body = AliasGuardadoRespuesta),
              (status = 422, description = "Datos inválidos o municipio de otro país (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn guardar_alias_municipio(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<AliasMunicipioPeticion>,
) -> Result<Json<AliasGuardadoRespuesta>, ErrorHttp> {
    let escrita = CiudadEscrita::nueva(p.departamento.as_deref(), &p.ciudad)?;
    let (alias, reconocidas) = casos
        .guardar_alias_municipio(&sesion, &p.pais, escrita, p.municipio_id, acceso.ip)
        .await?;
    Ok(Json(AliasGuardadoRespuesta {
        alias: alias.into(),
        reconocidas,
    }))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct AliasABorrar {
    pais: String,
    /// Sin departamento: el alias que vale en cualquiera.
    departamento: Option<String>,
    ciudad: String,
}

/// Quitar un alias (ENV-06, superadministradores). Lo que ya se reconoció con él no cambia.
#[utoipa::path(delete, path = "/plataforma/municipios/alias", tag = "envios", params(AliasABorrar),
    responses((status = 204, description = "Hecho"),
              (status = 404, description = "No existe (alias_no_encontrado)", content_type = "application/problem+json")))]
pub(crate) async fn borrar_alias_municipio(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
    acceso: ContextoDeAcceso,
    Consulta(a): Consulta<AliasABorrar>,
) -> Result<StatusCode, ErrorHttp> {
    let escrita = CiudadEscrita::nueva(a.departamento.as_deref(), &a.ciudad)?;
    casos
        .borrar_alias_municipio(&sesion, &a.pais, escrita, acceso.ip)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Una ciudad escrita en recomendaciones u oficinas que no corresponde a ningún municipio.
#[derive(Serialize, ToSchema)]
pub(crate) struct CiudadSinReconocerRespuesta {
    /// Sin tildes ni mayúsculas, como se guardaría el alias. Vacío en las recomendaciones.
    departamento: String,
    /// Sin tildes ni mayúsculas.
    ciudad: String,
    /// Cómo la escribió alguien.
    ejemplo: String,
    recomendaciones: i64,
    oficinas: i64,
    /// En cuántas empresas aparece.
    empresas: i64,
}

impl From<CiudadSinReconocer> for CiudadSinReconocerRespuesta {
    fn from(c: CiudadSinReconocer) -> Self {
        Self {
            departamento: c.departamento,
            ciudad: c.ciudad,
            ejemplo: c.ejemplo,
            recomendaciones: c.recomendaciones,
            oficinas: c.oficinas,
            empresas: c.empresas,
        }
    }
}

/// Las ciudades sin reconocer de todas las empresas, primero las que aparecen en más (ENV-06,
/// superadministradores).
#[utoipa::path(get, path = "/plataforma/municipios/sin-reconocer", tag = "envios",
    responses((status = 200, description = "Correcto", body = [CiudadSinReconocerRespuesta])))]
pub(crate) async fn ciudades_sin_reconocer(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
) -> Result<Json<Vec<CiudadSinReconocerRespuesta>>, ErrorHttp> {
    let lista = casos.ciudades_sin_reconocer(&sesion).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}
