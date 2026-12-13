//! `archivos.archivo` con SQLx, siempre con la RLS de la empresa.

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{Archivo, NuevoArchivo, RepositorioArchivos};
use crate::dominio::TipoArchivo;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ArchivosPg;

#[derive(sqlx::FromRow)]
struct Fila {
    id: i64,
    tipo_mime: String,
    tamano_bytes: i32,
    nombre_original: Option<String>,
    ruta: String,
    subido_por: i64,
    subido_en: jiff_sqlx::Timestamp,
}

const COLUMNAS: &str = "id, tipo_mime, tamano_bytes, nombre_original, ruta, subido_por, subido_en";

impl TryFrom<Fila> for Archivo {
    type Error = ErrorPersistencia;

    fn try_from(f: Fila) -> Result<Self, Self::Error> {
        Ok(Self {
            id: f.id,
            tipo: TipoArchivo::de_mime(&f.tipo_mime).ok_or_else(|| {
                ErrorPersistencia::Otro(format!("tipo de archivo inesperado: {}", f.tipo_mime))
            })?,
            tamano: u32::try_from(f.tamano_bytes)
                .map_err(|_| ErrorPersistencia::Otro("tamaño de archivo inesperado".into()))?,
            nombre: f.nombre_original,
            ruta: f.ruta,
            subido_por: IdUsuario::nuevo(f.subido_por),
            subido_en: f.subido_en.to_jiff(),
        })
    }
}

/// Lo que `api` le muestra a otro módulo.
pub(crate) async fn obtener(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    id: i64,
) -> Result<Option<Archivo>, ErrorPersistencia> {
    let fila: Option<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNAS} FROM archivos.archivo WHERE empresa_id = $1 AND id = $2 AND borrado_en IS NULL"
    )))
    .bind(empresa.valor())
    .bind(id)
    .fetch_optional(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    fila.map(Archivo::try_from).transpose()
}

#[async_trait]
impl RepositorioArchivos<UnidadDeTrabajo> for ArchivosPg {
    async fn guardar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        nuevo: &NuevoArchivo,
    ) -> Result<Archivo, ErrorPersistencia> {
        let fila: Fila = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO archivos.archivo \
                 (empresa_id, tipo_mime, tamano_bytes, sha256, ruta, nombre_original, subido_por) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {COLUMNAS}"
        )))
        .bind(empresa.valor())
        .bind(nuevo.tipo.mime())
        .bind(i32::try_from(nuevo.tamano).map_err(|_| ErrorPersistencia::Otro("archivo muy grande".into()))?)
        .bind(nuevo.sha256.as_slice())
        .bind(&nuevo.ruta)
        .bind(nuevo.nombre.as_deref())
        .bind(nuevo.subido_por.valor())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Archivo::try_from(fila)
    }

    async fn obtener(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Archivo>, ErrorPersistencia> {
        obtener(c, empresa, id).await
    }
}

/// Retención: borra los archivos pedidos y los subidos antes de `subidos_antes`, menos los que siguen en uso.
/// Devuelve sus rutas.
pub(crate) async fn borrar_viejos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
    subidos_antes: jiff::Timestamp,
    en_uso: &[i64],
) -> Result<Vec<String>, ErrorPersistencia> {
    sqlx::query_scalar(
        "DELETE FROM archivos.archivo \
         WHERE empresa_id = $1 AND (id = ANY($2) OR subido_en < $3) AND NOT (id = ANY($4)) \
         RETURNING ruta",
    )
    .bind(empresa.valor())
    .bind(ids)
    .bind(jiff_sqlx::ToSqlx::to_sqlx(subidos_antes))
    .bind(en_uso)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}
