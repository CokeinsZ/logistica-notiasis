//! Base de datos efímera para pruebas de integración (feature `pruebas`).
//!
//! Crea una base nueva con las migraciones indicadas y la borra al final. Entrega dos pools:
//! `propietario` (dueño de las tablas: prepara datos sin restricciones) y `app`, que trabaja con
//! el rol `notiasis_app` como en producción, sujeto a la seguridad por filas.
//!
//! Necesita `PRUEBAS_DATABASE_URL` con un usuario que pueda crear bases y roles, por ejemplo
//! `postgres://notiasis_propietario:clave@127.0.0.1:5432/notiasis` (la base de `make dev`).

// Utilidad solo para pruebas (feature `pruebas`): si no puede preparar la base, debe fallar con
// un mensaje claro, no devolver un error que la prueba tenga que manejar.
#![allow(clippy::expect_used)]

use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{AssertSqlSafe, PgPool};

use super::{OrigenMigraciones, aplicar_migraciones, combinar_migraciones};

static CONTADOR: AtomicU32 = AtomicU32::new(0);

#[derive(Debug)]
pub struct BaseDePrueba {
    pub propietario: PgPool,
    pub app: PgPool,
    nombre: String,
    administracion: PgConnectOptions,
}

impl BaseDePrueba {
    /// Crea la base y aplica las migraciones. Entra en pánico con un mensaje claro si no puede
    /// (es una utilidad de pruebas).
    pub async fn crear(origenes: &[OrigenMigraciones]) -> Self {
        let url = std::env::var("PRUEBAS_DATABASE_URL").expect(
            "Defina PRUEBAS_DATABASE_URL (p. ej. postgres://notiasis_propietario:clave@127.0.0.1:5432/notiasis) \
             para las pruebas de integración; `make backend-pruebas` la toma de .env",
        );
        let administracion = PgConnectOptions::from_str(&url)
            .expect("PRUEBAS_DATABASE_URL no es válida")
            .options([("timezone", "UTC"), ("jit", "off")]);
        let marca = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_micros())
            .unwrap_or_default();
        let nombre = format!(
            "prueba_{}_{}_{}",
            std::process::id(),
            marca,
            CONTADOR.fetch_add(1, Ordering::Relaxed)
        );

        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(administracion.clone())
            .await
            .expect("No se pudo conectar con PRUEBAS_DATABASE_URL");
        // El rol es de todo el servidor; varias pruebas pueden crearlo a la vez.
        sqlx::query(
            "DO $$ BEGIN CREATE ROLE notiasis_app NOLOGIN; \
             EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL; END $$",
        )
        .execute(&admin)
        .await
        .expect("No se pudo crear el rol notiasis_app");
        // El nombre lo genera esta función (solo letras, números y guiones bajos).
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
            .execute(&admin)
            .await
            .expect("No se pudo crear la base de datos de prueba");
        admin.close().await;

        let opciones = administracion.clone().database(&nombre);
        let propietario = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(opciones.clone())
            .await
            .expect("No se pudo conectar con la base de prueba");
        let migrador = combinar_migraciones(origenes).expect("Migraciones inconsistentes");
        aplicar_migraciones(&propietario, &migrador)
            .await
            .expect("No se pudieron aplicar las migraciones");

        // Mismo servidor, pero cada conexión trabaja como notiasis_app (sin saltarse la RLS).
        let app = PgPoolOptions::new()
            .max_connections(4)
            .after_connect(|conexion, _| {
                Box::pin(async move {
                    sqlx::query("SET ROLE notiasis_app").execute(conexion).await?;
                    Ok(())
                })
            })
            .connect_with(opciones)
            .await
            .expect("No se pudo conectar como notiasis_app");

        Self {
            propietario,
            app,
            nombre,
            administracion,
        }
    }

    /// Cierra las conexiones y borra la base.
    pub async fn eliminar(self) {
        self.app.close().await;
        self.propietario.close().await;
        if let Ok(admin) = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(self.administracion)
            .await
        {
            let _ = sqlx::query(AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {} WITH (FORCE)",
                self.nombre
            )))
            .execute(&admin)
            .await;
            admin.close().await;
        }
    }
}
