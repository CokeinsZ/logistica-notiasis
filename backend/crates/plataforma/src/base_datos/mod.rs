//! PostgreSQL: conexión, migraciones combinadas por módulo, unidad de trabajo con el alcance de
//! cada transacción y traducción de errores.

mod migraciones;
#[cfg(feature = "pruebas")]
pub mod pruebas;
mod transacciones;
mod unidad_de_trabajo;

use std::str::FromStr;
use std::time::Duration;

use nucleo::ErrorPersistencia;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

pub use migraciones::{
    ErrorMigraciones, OrigenMigraciones, aplicar_migraciones, combinar_migraciones, preparar_rol_respaldo,
};
pub use transacciones::TransaccionesPg;
pub use unidad_de_trabajo::UnidadDeTrabajo;

use crate::configuracion::ConfiguracionBaseDatos;

/// Migraciones de la base compartida (extensiones, `nucleo` y aislamiento por empresa).
/// Van antes que las de los módulos.
pub static MIGRACIONES_BASE: Migrator = sqlx::migrate!("./migraciones");

/// Opciones de conexión. Cada conexión trabaja en UTC (la hora de Bogotá la calcula la
/// aplicación o las columnas generadas) y sin JIT: en consultas cortas agrega unos 200 ms
/// (`docs/diseno/base-de-datos.md`, §3.3).
pub fn opciones(configuracion: &ConfiguracionBaseDatos) -> Result<PgConnectOptions, sqlx::Error> {
    let mut opciones = PgConnectOptions::from_str(configuracion.url.exponer())?
        .application_name("notiasis")
        .options([("timezone", "UTC"), ("jit", "off")]);
    if let Some(contrasena) = &configuracion.contrasena {
        opciones = opciones.password(contrasena.exponer());
    }
    Ok(opciones)
}

/// Crea el pool de conexiones.
pub async fn conectar(configuracion: &ConfiguracionBaseDatos) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(configuracion.max_conexiones)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(opciones(configuracion)?)
        .await
}

/// Traduce un error de SQLx al error de persistencia del núcleo, conservando el nombre de la
/// restricción violada para que el caso de uso decida qué decirle a la persona.
pub fn a_error_persistencia(error: sqlx::Error) -> ErrorPersistencia {
    match &error {
        sqlx::Error::Database(db) => {
            let restriccion = db.constraint().unwrap_or_default().to_owned();
            match db.code().as_deref() {
                Some("23505") => ErrorPersistencia::Duplicado { restriccion },
                Some("23514" | "23503" | "23502" | "23P01") => ErrorPersistencia::Restriccion { restriccion },
                // RLS: «new row violates row-level security policy» o permiso denegado.
                Some("42501") => ErrorPersistencia::FueraDeAlcance,
                Some("40P01" | "40001") => ErrorPersistencia::Concurrencia,
                _ => ErrorPersistencia::Otro(error.to_string()),
            }
        }
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Io(_) => {
            ErrorPersistencia::NoDisponible
        }
        _ => ErrorPersistencia::Otro(error.to_string()),
    }
}
