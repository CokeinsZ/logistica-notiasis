//! Auditoría con PostgreSQL (esquema `auditoria`, solo inserción).

use async_trait::async_trait;
use nucleo::ErrorPersistencia;
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{Auditar, Filtro, LecturaAuditoria, RegistroLeido};
use crate::dominio::EntradaAuditoria;

/// Registra y lee la auditoría dentro de la unidad de trabajo del caso de uso.
#[derive(Debug, Clone, Copy, Default)]
pub struct AuditoriaPg;

#[async_trait]
impl Auditar<UnidadDeTrabajo> for AuditoriaPg {
    async fn registrar(
        &self,
        contexto: &mut UnidadDeTrabajo,
        entrada: EntradaAuditoria,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query(
            "INSERT INTO auditoria.registro \
               (empresa_id, actor, usuario_id, modulo, accion, entidad, entidad_id, antes, despues, ip) \
             VALUES ($1, CASE WHEN $2::bigint IS NULL THEN 'sistema' ELSE 'usuario' END::auditoria.actor, \
                     $2, $3, $4, $5, $6, $7, $8, $9::inet)",
        )
        .bind(entrada.empresa.map(|e| e.valor()))
        .bind(entrada.usuario.map(|u| u.valor()))
        .bind(entrada.modulo)
        .bind(entrada.accion)
        .bind(entrada.entidad)
        .bind(&entrada.entidad_id)
        .bind(entrada.antes)
        .bind(entrada.despues)
        .bind(entrada.ip.map(|ip| ip.to_string()))
        .execute(contexto.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }
}

#[derive(Debug, sqlx::FromRow)]
struct Fila {
    id: i64,
    empresa_id: Option<i64>,
    ocurrido_en: jiff_sqlx::Timestamp,
    usuario_id: Option<i64>,
    modulo: String,
    accion: String,
    entidad: String,
    entidad_id: String,
    antes: Option<serde_json::Value>,
    despues: Option<serde_json::Value>,
    ip: Option<String>,
}

#[async_trait]
impl LecturaAuditoria<UnidadDeTrabajo> for AuditoriaPg {
    async fn listar(
        &self,
        contexto: &mut UnidadDeTrabajo,
        filtro: Filtro,
    ) -> Result<Vec<RegistroLeido>, ErrorPersistencia> {
        // La RLS ya limita a la empresa del alcance; el filtro explícito es la defensa en profundidad.
        let filas: Vec<Fila> = sqlx::query_as(
            "SELECT id, empresa_id, ocurrido_en, usuario_id, modulo, accion, entidad, entidad_id, antes, despues, \
                    host(ip) AS ip \
             FROM auditoria.registro \
             WHERE ($1::bigint IS NULL OR empresa_id = $1) \
               AND (NOT $2 OR empresa_id IS NULL) \
               AND ($3::bigint IS NULL OR id < $3) \
             ORDER BY id DESC \
             LIMIT $4",
        )
        .bind(filtro.empresa.map(|e| e.valor()))
        .bind(filtro.solo_plataforma)
        .bind(filtro.antes_de)
        .bind(filtro.limite)
        .fetch_all(contexto.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|f| RegistroLeido {
                id: f.id,
                empresa_id: f.empresa_id,
                ocurrido_en: f.ocurrido_en.to_jiff(),
                usuario_id: f.usuario_id,
                modulo: f.modulo,
                accion: f.accion,
                entidad: f.entidad,
                entidad_id: f.entidad_id,
                antes: f.antes,
                despues: f.despues,
                ip: f.ip,
            })
            .collect())
    }
}
