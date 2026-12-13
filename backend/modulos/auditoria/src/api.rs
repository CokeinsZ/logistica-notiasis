//! Fachada del módulo para los demás: registrar acciones dentro de su transacción.

pub use crate::aplicacion::memoria::AuditoriaEnMemoria;
pub use crate::aplicacion::puertos::Auditar;
pub use crate::dominio::EntradaAuditoria;
pub use crate::infraestructura::postgres::AuditoriaPg;

/// EMP-19 · Lo de este módulo para la exportación de la empresa: un CSV por tabla, sin secretos. En la
/// transacción de quien exporta.
pub async fn exportar(
    c: &mut plataforma::base_datos::UnidadDeTrabajo,
    empresa: nucleo::IdEmpresa,
) -> Result<Vec<plataforma::exportacion::ArchivoExportado>, nucleo::ErrorPersistencia> {
    plataforma::exportacion::tablas(
        c,
        empresa,
        &[("auditoria/auditoria.csv", "auditoria.registro", &[])],
    )
    .await
}
