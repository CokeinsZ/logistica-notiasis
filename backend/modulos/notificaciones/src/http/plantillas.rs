//! Plantillas de WhatsApp de la empresa (NOT-01): las edita un administrador; quien gestiona pedidos lee las
//! activas.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::Estado;
use crate::aplicacion::ErrorNotificaciones;
use crate::aplicacion::puertos::Plantilla;
use crate::dominio::plantilla::{Contexto, DATOS, DatosPlantilla, PlantillaEscrita, VARIABLES, vista_previa};

/// Una variable que se puede escribir en un mensaje como `{clave}`.
#[derive(Serialize, ToSchema)]
pub(crate) struct VariableRespuesta {
    #[schema(example = "nombre")]
    clave: &'static str,
    #[schema(example = "Primer nombre del cliente")]
    descripcion: &'static str,
    #[schema(example = "Laura")]
    ejemplo: &'static str,
    /// `pedido`, `cliente`, `envio`, `tienda` o `precios` (NOT-11: los precios por cantidad del producto).
    #[schema(example = "cliente")]
    grupo: &'static str,
    /// El título con que va en `{datos}` («*Dirección:* …»). `null`: no se puede marcar para `{datos}`.
    #[schema(example = "Dirección")]
    etiqueta: Option<&'static str>,
    /// Solo va en las plantillas de ese proceso (`oficina` o `novedad`). `null`: en todas.
    #[schema(example = json!(null))]
    solo_en: Option<&'static str>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PlantillaRespuesta {
    id: i64,
    #[schema(example = "Aviso 1 con anticipo")]
    nombre: String,
    /// Para qué es: `confirmacion` (Mi día), `novedad` u `oficina` (seguimiento, GES-18 y GES-19).
    #[schema(example = "confirmacion")]
    contexto: &'static str,
    /// 1 o 2: se abre sola al guardar ese aviso (si es la única que sirve). `null`: para cualquier momento.
    para_aviso: Option<u8>,
    /// `true`: solo si se espera anticipo; `false`: solo si no; `null`: en los dos casos.
    con_anticipo: Option<bool>,
    /// Los productos del catálogo (IDs) para cuyos pedidos sale: sirve si alguna línea del pedido es de uno de ellos.
    /// Vacío: para cualquier producto.
    #[schema(example = json!([12, 15]))]
    productos: Vec<i64>,
    #[schema(example = "Hola {nombre}, te escribimos por tu pedido:\n{datos}\n¿Lo confirmas?")]
    mensaje: String,
    /// NOT-10 · Los datos que salen marcados (claves de las variables con `etiqueta`), en su orden: van uno por
    /// línea donde el mensaje dice `{datos}` o, si no lo dice, al final.
    #[schema(example = json!(["detalle", "valor", "direccion"]))]
    datos: Vec<String>,
    /// El mensaje con los ejemplos de las variables y de los datos marcados.
    vista_previa: String,
    activa: bool,
    /// Las de menor orden salen primero.
    orden: i16,
    version: i32,
    /// RFC 3339.
    actualizado_en: String,
}

impl From<Plantilla> for PlantillaRespuesta {
    fn from(p: Plantilla) -> Self {
        Self {
            id: p.id,
            vista_previa: vista_previa(&p.datos.mensaje, &p.datos.datos),
            nombre: p.datos.nombre,
            contexto: p.datos.contexto.clave(),
            para_aviso: p.datos.para_aviso,
            con_anticipo: p.datos.con_anticipo,
            productos: p.datos.productos,
            mensaje: p.datos.mensaje,
            datos: p.datos.datos,
            activa: p.datos.activa,
            orden: p.datos.orden,
            version: p.version,
            actualizado_en: p.actualizado_en.to_string(),
        }
    }
}

/// Las plantillas y las variables que se pueden usar.
#[derive(Serialize, ToSchema)]
pub(crate) struct PlantillasRespuesta {
    plantillas: Vec<PlantillaRespuesta>,
    /// En el orden de las líneas de `{datos}`.
    variables: Vec<VariableRespuesta>,
    /// La variable especial con el lugar de los datos marcados: `datos`.
    #[schema(example = "datos")]
    variable_de_datos: &'static str,
}

