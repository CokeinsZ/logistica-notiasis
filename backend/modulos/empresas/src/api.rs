//! Fachada del módulo para `app`: resolver el actor de cada petición, crear empresas desde la consola
//! y conectar lo que otros módulos hacen al crearse una empresa. Los demás módulos no dependen de
//! `empresas`: reciben el `ActorDeEmpresa` (plan §4.3), y lo poco que necesitan saber de las empresas se lo
//! pasa `app` con estas funciones (p. ej. a quién avisar cuando una cuenta de Dropi se pausa).

use std::collections::HashMap;

use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

pub use crate::aplicacion::puertos::AlCrearEmpresa;
use crate::aplicacion::puertos::RepositorioEmpresas;
pub use crate::aplicacion::{AccesoAEmpresa, ErrorEmpresas};
use crate::infraestructura::postgres::EmpresasPg;

/// Los administradores activos de la empresa, en la transacción de quien llama.
pub async fn administradores(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
    EmpresasPg.administradores(c, empresa).await
}

/// Las empresas activas de la plataforma (alcance `Plataforma`): las suspendidas y cerradas no trabajan.
pub async fn activas(c: &mut UnidadDeTrabajo) -> Result<Vec<IdEmpresa>, ErrorPersistencia> {
    let ids: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM empresas.empresa WHERE estado = 'activa' ORDER BY id")
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
    Ok(ids.into_iter().map(IdEmpresa::nuevo).collect())
}

/// Una empresa para el panel de operación (OPS-03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumenDeEmpresa {
    pub id: IdEmpresa,
    pub nombre: String,
    /// `activa`, `suspendida` o `cerrada`.
    pub estado: String,
    pub miembros_activos: i64,
}

/// Todas las empresas de la plataforma, por nombre (alcance `Plataforma`).
pub async fn resumen(c: &mut UnidadDeTrabajo) -> Result<Vec<ResumenDeEmpresa>, ErrorPersistencia> {
    let filas: Vec<(i64, String, String, i64)> = sqlx::query_as(
        "SELECT e.id, e.nombre, e.estado::text, \
                (SELECT count(*) FROM empresas.miembro m WHERE m.empresa_id = e.id AND m.estado = 'activo') \
         FROM empresas.empresa e ORDER BY nucleo.normalizar(e.nombre), e.id",
    )
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(id, nombre, estado, miembros_activos)| ResumenDeEmpresa {
            id: IdEmpresa::nuevo(id),
            nombre,
            estado,
            miembros_activos,
        })
        .collect())
}

/// El nombre de una empresa (vacío si no existe).
pub async fn nombre(c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<String, ErrorPersistencia> {
    let nombre: Option<String> = sqlx::query_scalar("SELECT nombre FROM empresas.empresa WHERE id = $1")
        .bind(empresa.valor())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(nombre.unwrap_or_default())
}

/// Cómo se ven en la empresa unas personas (su nombre visible), también las que ya salieron: sus gestiones
/// siguen en la historia. Las que nunca fueron de la empresa no aparecen.
pub async fn nombres(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    usuarios: &[IdUsuario],
) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia> {
    if usuarios.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<i64> = usuarios.iter().map(|u| u.valor()).collect();
    let filas: Vec<(i64, String)> = sqlx::query_as(
        "SELECT usuario_id, nombre_visible FROM empresas.miembro WHERE empresa_id = $1 AND usuario_id = ANY($2)",
    )
    .bind(empresa.valor())
    .bind(&ids)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(id, nombre)| (IdUsuario::nuevo(id), nombre))
        .collect())
}

/// Quienes confirman: las personas activas con `gestionar_pedidos` que no son administradores, por nombre (a
/// quiénes puede «ver» un administrador en Mi día, GES-03, como las «Personas» del sistema anterior). Un
/// administrador que gestionó ese día lo suma `gestion`.
pub async fn quienes_gestionan(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia> {
    let filas: Vec<(i64, String)> = sqlx::query_as(
        "SELECT m.usuario_id, m.nombre_visible FROM empresas.miembro m \
         WHERE m.empresa_id = $1 AND m.estado = 'activo' AND m.rol <> 'administrador' \
           AND EXISTS ( \
             SELECT 1 FROM empresas.miembro_permiso p \
             WHERE p.empresa_id = m.empresa_id AND p.usuario_id = m.usuario_id AND p.permiso = 'gestionar_pedidos') \
         ORDER BY nucleo.normalizar(m.nombre_visible)",
    )
    .bind(empresa.valor())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(id, nombre)| (IdUsuario::nuevo(id), nombre))
        .collect())
}

/// EMP-19 · Lo de este módulo para la exportación de la empresa: un CSV por tabla, sin secretos. En la
/// transacción de quien exporta.
pub async fn exportar(
    c: &mut plataforma::base_datos::UnidadDeTrabajo,
    empresa: nucleo::IdEmpresa,
) -> Result<Vec<plataforma::exportacion::ArchivoExportado>, nucleo::ErrorPersistencia> {
    let mut archivos = vec![
        plataforma::exportacion::consulta(
            c,
            Some(empresa),
            "empresa/empresa.csv",
            "SELECT id::text AS id, nombre, nit, estado::text AS estado, creado_en::text AS creado_en, \
             suspendida_en::text AS suspendida_en, motivo_suspension FROM empresas.empresa WHERE id = $1",
        )
        .await?,
    ];
    archivos.extend(
        plataforma::exportacion::tablas(
            c,
            empresa,
            &[
                ("empresa/miembros.csv", "empresas.miembro", &[]),
                (
                    "empresa/permisos_de_miembros.csv",
                    "empresas.miembro_permiso",
                    &[],
                ),
                ("empresa/perfiles.csv", "empresas.perfil", &[]),
                ("empresa/invitaciones.csv", "empresas.invitacion", &["token_hash"]),
                ("empresa/pausas_activas.csv", "empresas.pausa", &[]),
            ],
        )
        .await?,
    );
    Ok(archivos)
}
