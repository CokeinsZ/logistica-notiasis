//! Fachada del módulo para la raíz de composición (`app`): armar la sincronización del worker, su
//! mantenimiento, la rotación de la clave de los tokens y lo que `dropi` necesita de `empresas`.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::Date;
use nucleo::{Alcance, ErrorPersistencia, IdEmpresa, IdUsuario, Reloj};
use pedidos::api::AlCambiarEstado;
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use sqlx::PgPool;
use trabajos::Manejador;

pub use crate::infraestructura::cifrado::{Cifrador, ErrorCifrado};
pub use crate::infraestructura::cliente::{ClienteDropi, Reintentos};
pub use crate::infraestructura::limitador::{Limitador, Topes};
use crate::infraestructura::manejadores::{Probar, Sincronizar};
use crate::infraestructura::planificador::Planificador;
use crate::infraestructura::postgres;
pub use crate::infraestructura::sincronizador::Presupuesto;
use crate::infraestructura::sincronizador::Sincronizador;

/// Lo que `dropi` necesita saber de las empresas (lo implementa `app` con `empresas`: este módulo no lee sus
/// tablas).
#[async_trait]
pub trait DirectorioDeEmpresas: Send + Sync + fmt::Debug {
    /// Los administradores activos de la empresa: a quiénes avisar de una pausa o un token rechazado.
    async fn administradores(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<IdUsuario>, ErrorPersistencia>;

    /// Las empresas activas: las cuentas de las demás no se sincronizan (alcance `Plataforma`).
    async fn activas(&self, c: &mut UnidadDeTrabajo) -> Result<Vec<IdEmpresa>, ErrorPersistencia>;
}

/// Las piezas de la sincronización del worker.
#[derive(Debug)]
pub struct PiezasDeSincronizacion {
    pub pool: PgPool,
    pub cliente: ClienteDropi,
    /// Compartido por todos los carriles del worker.
    pub limitador: Arc<Limitador>,
    pub cifrador: Arc<Cifrador>,
    pub empresas: Arc<dyn DirectorioDeEmpresas>,
    /// Quién se entera de los pedidos que salen de pendiente (`gestion`, para atribuirlos).
    pub al_cambiar: Arc<dyn AlCambiarEstado>,
    pub reloj: Arc<dyn Reloj>,
    pub presupuesto: Presupuesto,
}

/// La sincronización con Dropi del worker: los manejadores de sus trabajos y el planificador.
#[derive(Debug, Clone)]
pub struct SincronizacionDropi {
    sincronizador: Arc<Sincronizador>,
    planificador: Arc<Planificador>,
}

impl SincronizacionDropi {
    pub fn nueva(p: PiezasDeSincronizacion) -> Self {
        let planificador = Planificador {
            pool: p.pool.clone(),
            empresas: p.empresas.clone(),
            reloj: p.reloj.clone(),
        };
        let sincronizador = Sincronizador {
            pool: p.pool,
            cliente: p.cliente,
            limitador: p.limitador,
            cifrador: p.cifrador,
            empresas: p.empresas,
            al_cambiar: p.al_cambiar,
            reloj: p.reloj,
            presupuesto: p.presupuesto,
        };
        Self {
            sincronizador: Arc::new(sincronizador),
            planificador: Arc::new(planificador),
        }
    }

    /// Los manejadores de `dropi.sincronizar` y `dropi.probar_cuenta` para la cola.
    pub fn manejadores(&self) -> [Arc<dyn Manejador>; 2] {
        [
            Arc::new(Sincronizar(self.sincronizador.clone())),
            Arc::new(Probar(self.sincronizador.clone())),
        ]
    }

