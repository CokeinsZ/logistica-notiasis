//! Catálogos compartidos con PostgreSQL: transportadoras, municipios y sus alias (sin `empresa_id` ni
//! RLS). Reconocer ciudades sí toca las tablas de las empresas: corre en modo plataforma.

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use super::corrupto;
use crate::aplicacion::puertos::{AliasMunicipio, CatalogoCompartido, CiudadSinReconocer, MunicipioResumen};
use crate::dominio::{DatosTransportadora, IdTransportadora, Pais, Transportadora};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CatalogoPg;

#[derive(sqlx::FromRow)]
struct FilaTransportadora {
    id: i16,
    pais: String,
    nombre: String,
    url_rastreo: Option<String>,
    activa: bool,
    alias: Vec<String>,
}

impl TryFrom<FilaTransportadora> for Transportadora {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaTransportadora) -> Result<Self, Self::Error> {
        Ok(Self {
            id: IdTransportadora::nuevo(f.id),
            pais: Pais::nuevo(&f.pais).map_err(|_| corrupto("país de transportadora"))?,
            nombre: f.nombre,
            url_rastreo: f.url_rastreo,
            activa: f.activa,
            alias: f.alias,
        })
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct FilaMunicipio {
    id: i32,
    codigo: String,
    nombre: String,
    departamento: String,
}

impl From<FilaMunicipio> for MunicipioResumen {
    fn from(f: FilaMunicipio) -> Self {
        Self {
            id: f.id,
            codigo: f.codigo,
            nombre: f.nombre,
            departamento: f.departamento,
        }
    }
}

#[derive(sqlx::FromRow)]
struct FilaAlias {
    pais: String,
    alias_departamento: String,
    alias_ciudad: String,
    #[sqlx(flatten)]
    municipio: FilaMunicipio,
}

impl From<FilaAlias> for AliasMunicipio {
    fn from(f: FilaAlias) -> Self {
        Self {
            pais: f.pais,
            departamento: f.alias_departamento,
            ciudad: f.alias_ciudad,
            municipio: f.municipio.into(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct FilaSinReconocer {
    departamento: String,
    ciudad: String,
    ejemplo: String,
    recomendaciones: i64,
    oficinas: i64,
    empresas: i64,
}

impl From<FilaSinReconocer> for CiudadSinReconocer {
    fn from(f: FilaSinReconocer) -> Self {
        Self {
            departamento: f.departamento,
            ciudad: f.ciudad,
            ejemplo: f.ejemplo,
            recomendaciones: f.recomendaciones,
            oficinas: f.oficinas,
            empresas: f.empresas,
        }
    }
}

/// Un municipio con el nombre de su departamento (`m` y `d` en la consulta).
const COLUMNAS_MUNICIPIO: &str = "m.id, m.codigo, m.nombre, d.nombre AS departamento";

#[async_trait]
impl CatalogoCompartido<UnidadDeTrabajo> for CatalogoPg {
    async fn transportadoras(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: Option<&Pais>,
        incluir_inactivas: bool,
    ) -> Result<Vec<Transportadora>, ErrorPersistencia> {
        let filas: Vec<FilaTransportadora> = sqlx::query_as(
            "SELECT t.id, t.pais, t.nombre, t.url_rastreo, t.activa, \
                    coalesce(array_agg(a.alias ORDER BY a.alias) FILTER (WHERE a.alias IS NOT NULL), '{}') AS alias \
             FROM envios.transportadora t \
             LEFT JOIN envios.alias_transportadora a ON a.pais = t.pais AND a.transportadora_id = t.id \
             WHERE ($1::text IS NULL OR t.pais = $1) AND (t.activa OR $2) \
             GROUP BY t.id \
             ORDER BY t.pais, nucleo.normalizar(t.nombre)",
        )
        .bind(pais.map(Pais::codigo))
        .bind(incluir_inactivas)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas.into_iter().map(Transportadora::try_from).collect()
    }

    async fn crear_transportadora(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: &Pais,
        datos: &DatosTransportadora,
    ) -> Result<IdTransportadora, ErrorPersistencia> {
        let id: i16 = sqlx::query_scalar(
            "INSERT INTO envios.transportadora (pais, nombre, url_rastreo, activa) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(pais.codigo())
        .bind(datos.nombre.como_texto())
        .bind(datos.url_rastreo.as_ref().map(|u| u.como_texto()))
        .bind(datos.activa)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(IdTransportadora::nuevo(id))
    }

    async fn editar_transportadora(
        &self,
        c: &mut UnidadDeTrabajo,
        id: IdTransportadora,
        datos: &DatosTransportadora,
    ) -> Result<bool, ErrorPersistencia> {
        let hecho = sqlx::query(
            "UPDATE envios.transportadora SET nombre = $2, url_rastreo = $3, activa = $4 WHERE id = $1",
        )
        .bind(id.valor())
        .bind(datos.nombre.como_texto())
        .bind(datos.url_rastreo.as_ref().map(|u| u.como_texto()))
        .bind(datos.activa)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(hecho.rows_affected() == 1)
    }

    async fn reemplazar_alias(
        &self,
        c: &mut UnidadDeTrabajo,
        id: IdTransportadora,
        alias: &[String],
    ) -> Result<Vec<String>, ErrorPersistencia> {
        sqlx::query("DELETE FROM envios.alias_transportadora WHERE transportadora_id = $1")
            .bind(id.valor())
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        // Se rechaza el alias que ya es de otra transportadora del país, o que es su nombre (el nombre
        // gana al reconocer). Uno igual al propio nombre no hace falta: se omite.
        let rechazados: Vec<String> = sqlx::query_scalar(
            "WITH t AS (SELECT id, pais, nucleo.normalizar(nombre) AS nombre FROM envios.transportadora WHERE id = $1), \
                  entrada AS ( \
                    SELECT DISTINCT ON (nucleo.normalizar(x.escrito)) x.escrito, nucleo.normalizar(x.escrito) AS alias \
                    FROM unnest($2::text[]) AS x(escrito) \
                    WHERE nucleo.normalizar(x.escrito) <> '' \
                    ORDER BY nucleo.normalizar(x.escrito), x.escrito), \
                  de_otra AS ( \
                    SELECT e.escrito FROM entrada e, t \
                    WHERE EXISTS (SELECT 1 FROM envios.transportadora o \
                                  WHERE o.pais = t.pais AND o.id <> t.id AND nucleo.normalizar(o.nombre) = e.alias)), \
                  guardados AS ( \
                    INSERT INTO envios.alias_transportadora (pais, alias, transportadora_id) \
                    SELECT t.pais, e.alias, t.id FROM entrada e, t \
                    WHERE e.alias <> t.nombre AND e.escrito NOT IN (SELECT escrito FROM de_otra) \
                    ON CONFLICT (pais, alias) DO NOTHING \
                    RETURNING alias) \
             SELECT e.escrito FROM entrada e, t \
             WHERE e.alias <> t.nombre AND e.alias NOT IN (SELECT alias FROM guardados) \
             ORDER BY 1",
        )
        .bind(id.valor())
        .bind(alias)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(rechazados)
    }

    async fn buscar_municipios(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: &Pais,
        texto: &str,
        limite: i64,
    ) -> Result<Vec<MunicipioResumen>, ErrorPersistencia> {
        // Por nombre (con el departamento: «granada meta») o por un alias; primero los que empiezan
        // por el texto. Son unos mil municipios por país: no hace falta índice.
        let filas: Vec<FilaMunicipio> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_MUNICIPIO} \
             FROM envios.municipio m \
             JOIN envios.departamento d ON d.id = m.departamento_id \
             CROSS JOIN (SELECT nucleo.normalizar($2) AS t) q \
             WHERE d.pais = $1 \
               AND (strpos(nucleo.normalizar(m.nombre || ' ' || d.nombre), q.t) > 0 \
                    OR EXISTS (SELECT 1 FROM envios.alias_municipio a \
                               WHERE a.municipio_id = m.id AND strpos(a.ciudad, q.t) > 0)) \
             ORDER BY NOT starts_with(nucleo.normalizar(m.nombre), q.t), nucleo.normalizar(m.nombre), \
                      nucleo.normalizar(d.nombre) \
             LIMIT $3"
        )))
        .bind(pais.codigo())
        .bind(texto)
        .bind(limite)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn municipio(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: &Pais,
        id: i32,
    ) -> Result<Option<MunicipioResumen>, ErrorPersistencia> {
        let fila: Option<FilaMunicipio> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_MUNICIPIO} FROM envios.municipio m \
             JOIN envios.departamento d ON d.id = m.departamento_id \
             WHERE d.pais = $1 AND m.id = $2"
        )))
        .bind(pais.codigo())
        .bind(id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn resolver_municipio(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
    ) -> Result<Option<i32>, ErrorPersistencia> {
        sqlx::query_scalar("SELECT envios.resolver_municipio($1, $2, $3)")
            .bind(pais.codigo())
            .bind(departamento)
            .bind(ciudad)
            .fetch_one(c.conexion())
            .await
            .map_err(a_error_persistencia)
    }

    async fn alias_de_municipios(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: &Pais,
    ) -> Result<Vec<AliasMunicipio>, ErrorPersistencia> {
        let filas: Vec<FilaAlias> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT a.pais, a.departamento AS alias_departamento, a.ciudad AS alias_ciudad, {COLUMNAS_MUNICIPIO} \
             FROM envios.alias_municipio a \
             JOIN envios.municipio m ON m.id = a.municipio_id \
             JOIN envios.departamento d ON d.id = m.departamento_id \
             WHERE a.pais = $1 \
             ORDER BY a.ciudad, a.departamento"
        )))
        .bind(pais.codigo())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn guardar_alias_municipio(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
        municipio: i32,
        por: IdUsuario,
    ) -> Result<AliasMunicipio, ErrorPersistencia> {
        let fila: FilaAlias = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH a AS ( \
               INSERT INTO envios.alias_municipio (pais, departamento, ciudad, municipio_id, creado_por) \
               VALUES ($1, nucleo.normalizar($2), nucleo.normalizar($3), $4, $5) \
               ON CONFLICT (pais, departamento, ciudad) DO UPDATE \
                 SET municipio_id = EXCLUDED.municipio_id, creado_por = EXCLUDED.creado_por, creado_en = now() \
               RETURNING pais, departamento, ciudad, municipio_id) \
             SELECT a.pais, a.departamento AS alias_departamento, a.ciudad AS alias_ciudad, {COLUMNAS_MUNICIPIO} \
             FROM a \
             JOIN envios.municipio m ON m.id = a.municipio_id \
             JOIN envios.departamento d ON d.id = m.departamento_id"
        )))
        .bind(pais.codigo())
        .bind(departamento)
        .bind(ciudad)
        .bind(municipio)
        .bind(por.valor())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.into())
    }

    async fn borrar_alias_municipio(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
    ) -> Result<Option<AliasMunicipio>, ErrorPersistencia> {
        let fila: Option<FilaAlias> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "WITH a AS ( \
               DELETE FROM envios.alias_municipio \
               WHERE pais = $1 AND departamento = nucleo.normalizar($2) AND ciudad = nucleo.normalizar($3) \
               RETURNING pais, departamento, ciudad, municipio_id) \
             SELECT a.pais, a.departamento AS alias_departamento, a.ciudad AS alias_ciudad, {COLUMNAS_MUNICIPIO} \
             FROM a \
             JOIN envios.municipio m ON m.id = a.municipio_id \
             JOIN envios.departamento d ON d.id = m.departamento_id"
        )))
        .bind(pais.codigo())
        .bind(departamento)
        .bind(ciudad)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn reconocer_ciudades(
        &self,
        c: &mut UnidadDeTrabajo,
        pais: &Pais,
    ) -> Result<u64, ErrorPersistencia> {
        // Una empresa no puede tener dos recomendaciones del mismo municipio: si dos ciudades escritas
        // resultan ser el mismo, se reconoce solo la primera (la otra queda en la lista para revisar).
        // La versión no cambia: nadie editó la recomendación ni la oficina.
        let reconocidas: i64 = sqlx::query_scalar(
            "WITH candidatas AS ( \
               SELECT DISTINCT ON (r.empresa_id, x.municipio_id) r.id, x.municipio_id \
               FROM envios.recomendacion r \
               CROSS JOIN LATERAL (SELECT envios.resolver_municipio($1, '', r.ciudad) AS municipio_id) x \
               WHERE r.municipio_id IS NULL AND x.municipio_id IS NOT NULL \
                 AND NOT EXISTS (SELECT 1 FROM envios.recomendacion o \
                                 WHERE o.empresa_id = r.empresa_id AND o.municipio_id = x.municipio_id) \
               ORDER BY r.empresa_id, x.municipio_id, r.id), \
             recomendaciones AS ( \
               UPDATE envios.recomendacion r SET municipio_id = c.municipio_id \
               FROM candidatas c WHERE r.id = c.id \
               RETURNING 1), \
             oficinas AS ( \
               UPDATE envios.oficina o SET municipio_id = x.municipio_id \
               FROM (SELECT id, envios.resolver_municipio($1, departamento, ciudad) AS municipio_id \
                     FROM envios.oficina WHERE municipio_id IS NULL) x \
               WHERE o.id = x.id AND x.municipio_id IS NOT NULL \
               RETURNING 1) \
             SELECT (SELECT count(*) FROM recomendaciones) + (SELECT count(*) FROM oficinas)",
        )
        .bind(pais.codigo())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        u64::try_from(reconocidas).map_err(|_| corrupto("conteo de ciudades reconocidas"))
    }

    async fn ciudades_sin_reconocer(
        &self,
        c: &mut UnidadDeTrabajo,
    ) -> Result<Vec<CiudadSinReconocer>, ErrorPersistencia> {
        let filas: Vec<FilaSinReconocer> = sqlx::query_as(
            "WITH escritas AS ( \
               SELECT '' AS departamento, ciudad, empresa_id, 1 AS recomendaciones, 0 AS oficinas \
               FROM envios.recomendacion WHERE municipio_id IS NULL \
               UNION ALL \
               SELECT departamento, ciudad, empresa_id, 0, 1 \
               FROM envios.oficina WHERE municipio_id IS NULL) \
             SELECT nucleo.normalizar(departamento) AS departamento, nucleo.normalizar(ciudad) AS ciudad, \
                    min(ciudad) AS ejemplo, sum(recomendaciones)::bigint AS recomendaciones, \
                    sum(oficinas)::bigint AS oficinas, count(DISTINCT empresa_id) AS empresas \
             FROM escritas \
             GROUP BY 1, 2 \
             ORDER BY count(DISTINCT empresa_id) DESC, 2, 1",
        )
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }
}

