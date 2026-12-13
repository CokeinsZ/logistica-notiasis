//! Unidad de trabajo: la transacción que comparten los repositorios de un mismo caso de uso.
//!
//! Al abrirla fija el [`Alcance`] con `set_config(…, true)` (vale solo hasta el fin de la
//! transacción): la empresa y la persona, o el modo plataforma. Siempre fija los tres valores,
//! también vacíos, así una conexión reutilizada del pool nunca arrastra la empresa de la
//! petición anterior. Con eso, la seguridad por filas de PostgreSQL solo deja ver y escribir los
//! datos de esa empresa (`docs/diseno/base-de-datos.md`, §3.2).

use nucleo::Alcance;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

#[derive(Debug)]
pub struct UnidadDeTrabajo {
    transaccion: Transaction<'static, Postgres>,
    alcance: Alcance,
}

impl UnidadDeTrabajo {
    pub async fn iniciar(pool: &PgPool, alcance: Alcance) -> Result<Self, sqlx::Error> {
        Self::con(pool.begin().await?, alcance).await
    }

    /// Una transacción que ve todo como estaba al empezar (`REPEATABLE READ`), aunque dure: para leer de una vez
    /// todo lo de una empresa sin mezclar momentos (la exportación, EMP-19).
    pub async fn iniciar_instantanea(pool: &PgPool, alcance: Alcance) -> Result<Self, sqlx::Error> {
        Self::con(
            pool.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ").await?,
            alcance,
        )
        .await
    }

    async fn con(
        mut transaccion: Transaction<'static, Postgres>,
        alcance: Alcance,
    ) -> Result<Self, sqlx::Error> {
        let (empresa, usuario, plataforma) = match alcance {
            Alcance::Empresa { empresa, usuario } => (empresa.to_string(), usuario.to_string(), ""),
            Alcance::Sistema { empresa } => (empresa.to_string(), String::new(), ""),
            Alcance::Persona { usuario } => (String::new(), usuario.to_string(), ""),
            Alcance::Plataforma => (String::new(), String::new(), "on"),
            Alcance::Global => (String::new(), String::new(), ""),
        };
        sqlx::query(
            "SELECT set_config('notiasis.empresa_id', $1, true), set_config('notiasis.usuario_id', $2, true), \
             set_config('notiasis.plataforma', $3, true)",
        )
        .bind(empresa)
        .bind(usuario)
        .bind(plataforma)
        .execute(&mut *transaccion)
        .await?;
        Ok(Self { transaccion, alcance })
    }

    pub fn alcance(&self) -> Alcance {
        self.alcance
    }

    /// Conexión de la transacción, para ejecutar consultas dentro de ella.
    pub fn conexion(&mut self) -> &mut PgConnection {
        &mut self.transaccion
    }

    pub async fn confirmar(self) -> Result<(), sqlx::Error> {
        self.transaccion.commit().await
    }

    /// Revierte explícitamente (si la unidad se descarta sin confirmar, también se revierte).
    pub async fn revertir(self) -> Result<(), sqlx::Error> {
        self.transaccion.rollback().await
    }
}
