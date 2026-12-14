//! Plantillas de WhatsApp con PostgreSQL (`notificaciones.plantilla` y sus productos en
//! `notificaciones.plantilla_producto`, con RLS). Toda consulta filtra además por empresa (defensa en profundidad).

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{Plantilla, RepositorioPlantillas};
use crate::dominio::plantilla::{Contexto, DatosPlantilla};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PlantillasPg;

const COLUMNAS: &str = "p.id, p.nombre, p.contexto::text AS contexto, p.para_aviso, p.con_anticipo, \
                        ARRAY(SELECT pp.producto_id FROM notificaciones.plantilla_producto pp \
                              WHERE pp.empresa_id = p.empresa_id AND pp.plantilla_id = p.id \
                              ORDER BY pp.producto_id) AS productos, \
                        p.mensaje, p.datos, p.activa, p.orden, p.version, p.actualizado_en";

const ORDEN: &str = "ORDER BY p.orden, nucleo.normalizar(p.nombre), p.id";

#[derive(sqlx::FromRow)]
pub(crate) struct Fila {
    id: i64,
    nombre: String,
    contexto: String,
    para_aviso: Option<i16>,
    con_anticipo: Option<bool>,
    productos: Vec<i64>,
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
                productos: f.productos,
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
        "SELECT {COLUMNAS} FROM notificaciones.plantilla p \
         WHERE p.empresa_id = $1 AND (p.activa OR NOT $2) AND ($3::text IS NULL OR p.contexto::text = $3) {ORDEN}"
    )))
    .bind(empresa.valor())
    .bind(solo_activas)
    .bind(contexto.map(Contexto::clave))
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().map(Into::into).collect())
}

/// Una plantilla de la empresa.
async fn obtener(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    id: i64,
) -> Result<Option<Plantilla>, ErrorPersistencia> {
    let fila: Option<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNAS} FROM notificaciones.plantilla p WHERE p.empresa_id = $1 AND p.id = $2"
    )))
    .bind(empresa.valor())
    .bind(id)
    .fetch_optional(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(fila.map(Into::into))
}

/// Deja a la plantilla con esos productos. Uno que no es del catálogo de la empresa no pasa
/// (`plantilla_producto_producto_fk`).
async fn guardar_productos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    plantilla: i64,
    productos: &[i64],
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "WITH quitados AS ( \
           DELETE FROM notificaciones.plantilla_producto \
           WHERE empresa_id = $1 AND plantilla_id = $2 AND NOT (producto_id = ANY($3))) \
         INSERT INTO notificaciones.plantilla_producto (empresa_id, plantilla_id, producto_id) \
         SELECT $1, $2, unnest($3::bigint[]) ON CONFLICT DO NOTHING",
    )
    .bind(empresa.valor())
    .bind(plantilla)
    .bind(productos)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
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
        obtener(c, empresa, id).await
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
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO notificaciones.plantilla (empresa_id, nombre, para_aviso, con_anticipo, \
                mensaje, datos, activa, orden, actualizado_por, contexto) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::notificaciones.contexto) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(&d.nombre)
        .bind(d.para_aviso.map(i16::from))
        .bind(d.con_anticipo)
        .bind(&d.mensaje)
        .bind(&d.datos)
        .bind(d.activa)
        .bind(d.orden)
        .bind(por.valor())
        .bind(d.contexto.clave())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        guardar_productos(c, empresa, id, &d.productos).await?;
        obtener(c, empresa, id)
            .await?
            .ok_or_else(|| ErrorPersistencia::Otro("la plantilla recién creada no se pudo leer".into()))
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
        let editada: Option<i64> = sqlx::query_scalar(
            "UPDATE notificaciones.plantilla SET nombre = $4, para_aviso = $5, con_anticipo = $6, \
                mensaje = $7, datos = $8, activa = $9, orden = $10, actualizado_por = $11, \
                contexto = $12::notificaciones.contexto, version = version + 1 \
             WHERE empresa_id = $1 AND id = $2 AND version = $3 RETURNING id",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(version)
        .bind(&d.nombre)
        .bind(d.para_aviso.map(i16::from))
        .bind(d.con_anticipo)
        .bind(&d.mensaje)
        .bind(&d.datos)
        .bind(d.activa)
        .bind(d.orden)
        .bind(por.valor())
        .bind(d.contexto.clave())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        if editada.is_none() {
            return Ok(None);
        }
        guardar_productos(c, empresa, id, &d.productos).await?;
        obtener(c, empresa, id).await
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
