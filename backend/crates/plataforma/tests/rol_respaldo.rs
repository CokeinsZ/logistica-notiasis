//! OPS-02 · El rol de los respaldos con PostgreSQL real: entra con su contraseña, ve todas las empresas sin fijar
//! ninguna y no puede escribir.
//!
//! cargo test -p plataforma --features pruebas --test rol_respaldo  (necesita PRUEBAS_DATABASE_URL)

// Archivo de pruebas: los auxiliares también pueden fallar con unwrap.
#![cfg(feature = "pruebas")]
#![allow(clippy::unwrap_used)]

use std::str::FromStr;

use plataforma::base_datos::pruebas::BaseDePrueba;
use plataforma::base_datos::{MIGRACIONES_BASE, OrigenMigraciones, preparar_rol_respaldo};
use sqlx::Connection;
use sqlx::postgres::{PgConnectOptions, PgConnection};

fn url_de_pruebas() -> String {
    std::env::var("PRUEBAS_DATABASE_URL").unwrap()
}

async fn entrar(base: &str, rol: &str, contrasena: &str) -> Result<PgConnection, sqlx::Error> {
    let opciones = PgConnectOptions::from_str(&url_de_pruebas())
        .unwrap()
        .database(base)
        .username(rol)
        .password(contrasena);
    PgConnection::connect_with(&opciones).await
}

#[tokio::test]
async fn el_rol_de_respaldo_lee_todas_las_empresas_y_no_escribe() {
    let base = BaseDePrueba::crear(&[OrigenMigraciones {
        modulo: "base",
        migraciones: &MIGRACIONES_BASE,
    }])
    .await;
    for sentencia in [
        "CREATE SCHEMA ejemplo",
        "CREATE TABLE ejemplo.nota (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, \
         empresa_id bigint NOT NULL, texto text NOT NULL)",
        "CALL nucleo.aislar_por_empresa('ejemplo.nota')",
        "INSERT INTO ejemplo.nota (empresa_id, texto) VALUES (1, 'a'), (2, 'b'), (3, 'c')",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sentencia))
            .execute(&base.propietario)
            .await
            .unwrap();
    }
    let nombre_base: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&base.propietario)
        .await
        .unwrap();
    // Los roles son de todo el servidor: uno propio de esta prueba, para no tocar el `notiasis_respaldo` de `make dev`.
    let rol = format!("notiasis_respaldo_prueba_{}", std::process::id());

    // Dos veces: la segunda no falla y cambia la contraseña. Una contraseña con comillas no rompe nada.
    preparar_rol_respaldo(&base.propietario, &rol, "primera-clave")
        .await
        .unwrap();
    preparar_rol_respaldo(&base.propietario, &rol, "otra 'clave' $$ distinta")
        .await
        .unwrap();
    assert!(entrar(&nombre_base, &rol, "primera-clave").await.is_err());
    let mut conexion = entrar(&nombre_base, &rol, "otra 'clave' $$ distinta")
        .await
        .unwrap();

    // Sin fijar empresa ve las tres (el rol de la aplicación no vería ninguna).
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM ejemplo.nota")
        .fetch_one(&mut conexion)
        .await
        .unwrap();
    assert_eq!(total, 3);
    // Ni escribe ni crea nada, ni siquiera abriendo una transacción de escritura.
    for sentencia in [
        "INSERT INTO ejemplo.nota (empresa_id, texto) VALUES (1, 'x')",
        "UPDATE ejemplo.nota SET texto = 'x'",
        "DELETE FROM ejemplo.nota",
        "CREATE TABLE ejemplo.otra (id int)",
        "BEGIN READ WRITE; DELETE FROM ejemplo.nota",
    ] {
        let error = sqlx::raw_sql(sqlx::AssertSqlSafe(sentencia))
            .execute(&mut conexion)
            .await
            .unwrap_err();
        let codigo = error
            .as_database_error()
            .and_then(|e| e.code())
            .unwrap_or_default();
        // 25006: transacción de solo lectura; 42501: sin permiso.
        assert!(matches!(&*codigo, "25006" | "42501"), "{sentencia}: {error}");
        let _ = sqlx::raw_sql("ROLLBACK").execute(&mut conexion).await;
    }
    conexion.close().await.unwrap();

    base.eliminar().await;
    let mut administracion = PgConnection::connect(&url_de_pruebas()).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP ROLE {rol}")))
        .execute(&mut administracion)
        .await
        .unwrap();
}
