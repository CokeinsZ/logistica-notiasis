//! Repositorios de cuentas, sesiones y enlaces con PostgreSQL (esquema `identidad`, sin RLS: las
//! cuentas son globales). Solo se guardan huellas de los tokens, nunca los tokens.

use async_trait::async_trait;
use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{
    Cuenta, CuentaNueva, CuentaParaEntrar, EnlaceNuevo, EnlaceVigente, Proposito, RepositorioCuentas,
    RepositorioEnlaces, RepositorioSesiones, SesionListada, SesionNueva, SesionVigente,
};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct IdentidadPg;

#[derive(sqlx::FromRow)]
struct FilaParaEntrar {
    id: i64,
    nombre: String,
    hash_contrasena: Option<String>,
    activa: bool,
    es_superadministrador: bool,
    intentos_fallidos: i16,
    bloqueado_hasta: Option<jiff_sqlx::Timestamp>,
}

#[derive(sqlx::FromRow)]
struct FilaCuenta {
    id: i64,
    usuario: String,
    nombre: String,
    activa: bool,
    tiene_contrasena: bool,
    es_superadministrador: bool,
}

impl From<FilaCuenta> for Cuenta {
    fn from(f: FilaCuenta) -> Self {
        Self {
            id: IdUsuario::nuevo(f.id),
            usuario: f.usuario,
            nombre: f.nombre,
            activa: f.activa,
            tiene_contrasena: f.tiene_contrasena,
            es_superadministrador: f.es_superadministrador,
        }
    }
}

const COLUMNAS_CUENTA: &str = "id, usuario::text AS usuario, nombre, estado = 'activa' AS activa, \
                               hash_contrasena IS NOT NULL AS tiene_contrasena, es_superadministrador";

#[async_trait]
impl RepositorioCuentas<UnidadDeTrabajo> for IdentidadPg {
    async fn para_entrar(
        &self,
        c: &mut UnidadDeTrabajo,
        usuario: &str,
    ) -> Result<Option<CuentaParaEntrar>, ErrorPersistencia> {
        let fila: Option<FilaParaEntrar> = sqlx::query_as(
            "SELECT id, nombre, hash_contrasena, estado = 'activa' AS activa, es_superadministrador, \
                    intentos_fallidos, bloqueado_hasta \
             FROM identidad.usuario WHERE usuario = $1 FOR UPDATE",
        )
        .bind(usuario)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(|f| CuentaParaEntrar {
            id: IdUsuario::nuevo(f.id),
            nombre: f.nombre,
            hash: f.hash_contrasena,
            activa: f.activa,
            es_superadministrador: f.es_superadministrador,
            intentos_fallidos: f.intentos_fallidos,
            bloqueado_hasta: f.bloqueado_hasta.map(|t| t.to_jiff()),
        }))
    }

    async fn anotar_fallo(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
        intentos: i16,
        bloqueado_hasta: Option<Timestamp>,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "UPDATE identidad.usuario SET intentos_fallidos = $2, bloqueado_hasta = $3 WHERE id = $1",
        )
        .bind(cuenta.valor())
        .bind(intentos)
        .bind(bloqueado_hasta.map(ToSqlx::to_sqlx))
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn anotar_acceso(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "UPDATE identidad.usuario SET intentos_fallidos = 0, bloqueado_hasta = NULL, ultimo_acceso_en = $2 \
             WHERE id = $1",
        )
        .bind(cuenta.valor())
        .bind(ahora.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn crear(
        &self,
        c: &mut UnidadDeTrabajo,
        nueva: CuentaNueva,
    ) -> Result<IdUsuario, ErrorPersistencia> {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO identidad.usuario (usuario, nombre, hash_contrasena, es_superadministrador) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(nueva.usuario.como_texto())
        .bind(nueva.nombre.como_texto())
        .bind(nueva.hash)
        .bind(nueva.es_superadministrador)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(IdUsuario::nuevo(id))
    }

    async fn por_id(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
    ) -> Result<Option<Cuenta>, ErrorPersistencia> {
        let fila: Option<FilaCuenta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_CUENTA} FROM identidad.usuario WHERE id = $1"
        )))
        .bind(cuenta.valor())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn por_usuario(
        &self,
        c: &mut UnidadDeTrabajo,
        usuario: &str,
    ) -> Result<Option<Cuenta>, ErrorPersistencia> {
        let fila: Option<FilaCuenta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_CUENTA} FROM identidad.usuario WHERE usuario = $1"
        )))
        .bind(usuario)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn varias(
        &self,
        c: &mut UnidadDeTrabajo,
        cuentas: &[IdUsuario],
    ) -> Result<Vec<Cuenta>, ErrorPersistencia> {
        let ids: Vec<i64> = cuentas.iter().map(|c| c.valor()).collect();
        let filas: Vec<FilaCuenta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS_CUENTA} FROM identidad.usuario WHERE id = ANY($1)"
        )))
        .bind(&ids)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas.into_iter().map(Into::into).collect())
    }

    async fn huella_de(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
    ) -> Result<Option<String>, ErrorPersistencia> {
        let huella: Option<Option<String>> =
            sqlx::query_scalar("SELECT hash_contrasena FROM identidad.usuario WHERE id = $1")
                .bind(cuenta.valor())
                .fetch_optional(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        Ok(huella.flatten())
    }

    async fn cambiar_contrasena(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
        hash: &str,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "UPDATE identidad.usuario SET hash_contrasena = $2, intentos_fallidos = 0, bloqueado_hasta = NULL \
             WHERE id = $1",
        )
        .bind(cuenta.valor())
        .bind(hash)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn hacer_superadministrador(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query("UPDATE identidad.usuario SET es_superadministrador = true WHERE id = $1")
            .bind(cuenta.valor())
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn superadministradores(
        &self,
        c: &mut UnidadDeTrabajo,
    ) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM identidad.usuario WHERE es_superadministrador AND estado = 'activa' ORDER BY id",
        )
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(ids.into_iter().map(IdUsuario::nuevo).collect())
    }
}

