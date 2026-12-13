//! Clientes y sus marcas en PostgreSQL.

use std::collections::HashMap;

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, Telefono};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::LARGO_NOMBRE;
use crate::aplicacion::puertos::{Marca, Marcas};
use crate::dominio::marca::{DatosMarca, TipoDeMarca};

pub(crate) async fn identificar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    clientes: &[(Telefono, String)],
) -> Result<HashMap<Telefono, i64>, ErrorPersistencia> {
    if clientes.is_empty() {
        return Ok(HashMap::new());
    }
    let telefonos: Vec<&str> = clientes.iter().map(|(t, _)| t.como_texto()).collect();
    let nombres: Vec<String> = clientes
        .iter()
        .map(|(_, n)| n.trim().chars().take(LARGO_NOMBRE).collect())
        .collect();
    // Lo que inserta o cambia una sentencia no lo ve su SELECT final: los nuevos salen de su RETURNING.
    let filas: Vec<(i64, String)> = sqlx::query_as(
        "WITH entrada AS ( \
           SELECT DISTINCT ON (telefono) telefono, nullif(nombre, '') AS nombre \
           FROM unnest($2::text[], $3::text[]) WITH ORDINALITY AS e(telefono, nombre, orden) \
           ORDER BY telefono, orden DESC), \
         nuevos AS ( \
           INSERT INTO clientes.cliente (empresa_id, telefono, nombre) \
           SELECT $1, telefono, nombre FROM entrada \
           ON CONFLICT (empresa_id, telefono) DO NOTHING RETURNING id, telefono::text), \
         renombrados AS ( \
           UPDATE clientes.cliente c SET nombre = e.nombre FROM entrada e \
           WHERE c.empresa_id = $1 AND c.telefono = e.telefono AND c.nombre IS DISTINCT FROM e.nombre \
           RETURNING c.id) \
         SELECT id, telefono FROM nuevos \
         UNION ALL \
         SELECT c.id, c.telefono::text FROM clientes.cliente c JOIN entrada e ON e.telefono = c.telefono \
         WHERE c.empresa_id = $1",
    )
    .bind(empresa.valor())
    .bind(&telefonos)
    .bind(&nombres)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .filter_map(|(id, telefono)| Telefono::guardado(telefono).map(|t| (t, id)))
        .collect())
}

pub(crate) async fn celulares(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<HashMap<i64, Telefono>, ErrorPersistencia> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let filas: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, telefono::text FROM clientes.cliente \
         WHERE empresa_id = $1 AND id = ANY($2) AND telefono IS NOT NULL",
    )
    .bind(empresa.valor())
    .bind(ids)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .filter_map(|(id, telefono)| Telefono::guardado(telefono).map(|t| (id, t)))
        .collect())
}

pub(crate) async fn borrar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<u64, ErrorPersistencia> {
    sqlx::query("DELETE FROM clientes.marca WHERE empresa_id = $1 AND cliente_id = ANY($2)")
        .bind(empresa.valor())
        .bind(ids)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(
        sqlx::query("DELETE FROM clientes.cliente WHERE empresa_id = $1 AND id = ANY($2)")
            .bind(empresa.valor())
            .bind(ids)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?
            .rows_affected(),
    )
}

// ---------------------------------------------------------------------------------------------------
// Marcas (CLI-04)
// ---------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MarcasPg;

const COLUMNAS_MARCA: &str = "m.id, m.cliente_id, m.tipo::text AS tipo, m.motivo, m.creada_por, m.creada_en";

#[derive(sqlx::FromRow)]
struct FilaMarca {
    id: i64,
    cliente_id: i64,
    tipo: String,
    motivo: String,
    creada_por: i64,
    creada_en: jiff_sqlx::Timestamp,
}

impl TryFrom<FilaMarca> for Marca {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaMarca) -> Result<Self, Self::Error> {
        let tipo = TipoDeMarca::desde_clave(&f.tipo)
            .ok_or_else(|| ErrorPersistencia::Otro(format!("tipo de marca desconocido: {}", f.tipo)))?;
        Ok(Self {
            id: f.id,
            cliente: f.cliente_id,
            datos: DatosMarca {
                tipo,
                motivo: f.motivo,
            },
            creada_por: IdUsuario::nuevo(f.creada_por),
            creada_en: f.creada_en.to_jiff(),
        })
    }
}

#[async_trait]
impl Marcas<UnidadDeTrabajo> for MarcasPg {
    async fn existe(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        cliente: i64,
    ) -> Result<bool, ErrorPersistencia> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM clientes.cliente WHERE empresa_id = $1 AND id = $2)")
            .bind(empresa.valor())
            .bind(cliente)
            .fetch_one(c.conexion())
            .await
            .map_err(a_error_persistencia)
    }

    async fn vigentes(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        clientes: &[i64],
    ) -> Result<Vec<Marca>, ErrorPersistencia> {
        if clientes.is_empty() {
            return Ok(Vec::new());
        }
        let filas: Vec<FilaMarca> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_MARCA} FROM clientes.marca m \
             WHERE m.empresa_id = $1 AND m.cliente_id = ANY($2) AND m.retirada_en IS NULL \
             ORDER BY m.cliente_id, m.tipo"
        )))
        .bind(empresa.valor())
        .bind(clientes)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas.into_iter().map(Marca::try_from).collect()
    }

    async fn marca(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Marca>, ErrorPersistencia> {
        let fila: Option<FilaMarca> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_MARCA} FROM clientes.marca m \
             WHERE m.empresa_id = $1 AND m.id = $2 AND m.retirada_en IS NULL"
        )))
        .bind(empresa.valor())
        .bind(id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        fila.map(Marca::try_from).transpose()
    }

    async fn marcar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        cliente: i64,
        datos: &DatosMarca,
        por: IdUsuario,
    ) -> Result<Marca, ErrorPersistencia> {
        let fila: FilaMarca = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO clientes.marca AS m (empresa_id, cliente_id, tipo, motivo, creada_por) \
             VALUES ($1, $2, $3::clientes.tipo_marca, $4, $5) RETURNING {COLUMNAS_MARCA}"
        )))
        .bind(empresa.valor())
        .bind(cliente)
        .bind(datos.tipo.clave())
        .bind(&datos.motivo)
        .bind(por.valor())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Marca::try_from(fila)
    }

    async fn retirar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let filas = sqlx::query(
            "UPDATE clientes.marca SET retirada_por = $3, retirada_en = now() \
             WHERE empresa_id = $1 AND id = $2 AND retirada_en IS NULL",
        )
        .bind(empresa.valor())
        .bind(id)
        .bind(por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
        Ok(filas == 1)
    }
}
