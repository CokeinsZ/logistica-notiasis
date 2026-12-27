//! CAJ-01 · Los costos del mes de cada tienda, en `reportes.costo_del_mes`.

use async_trait::async_trait;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{CostoNuevo, RepositorioCostos};
use crate::dominio::costos::{CostoGuardado, Costos, Mes};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CostosPg;

#[derive(sqlx::FromRow)]
struct FilaDeCosto {
    fuente_id: i64,
    mes: jiff_sqlx::Date,
    moneda: String,
    administrativos: i64,
    publicidad: i64,
    version: i32,
}

impl From<FilaDeCosto> for CostoGuardado {
    fn from(f: FilaDeCosto) -> Self {
        Self {
            tienda: f.fuente_id,
            mes: Mes::de(f.mes.to_jiff()),
            moneda: f.moneda,
            costos: Costos {
                administrativos: f.administrativos,
                publicidad: f.publicidad,
            },
            version: f.version,
        }
    }
}

#[async_trait]
impl RepositorioCostos<UnidadDeTrabajo> for CostosPg {
    async fn entre(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        desde: Mes,
        hasta: Mes,
        tienda: Option<i64>,
    ) -> Result<Vec<CostoGuardado>, ErrorPersistencia> {
        let filas: Vec<FilaDeCosto> = sqlx::query_as(
            "SELECT fuente_id, mes, moneda, administrativos, publicidad, version \
             FROM reportes.costo_del_mes \
             WHERE empresa_id = $1 AND mes BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
             ORDER BY mes, fuente_id",
        )
        .bind(empresa.valor())
        .bind(desde.primer_dia().to_sqlx())
        .bind(hasta.primer_dia().to_sqlx())
        .bind(tienda)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn guardar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        costo: CostoNuevo,
    ) -> Result<Option<CostoGuardado>, ErrorPersistencia> {
        // Con versión, solo si sigue siendo esa; sin ella, solo si nadie los escribió mientras tanto.
        let sql = if costo.version.is_some() {
            "UPDATE reportes.costo_del_mes \
             SET moneda = $4, administrativos = $5, publicidad = $6, version = version + 1, actualizado_en = now() \
             WHERE empresa_id = $1 AND fuente_id = $2 AND mes = $3 AND version = $7 \
             RETURNING fuente_id, mes, moneda, administrativos, publicidad, version"
        } else {
            "INSERT INTO reportes.costo_del_mes (empresa_id, fuente_id, mes, moneda, administrativos, publicidad) \
             SELECT $1, $2, $3, $4, $5, $6 WHERE $7::integer IS NULL \
             ON CONFLICT ON CONSTRAINT costo_del_mes_pk DO NOTHING \
             RETURNING fuente_id, mes, moneda, administrativos, publicidad, version"
        };
        let fila: Option<FilaDeCosto> = sqlx::query_as(sql)
            .bind(empresa.valor())
            .bind(costo.tienda)
            .bind(costo.mes.primer_dia().to_sqlx())
            .bind(&costo.moneda)
            .bind(costo.costos.administrativos)
            .bind(costo.costos.publicidad)
            .bind(costo.version)
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }
}
