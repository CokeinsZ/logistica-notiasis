//! Aislamiento por empresa con PostgreSQL real: la unidad de trabajo fija el alcance y la
//! seguridad por filas (creada con `nucleo.aislar_por_empresa`) hace el resto.
//!
//! cargo test -p plataforma --features pruebas --test aislamiento  (necesita PRUEBAS_DATABASE_URL)

// Archivo de pruebas: los auxiliares también pueden fallar con unwrap.
#![cfg(feature = "pruebas")]
#![allow(clippy::unwrap_used)]

use nucleo::{Alcance, IdEmpresa, IdUsuario};
use plataforma::base_datos::pruebas::BaseDePrueba;
use plataforma::base_datos::{MIGRACIONES_BASE, OrigenMigraciones, UnidadDeTrabajo, a_error_persistencia};

fn de(empresa: i64) -> Alcance {
    Alcance::Empresa {
        empresa: IdEmpresa::nuevo(empresa),
        usuario: IdUsuario::nuevo(1),
    }
}

async fn contar(base: &BaseDePrueba, alcance: Alcance) -> i64 {
    let mut unidad = UnidadDeTrabajo::iniciar(&base.app, alcance).await.unwrap();
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM ejemplo.nota")
        .fetch_one(unidad.conexion())
        .await
        .unwrap();
    unidad.confirmar().await.unwrap();
    total
}

/// Base con la migración común y una tabla de empresa de ejemplo con dos empresas.
async fn preparar() -> BaseDePrueba {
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
        "INSERT INTO ejemplo.nota (empresa_id, texto) VALUES (1, 'a'), (1, 'b'), (2, 'c')",
        // Como hace `notiasis migrar` al final: permisos del rol de la aplicación sobre lo nuevo.
        "CALL nucleo.otorgar_permisos_app()",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sentencia))
            .execute(&base.propietario)
            .await
            .unwrap();
    }
    base
}

#[tokio::test]
async fn cada_empresa_solo_ve_lo_suyo_y_sin_alcance_no_se_ve_nada() {
    let base = preparar().await;
    assert_eq!(contar(&base, de(1)).await, 2);
    assert_eq!(contar(&base, de(2)).await, 1);
    assert_eq!(contar(&base, de(3)).await, 0);
    assert_eq!(contar(&base, Alcance::Global).await, 0);
    assert_eq!(contar(&base, Alcance::Plataforma).await, 3);
    base.eliminar().await;
}

#[tokio::test]
async fn no_se_puede_escribir_en_otra_empresa() {
    let base = preparar().await;
    let mut unidad = UnidadDeTrabajo::iniciar(&base.app, de(1)).await.unwrap();
    let error = sqlx::query("INSERT INTO ejemplo.nota (empresa_id, texto) VALUES (2, 'intruso')")
        .execute(unidad.conexion())
        .await
        .unwrap_err();
    assert_eq!(
        a_error_persistencia(error),
        nucleo::ErrorPersistencia::FueraDeAlcance
    );
    drop(unidad);

    let mut unidad = UnidadDeTrabajo::iniciar(&base.app, de(1)).await.unwrap();
    let cambiadas = sqlx::query("UPDATE ejemplo.nota SET texto = 'x' WHERE empresa_id = 2")
        .execute(unidad.conexion())
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(cambiadas, 0, "las filas de otra empresa no existen para esta");
    unidad.confirmar().await.unwrap();
    base.eliminar().await;
}

#[tokio::test]
async fn una_conexion_reutilizada_no_arrastra_la_empresa_anterior() {
    let base = preparar().await;
    // El pool de la app tiene varias conexiones; se repite para pasar por todas.
    for _ in 0..8 {
        assert_eq!(contar(&base, de(1)).await, 2);
        assert_eq!(contar(&base, Alcance::Global).await, 0);
    }
    // Ni siquiera fuera de una unidad de trabajo queda la empresa fijada.
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM ejemplo.nota")
        .fetch_one(&base.app)
        .await
        .unwrap();
    assert_eq!(total, 0);
    base.eliminar().await;
}

#[tokio::test]
async fn el_rol_de_la_aplicacion_no_puede_cambiar_la_estructura() {
    let base = preparar().await;
    let mut unidad = UnidadDeTrabajo::iniciar(&base.app, Alcance::Plataforma)
        .await
        .unwrap();
    let error = sqlx::query("DROP TABLE ejemplo.nota")
        .execute(unidad.conexion())
        .await
        .unwrap_err();
    let codigo = error
        .as_database_error()
        .and_then(|e| e.code())
        .map(|c| c.into_owned());
    assert_eq!(codigo.as_deref(), Some("42501"), "{error}");
    drop(unidad);
    base.eliminar().await;
}