#[derive(sqlx::FromRow)]
struct FilaSesion {
    id: i64,
    usuario_id: i64,
    nombre: String,
    es_superadministrador: bool,
    recordarme: bool,
    creada_en: jiff_sqlx::Timestamp,
    ultimo_uso_en: jiff_sqlx::Timestamp,
}

#[derive(sqlx::FromRow)]
struct FilaSesionListada {
    id: i64,
    creada_en: jiff_sqlx::Timestamp,
    ultimo_uso_en: jiff_sqlx::Timestamp,
    ip: Option<String>,
    agente_usuario: Option<String>,
}

#[async_trait]
impl RepositorioSesiones<UnidadDeTrabajo> for IdentidadPg {
    async fn crear(&self, c: &mut UnidadDeTrabajo, nueva: SesionNueva) -> Result<i64, ErrorPersistencia> {
        sqlx::query_scalar(
            "INSERT INTO identidad.sesion (usuario_id, token_hash, recordarme, creada_en, ultimo_uso_en, expira_en, ip, agente_usuario) \
             VALUES ($1, $2, $3, $4, $4, $5, $6::inet, $7) RETURNING id",
        )
        .bind(nueva.usuario.valor())
        .bind(nueva.huella.as_slice())
        .bind(nueva.recordarme)
        .bind(nueva.creada_en.to_sqlx())
        .bind(nueva.expira_en.to_sqlx())
        .bind(nueva.ip)
        .bind(nueva.agente_usuario)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn vigente(
        &self,
        c: &mut UnidadDeTrabajo,
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<SesionVigente>, ErrorPersistencia> {
        let fila: Option<FilaSesion> = sqlx::query_as(
            "SELECT s.id, s.usuario_id, u.nombre, u.es_superadministrador, s.recordarme, s.creada_en, s.ultimo_uso_en \
             FROM identidad.sesion s JOIN identidad.usuario u ON u.id = s.usuario_id \
             WHERE s.token_hash = $1 AND s.revocada_en IS NULL AND s.expira_en > $2 AND u.estado = 'activa'",
        )
        .bind(huella.as_slice())
        .bind(ahora.to_sqlx())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(|f| SesionVigente {
            id: f.id,
            usuario: IdUsuario::nuevo(f.usuario_id),
            nombre: f.nombre,
            es_superadministrador: f.es_superadministrador,
            recordarme: f.recordarme,
            creada_en: f.creada_en.to_jiff(),
            ultimo_uso_en: f.ultimo_uso_en.to_jiff(),
        }))
    }

    async fn tocar(
        &self,
        c: &mut UnidadDeTrabajo,
        sesion: i64,
        ahora: Timestamp,
        expira_en: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query("UPDATE identidad.sesion SET ultimo_uso_en = $2, expira_en = $3 WHERE id = $1")
            .bind(sesion)
            .bind(ahora.to_sqlx())
            .bind(expira_en.to_sqlx())
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn revocar_por_huella(
        &self,
        c: &mut UnidadDeTrabajo,
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "UPDATE identidad.sesion SET revocada_en = $2 WHERE token_hash = $1 AND revocada_en IS NULL",
        )
        .bind(huella.as_slice())
        .bind(ahora.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn revocar_de(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
        excepto: Option<i64>,
        ahora: Timestamp,
    ) -> Result<u64, ErrorPersistencia> {
        let resultado = sqlx::query(
            "UPDATE identidad.sesion SET revocada_en = $3 \
             WHERE usuario_id = $1 AND revocada_en IS NULL AND ($2::bigint IS NULL OR id <> $2)",
        )
        .bind(cuenta.valor())
        .bind(excepto)
        .bind(ahora.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(resultado.rows_affected())
    }

    async fn revocar_una(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
        sesion: i64,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let resultado = sqlx::query(
            "UPDATE identidad.sesion SET revocada_en = $3 WHERE id = $2 AND usuario_id = $1 AND revocada_en IS NULL",
        )
        .bind(cuenta.valor())
        .bind(sesion)
        .bind(ahora.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(resultado.rows_affected() == 1)
    }

    async fn vigentes_de(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Vec<SesionListada>, ErrorPersistencia> {
        let filas: Vec<FilaSesionListada> = sqlx::query_as(
            "SELECT id, creada_en, ultimo_uso_en, host(ip) AS ip, agente_usuario FROM identidad.sesion \
             WHERE usuario_id = $1 AND revocada_en IS NULL AND expira_en > $2 ORDER BY ultimo_uso_en DESC",
        )
        .bind(cuenta.valor())
        .bind(ahora.to_sqlx())
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|f| SesionListada {
                id: f.id,
                creada_en: f.creada_en.to_jiff(),
                ultimo_uso_en: f.ultimo_uso_en.to_jiff(),
                ip: f.ip,
                agente_usuario: f.agente_usuario,
            })
            .collect())
    }
}

#[derive(sqlx::FromRow)]
struct FilaEnlace {
    id: i64,
    usuario_id: i64,
    proposito: String,
    usuario: String,
    nombre: String,
}

#[async_trait]
impl RepositorioEnlaces<UnidadDeTrabajo> for IdentidadPg {
    async fn crear(&self, c: &mut UnidadDeTrabajo, nuevo: EnlaceNuevo) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "INSERT INTO identidad.token_usuario (usuario_id, proposito, token_hash, creado_por, creado_en, expira_en) \
             VALUES ($1, $2::identidad.proposito_token, $3, $4, $5, $6)",
        )
        .bind(nuevo.cuenta.valor())
        .bind(nuevo.proposito.clave())
        .bind(nuevo.huella.as_slice())
        .bind(nuevo.creado_por.map(IdUsuario::valor))
        .bind(nuevo.creado_en.to_sqlx())
        .bind(nuevo.expira_en.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn vigente(
        &self,
        c: &mut UnidadDeTrabajo,
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<EnlaceVigente>, ErrorPersistencia> {
        let fila: Option<FilaEnlace> = sqlx::query_as(
            "SELECT t.id, t.usuario_id, t.proposito::text AS proposito, u.usuario::text AS usuario, u.nombre \
             FROM identidad.token_usuario t JOIN identidad.usuario u ON u.id = t.usuario_id \
             WHERE t.token_hash = $1 AND t.usado_en IS NULL AND t.expira_en > $2 \
             FOR UPDATE OF t",
        )
        .bind(huella.as_slice())
        .bind(ahora.to_sqlx())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(|f| EnlaceVigente {
            id: f.id,
            cuenta: IdUsuario::nuevo(f.usuario_id),
            proposito: if f.proposito == "recuperacion" {
                Proposito::Recuperacion
            } else {
                Proposito::Activacion
            },
            usuario: f.usuario,
            nombre: f.nombre,
        }))
    }

    async fn marcar_usado(
        &self,
        c: &mut UnidadDeTrabajo,
        enlace: i64,
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query("UPDATE identidad.token_usuario SET usado_en = $2 WHERE id = $1")
            .bind(enlace)
            .bind(ahora.to_sqlx())
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn anular_de(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: IdUsuario,
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia> {
        // Se marcan como usados (no se borran): quedan como rastro hasta el mantenimiento.
        sqlx::query(
            "UPDATE identidad.token_usuario SET usado_en = $2 WHERE usuario_id = $1 AND usado_en IS NULL",
        )
        .bind(cuenta.valor())
        .bind(ahora.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }
}

/// OPS-04 · Sesiones y enlaces vencidos o revocados (usados) hace más de 30 días.
pub(crate) async fn limpiar(pool: &sqlx::PgPool) -> Result<u64, ErrorPersistencia> {
    let mut c = UnidadDeTrabajo::iniciar(pool, nucleo::Alcance::Global)
        .await
        .map_err(a_error_persistencia)?;
    let sesiones = sqlx::query(
        "DELETE FROM identidad.sesion WHERE expira_en < now() - interval '30 days' \
                                         OR revocada_en < now() - interval '30 days'",
    )
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .rows_affected();
    let enlaces = sqlx::query(
        "DELETE FROM identidad.token_usuario WHERE expira_en < now() - interval '30 days' \
                                                OR usado_en < now() - interval '30 days'",
    )
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .rows_affected();
    c.confirmar().await.map_err(a_error_persistencia)?;
    Ok(sesiones + enlaces)
}