    /// Encola la vuelta de cada cuenta a la que le toca algo. Devuelve cuántas encoló.
    pub async fn planificar(&self) -> Result<u32, ErrorPersistencia> {
        self.planificador.planificar().await
    }
}

async fn plataforma(pool: &PgPool) -> Result<UnidadDeTrabajo, ErrorPersistencia> {
    UnidadDeTrabajo::iniciar(pool, Alcance::Plataforma)
        .await
        .map_err(a_error_persistencia)
}

/// Mantenimiento (OPS-04): borra las ejecuciones de más de 30 días y los refrescos que nadie atendió.
pub async fn mantenimiento(pool: &PgPool) -> Result<u64, ErrorPersistencia> {
    let mut c = plataforma(pool).await?;
    let borrados = postgres::limpiar(&mut c).await?;
    c.confirmar().await.map_err(a_error_persistencia)?;
    Ok(borrados)
}

/// La moneda (ISO 4217) de cada país donde opera Dropi, por su código (ADR 0014).
pub async fn monedas(c: &mut UnidadDeTrabajo) -> Result<HashMap<String, String>, ErrorPersistencia> {
    postgres::monedas(c).await
}

/// LOG-05 · Desde qué día están todos los pedidos de cada cuenta de la empresa, por su fuente de `pedidos`: el día en que
/// se conectó o, si se trajo su historial, hasta donde va (DRO-05).
pub async fn completas_desde(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<HashMap<i64, Date>, ErrorPersistencia> {
    postgres::completas_desde(c, empresa).await
}

/// Una cuenta de Dropi para el panel de operación (OPS-03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoDeCuenta {
    pub empresa: IdEmpresa,
    pub id: i64,
    pub nombre: String,
    /// La empresa la tiene encendida.
    pub activa: bool,
    pub token_rechazado_en: Option<Timestamp>,
    /// En pausa por fallas seguidas (DRO-11).
    pub pausada_hasta: Option<Timestamp>,
    pub fallos_seguidos: i16,
    pub ultimo_error: Option<String>,
    /// La última vuelta que terminó bien (o en parte).
    pub ultima_vuelta: Option<Timestamp>,
    pub historial_completo: bool,
    pub creada_en: Timestamp,
}

/// Las cuentas de Dropi de todas las empresas (OPS-03).
pub async fn estado_de_las_cuentas(pool: &PgPool) -> Result<Vec<EstadoDeCuenta>, ErrorPersistencia> {
    let mut c = plataforma(pool).await?;
    let cuentas = postgres::estado_de_las_cuentas(&mut c).await?;
    c.confirmar().await.map_err(a_error_persistencia)?;
    Ok(cuentas)
}

/// Por qué no se pudo rotar la clave de los tokens.
#[derive(Debug, thiserror::Error)]
pub enum ErrorDeRotacion {
    #[error("el token de la cuenta {cuenta} no se pudo descifrar: {error}")]
    Cifrado { cuenta: i64, error: ErrorCifrado },
    #[error(transparent)]
    Persistencia(#[from] ErrorPersistencia),
}

/// ADR 0009 · Vuelve a cifrar con la clave actual los tokens cifrados con la anterior (`notiasis rotar-clave-dropi`).
/// Todo en una transacción: o quedan todos con la nueva, o ninguno. Devuelve cuántos rotó.
pub async fn rotar_clave(pool: &PgPool, cifrador: &Cifrador) -> Result<u32, ErrorDeRotacion> {
    let mut c = plataforma(pool).await?;
    let version = cifrador.version_actual();
    let mut rotados = 0;
    for (cuenta, empresa, cifrado, anterior) in postgres::tokens_por_rotar(&mut c, version).await? {
        let empresa = IdEmpresa::nuevo(empresa);
        let token = cifrador
            .descifrar(&cifrado, anterior, empresa, cuenta)
            .map_err(|error| ErrorDeRotacion::Cifrado { cuenta, error })?;
        let nuevo = cifrador
            .cifrar(&token, empresa, cuenta)
            .map_err(|error| ErrorDeRotacion::Cifrado { cuenta, error })?;
        postgres::guardar_token_rotado(&mut c, cuenta, &nuevo, version).await?;
        rotados += 1;
    }
    c.confirmar().await.map_err(a_error_persistencia)?;
    Ok(rotados)
}

/// EMP-19 · Lo de este módulo para la exportación de la empresa: un CSV por tabla, sin secretos. En la
/// transacción de quien exporta.
pub async fn exportar(
    c: &mut plataforma::base_datos::UnidadDeTrabajo,
    empresa: nucleo::IdEmpresa,
) -> Result<Vec<plataforma::exportacion::ArchivoExportado>, nucleo::ErrorPersistencia> {
    plataforma::exportacion::tablas(
        c,
        empresa,
        &[(
            "dropi/cuentas.csv",
            "dropi.cuenta",
            &["token_cifrado", "token_clave_version"],
        )],
    )
    .await
}
