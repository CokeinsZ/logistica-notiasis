//! Plantillas de WhatsApp con PostgreSQL (`notificaciones.plantilla`, con RLS). Toda consulta filtra además
//! por empresa (defensa en profundidad).

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{Plantilla, RepositorioPlantillas};
use crate::dominio::plantilla::{Contexto, DatosPlantilla};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PlantillasPg;

const COLUMNAS: &str = "id, nombre, contexto::text AS contexto, para_aviso, con_anticipo, filtro_producto, mensaje, \
                        datos, activa, orden, version, actualizado_en";

const ORDEN: &str = "ORDER BY orden, nucleo.normalizar(nombre), id";

#[derive(sqlx::FromRow)]
pub(crate) struct Fila {
    id: i64,
    nombre: String,
    contexto: String,
    para_aviso: Option<i16>,
    con_anticipo: Option<bool>,
    filtro_producto: Option<String>,
    mensaje: String,
    datos: Vec<String>,
    activa: bool,
    orden: i16,
    version: i32,
    actualizado_en: jiff_sqlx::Timestamp,
}

impl From<Fila> for Plantilla {
    fn from(f: Fila) -> Self {
        Self {
            id: f.id,
            datos: DatosPlantilla {
                nombre: f.nombre,
                // `general` (sin uso) se lee como de confirmación.
                contexto: Contexto::desde_clave(&f.contexto).unwrap_or_default(),
                para_aviso: f.para_aviso.and_then(|a| u8::try_from(a).ok()),
                con_anticipo: f.con_anticipo,
                filtro_producto: f.filtro_producto,
                mensaje: f.mensaje,
                datos: f.datos,
                activa: f.activa,
                orden: f.orden,
            },
            version: f.version,
            actualizado_en: f.actualizado_en.to_jiff(),
        }
    }
}

/// Las plantillas de la empresa (`solo_activas`: sin las desactivadas; `contexto`: solo las de ese proceso), por
/// orden y nombre.
pub(crate) async fn lista(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    solo_activas: bool,
    contexto: Option<Contexto>,
) -> Result<Vec<Plantilla>, ErrorPersistencia> {
    let filas: Vec<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNAS} FROM notificaciones.plantilla \
         WHERE empresa_id = $1 AND (activa OR NOT $2) AND ($3::text IS NULL OR contexto::text = $3) {ORDEN}"
    )))
    .bind(empresa.valor())
    .bind(solo_activas)
    .bind(contexto.map(Contexto::clave))
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().map(Into::into).collect())
}

#[async_trait]
impl RepositorioPlantillas<UnidadDeTrabajo> for PlantillasPg {
    async fn lista(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        solo_activas: bool,
    ) -> Result<Vec<Plantilla>, ErrorPersistencia> {
        lista(c, empresa, solo_activas, None).await
    }

    async fn obtener(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Plantilla>, ErrorPersistencia> {
        let fila: Option<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS} FROM notificaciones.plantilla WHERE empresa_id = $1 AND id = $2"
        )))
        .bind(empresa.valor())
        .bind(id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn contar(&self, c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<u32, ErrorPersistencia> {
        let n: i64 =
            sqlx::query_scalar("SELECT count(*) FROM notificaciones.plantilla WHERE empresa_id = $1")
                .bind(empresa.valor())
                .fetch_one(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    async fn crear(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        d: &DatosPlantilla,
        por: IdUsuario,
    ) -> Result<Plantilla, ErrorPersistencia> {
        let fila: Fila = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO notificaciones.plantilla (empresa_id, nombre, para_aviso, con_anticipo, filtro_producto, \
                mensaje, datos, activa, orden, actualizado_por, contexto) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::notificaciones.contexto) RETURNING {COLUMNAS}"
        )))
        .bind(empresa.valor())
        .bind(&d.nombre)
        .bind(d.para_aviso.map(i16::from))
        .bind(d.con_anticipo)
        .bind(&d.filtro_producto)
        .bind(&d.mensaje)
        .bind(&d.datos)
        .bind(d.activa)
        .bind(d.orden)
        .bind(por.valor())
        .bind(d.contexto.clave())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.into())
    }

    async fn editar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        d: &DatosPlantilla,
        por: IdUsuario,
    ) -> Result<Option<Plantilla>, ErrorPersistencia> {
        let fila: Option<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "UPDATE notificaciones.plantilla SET nombre = $4, para_aviso = $5, con_anticipo = $6, \
                filtro_producto = $7, mensaje = $8, datos = $9, activa = $10, orden = $11, actualizado_por = $12, \
                contexto = $13::notificaciones.contexto, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $3 RETURNING {COLUMNAS}"
        )))
        .bind(empresa.valor())
        .bind(id)
        .bind(version)
        .bind(&d.nombre)
        .bind(d.para_aviso.map(i16::from))
        .bind(d.con_anticipo)
        .bind(&d.filtro_producto)
        .bind(&d.mensaje)
        .bind(&d.datos)
        .bind(d.activa)
        .bind(d.orden)
        .bind(por.valor())
        .bind(d.contexto.clave())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn borrar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query("DELETE FROM notificaciones.plantilla WHERE empresa_id = $1 AND id = $2")
            .bind(empresa.valor())
            .bind(id)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected() == 1)
    }
}
