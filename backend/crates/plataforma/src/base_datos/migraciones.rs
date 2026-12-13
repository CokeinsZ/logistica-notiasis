//! Migraciones por módulo.
//!
//! Cada módulo guarda su SQL en su carpeta (`modulos/<modulo>/migraciones/`) y lo publica con
//! `sqlx::migrate!`. `notiasis migrar` las reúne en un solo orden global (la versión de cada archivo es
//! una marca de tiempo), las aplica y otorga los permisos del rol de la aplicación. Con
//! `NOTIASIS_RESPALDO_PASSWORD`, prepara además el rol de los respaldos.

use sqlx::PgPool;
use sqlx::migrate::{MigrateError, Migration, Migrator};

/// Migraciones de un módulo, con su nombre para los mensajes de error.
#[derive(Debug, Clone, Copy)]
pub struct OrigenMigraciones {
    pub modulo: &'static str,
    pub migraciones: &'static Migrator,
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorMigraciones {
    #[error("La versión {version} está repetida en los módulos «{primero}» y «{segundo}».")]
    VersionRepetida {
        version: i64,
        primero: &'static str,
        segundo: &'static str,
    },
    #[error("No se pudieron aplicar las migraciones: {0}")]
    Aplicacion(#[from] MigrateError),
    #[error("No se pudieron otorgar los permisos del rol de la aplicación: {0}")]
    Permisos(#[from] sqlx::Error),
}

/// Reúne las migraciones de todos los módulos en un solo migrador ordenado por versión.
/// Falla si dos módulos usan la misma versión.
pub fn combinar_migraciones(origenes: &[OrigenMigraciones]) -> Result<Migrator, ErrorMigraciones> {
    let mut todas: Vec<(&'static str, Migration)> = origenes
        .iter()
        .flat_map(|o| o.migraciones.iter().map(move |m| (o.modulo, m.clone())))
        .collect();
    todas.sort_by_key(|(_, m)| m.version);
    for par in todas.windows(2) {
        if par[0].1.version == par[1].1.version {
            return Err(ErrorMigraciones::VersionRepetida {
                version: par[0].1.version,
                primero: par[0].0,
                segundo: par[1].0,
            });
        }
    }
    Ok(Migrator::with_migrations(
        todas.into_iter().map(|(_, m)| m).collect(),
    ))
}

/// Aplica las migraciones pendientes (con un candado de PostgreSQL: es seguro aunque dos procesos
/// migren a la vez) y otorga los permisos del rol `notiasis_app` sobre todo lo creado.
pub async fn aplicar_migraciones(pool: &PgPool, migrador: &Migrator) -> Result<(), ErrorMigraciones> {
    migrador.run(pool).await?;
    sqlx::query("CALL nucleo.otorgar_permisos_app()")
        .execute(pool)
        .await?;
    Ok(())
}

/// OPS-02 · El rol de los respaldos (`notiasis_respaldo` en producción): entra con su contraseña, lee todos los datos
/// (`pg_read_all_data`, también los de las tablas que creen migraciones futuras), sin la seguridad por filas
/// (`BYPASSRLS`: un respaldo lleva todas las empresas) y no escribe nada (sus transacciones son de solo lectura).
///
/// Lo llama `notiasis migrar` con el rol dueño. Es idempotente y cambia la contraseña si cambió. Los roles son de todo el
/// servidor, no de la base: no van en las migraciones. La contraseña viaja como parámetro, nunca en el texto del SQL.
pub async fn preparar_rol_respaldo(pool: &PgPool, rol: &str, contrasena: &str) -> Result<(), sqlx::Error> {
    let mut transaccion = pool.begin().await?;
    sqlx::query("SELECT set_config('notiasis.rol_respaldo', $1, true), set_config('notiasis.clave_respaldo', $2, true)")
        .bind(rol)
        .bind(contrasena)
        .execute(&mut *transaccion)
        .await?;
    sqlx::query(
        r"DO $$
DECLARE
  rol text := current_setting('notiasis.rol_respaldo');
BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = rol) THEN
    EXECUTE format('CREATE ROLE %I', rol);
  END IF;
  EXECUTE format('ALTER ROLE %I LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION BYPASSRLS', rol);
  EXECUTE format('ALTER ROLE %I PASSWORD %L', rol, current_setting('notiasis.clave_respaldo'));
  EXECUTE format('ALTER ROLE %I SET default_transaction_read_only = on', rol);
  EXECUTE format('GRANT pg_read_all_data TO %I', rol);
  EXECUTE format('GRANT CONNECT ON DATABASE %I TO %I', current_database(), rol);
END $$",
    )
    .execute(&mut *transaccion)
    .await?;
    transaccion.commit().await
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::base_datos::MIGRACIONES_BASE;

    #[test]
    fn detecta_versiones_repetidas() {
        let origenes = [
            OrigenMigraciones {
                modulo: "base",
                migraciones: &MIGRACIONES_BASE,
            },
            OrigenMigraciones {
                modulo: "copia",
                migraciones: &MIGRACIONES_BASE,
            },
        ];
        let error = combinar_migraciones(&origenes).unwrap_err();
        assert!(matches!(
            error,
            ErrorMigraciones::VersionRepetida {
                primero: "base",
                segundo: "copia",
                ..
            }
        ));
    }

    #[test]
    fn la_base_va_primero() {
        let migrador = combinar_migraciones(&[OrigenMigraciones {
            modulo: "base",
            migraciones: &MIGRACIONES_BASE,
        }])
        .unwrap();
        assert_eq!(
            migrador.iter().next().map(|m| m.version),
            Some(20_261_201_000_000)
        );
    }
}