fn activa_por_omision() -> bool {
    true
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct PlantillaPeticion {
    nombre: String,
    /// `confirmacion`, `novedad` u `oficina`. Si no viene, `confirmacion`.
    #[schema(example = "confirmacion")]
    contexto: Option<String>,
    para_aviso: Option<u8>,
    con_anticipo: Option<bool>,
    /// Los productos del catálogo de la empresa (IDs, hasta 100) para cuyos pedidos sale. Si no viene, para todos.
    #[serde(default)]
    productos: Vec<i64>,
    /// Puede quedar vacío si hay datos marcados (el mensaje es solo `{datos}`).
    mensaje: String,
    /// Los datos que salen marcados (claves de las variables con `etiqueta`). Si no viene, ninguno.
    #[serde(default)]
    datos: Vec<String>,
    /// Si no viene, activa.
    #[serde(default = "activa_por_omision")]
    activa: bool,
    #[serde(default)]
    orden: i16,
}

impl PlantillaPeticion {
    fn datos(&self) -> Result<DatosPlantilla, ErrorHttp> {
        let contexto = match self.contexto.as_deref() {
            None => Contexto::Confirmacion,
            Some(clave) => Contexto::desde_clave(clave).ok_or_else(|| {
                ErrorNotificaciones::Datos(vec![nucleo::ErrorDeCampo::nuevo(
                    "contexto",
                    "Es de confirmación, de novedades o de oficina.",
                )])
            })?,
        };
        DatosPlantilla::nuevos(PlantillaEscrita {
            nombre: &self.nombre,
            contexto,
            para_aviso: self.para_aviso,
            con_anticipo: self.con_anticipo,
            productos: &self.productos,
            mensaje: &self.mensaje,
            datos: &self.datos,
            activa: self.activa,
            orden: self.orden,
        })
        .map_err(|errores| ErrorNotificaciones::Datos(errores).into())
    }
}

/// Una plantilla editada, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionPlantillaPeticion {
    version: i32,
    #[serde(flatten)]
    plantilla: PlantillaPeticion,
}

/// Las plantillas de WhatsApp (NOT-01): todas para un administrador; las activas para quien gestiona pedidos.
#[utoipa::path(get, path = "/plantillas", tag = "avisos",
    responses((status = 200, description = "Correcto", body = PlantillasRespuesta),
              (status = 403, description = "Ni administrador ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn plantillas(
    State(estado): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<PlantillasRespuesta>, ErrorHttp> {
    let lista = estado.casos.plantillas(&actor).await?;
    Ok(Json(PlantillasRespuesta {
        plantillas: lista.into_iter().map(Into::into).collect(),
        variables: VARIABLES
            .iter()
            .map(|v| VariableRespuesta {
                clave: v.clave,
                descripcion: v.descripcion,
                ejemplo: v.ejemplo,
                grupo: v.grupo.clave(),
                etiqueta: v.etiqueta,
                solo_en: v.solo_en.map(Contexto::clave),
            })
            .collect(),
        variable_de_datos: DATOS,
    }))
}

/// Crear una plantilla (NOT-01, administrador). Hasta 60 por empresa.
#[utoipa::path(post, path = "/plantillas", tag = "avisos", request_body = PlantillaPeticion,
    responses((status = 201, description = "Creada", body = PlantillaRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Ya hay una con ese nombre (plantilla_repetida) o ya hay 60 (demasiadas_plantillas)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos, p. ej. una variable que no existe (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_plantilla(
    State(estado): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<PlantillaPeticion>,
) -> Result<(StatusCode, Json<PlantillaRespuesta>), ErrorHttp> {
    let creada = estado
        .casos
        .crear_plantilla(&actor, p.datos()?, acceso.ip)
        .await?;
    Ok((StatusCode::CREATED, Json(creada.into())))
}

/// Editar o desactivar una plantilla (NOT-01, administrador).
#[utoipa::path(put, path = "/plantillas/{id}", tag = "avisos", params(("id" = i64, Path)),
    request_body = EdicionPlantillaPeticion,
    responses((status = 200, description = "Correcto", body = PlantillaRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (plantilla_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona la cambió (registro_cambiado) o ya hay otra con ese nombre (plantilla_repetida)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_plantilla(
    State(estado): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionPlantillaPeticion>,
) -> Result<Json<PlantillaRespuesta>, ErrorHttp> {
    let datos = p.plantilla.datos()?;
    let editada = estado
        .casos
        .editar_plantilla(&actor, id, p.version, datos, acceso.ip)
        .await?;
    Ok(Json(editada.into()))
}

/// Borrar una plantilla (NOT-01, administrador). Para que deje de salir sin perderla, se desactiva.
#[utoipa::path(delete, path = "/plantillas/{id}", tag = "avisos", params(("id" = i64, Path)),
    responses((status = 204, description = "Borrada"),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (plantilla_no_encontrada)", content_type = "application/problem+json")))]
pub(crate) async fn borrar_plantilla(
    State(estado): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    estado.casos.borrar_plantilla(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}