/// Los nombres se resuelven una vez cada uno (una página trae la misma ciudad muchas veces).
pub(crate) async fn resolver_municipios(
    c: &mut UnidadDeTrabajo,
    pais: &str,
    lugares: &[(&str, &str)],
) -> Result<Vec<Option<i32>>, ErrorPersistencia> {
    let mut distintos: Vec<(&str, &str)> = lugares.to_vec();
    distintos.sort_unstable();
    distintos.dedup();
    let (departamentos, ciudades): (Vec<&str>, Vec<&str>) = distintos.iter().copied().unzip();
    let resueltos: Vec<Option<i32>> = sqlx::query_scalar(
        "SELECT envios.resolver_municipio($1, d, c) \
         FROM unnest($2::text[], $3::text[]) WITH ORDINALITY AS l(d, c, n) ORDER BY n",
    )
    .bind(pais)
    .bind(&departamentos)
    .bind(&ciudades)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(lugares
        .iter()
        .map(|l| {
            distintos
                .binary_search(l)
                .ok()
                .and_then(|i| resueltos.get(i).copied().flatten())
        })
        .collect())
}

pub(crate) async fn resolver_transportadoras(
    c: &mut UnidadDeTrabajo,
    pais: &str,
    nombres: &[&str],
) -> Result<Vec<Option<i16>>, ErrorPersistencia> {
    let mut distintos: Vec<&str> = nombres.to_vec();
    distintos.sort_unstable();
    distintos.dedup();
    let resueltas: Vec<Option<i16>> = sqlx::query_scalar(
        "SELECT envios.resolver_transportadora($1, n) FROM unnest($2::text[]) WITH ORDINALITY AS t(n, o) ORDER BY o",
    )
    .bind(pais)
    .bind(&distintos)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(nombres
        .iter()
        .map(|n| {
            distintos
                .binary_search(n)
                .ok()
                .and_then(|i| resueltas.get(i).copied().flatten())
        })
        .collect())
}

/// El nombre y la página de rastreo de una transportadora (para los mensajes de WhatsApp).
pub(crate) async fn nombre_y_rastreo(
    c: &mut UnidadDeTrabajo,
    id: i16,
) -> Result<Option<(String, Option<String>)>, ErrorPersistencia> {
    sqlx::query_as("SELECT nombre, url_rastreo FROM envios.transportadora WHERE id = $1")
        .bind(id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)
}
