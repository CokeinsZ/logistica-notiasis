//! Worker: consume la cola de trabajos (`trabajos`) en varios carriles a la vez, programa el mantenimiento
//! cada hora (OPS-04), los avisos de gestión cada 5 minutos (GES-09, GES-12), la revisión de los cortes
//! programados cada minuto (COR-01), la revisión de la operación cada 10 minutos (OPS-03), el conteo de los usos de
//! las oficinas y sus propuestas cada hora (ENV-09) y planifica la sincronización con Dropi cada 30 segundos
//! (ADR 0006).
//!
//! El límite de peticiones a Dropi vive en su memoria: corre **una sola réplica** del worker.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use dropi::api::{
    ClienteDropi, Limitador, PiezasDeSincronizacion, Presupuesto, Reintentos, SincronizacionDropi, Topes,
};
use identidad::ModuloIdentidad;
use jiff::Timestamp;
use notificaciones::ModuloNotificaciones;
use nucleo::{Alcance, ErrorPersistencia, IdEmpresa, Reloj, RelojSistema};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use plataforma::configuracion::{ConfiguracionWorker, leer_entorno};
use plataforma::{base_datos, telemetria};
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::time::MissedTickBehavior;
use trabajos::api::NuevoTrabajo;
use trabajos::{Cola, Manejador, TrabajoTomado};

use crate::operacion::Operacion;
use crate::operacion::alertas::{self, RevisarOperacion};
use crate::reacciones::{AlCambiarEstadoApp, DireccionesDePedidosApp, DirectorioDeEmpresasApp, EquipoApp};
use crate::{SALIDA_CONFIGURACION, composicion, senales};

/// Tipo del trabajo de mantenimiento.
pub const MANTENIMIENTO: &str = "mantenimiento.limpiar";
/// Tipo del trabajo que avisa las marcas sin reflejar y los programados del día.
pub const AVISOS_DE_GESTION: &str = "gestion.avisos";
/// Tipo del trabajo que toma los cortes programados.
pub const CORTES_PROGRAMADOS: &str = "cortes.programados";
/// Tipo del trabajo que cuenta los usos de las oficinas y renueva sus propuestas.
pub const REVISAR_OFICINAS: &str = "envios.revisar_oficinas";
/// Cada cuántos minutos se revisan los avisos de gestión.
const AVISOS_DE_GESTION_CADA: i64 = 5;
/// Cada cuánto se revisa qué cuentas de Dropi tienen algo que hacer.
const PLANIFICAR_DROPI_CADA: Duration = Duration::from_secs(30);
/// Cada cuánto mira la cola un carril sin trabajo.
const ESPERA_DE_UN_CARRIL: Duration = Duration::from_secs(2);

/// OPS-04 · Borra sesiones, enlaces, trabajos, avisos y ejecuciones de Dropi viejos. Cada módulo limpia lo
/// suyo.
#[derive(Debug)]
pub struct Mantenimiento {
    pub pool: PgPool,
    pub cola: Cola,
}

#[async_trait]
impl Manejador for Mantenimiento {
    fn tipo(&self) -> &'static str {
        MANTENIMIENTO
    }

    async fn ejecutar(&self, _: &TrabajoTomado) -> Result<(), String> {
        let sesiones = ModuloIdentidad::mantenimiento(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
        let avisos = ModuloNotificaciones::mantenimiento(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
        let trabajos = self.cola.limpiar().await.map_err(|e| e.to_string())?;
        let dropi = dropi::api::mantenimiento(&self.pool)
            .await
            .map_err(|e| e.to_string())?;
        tracing::info!(
            sesiones_y_enlaces = sesiones,
            avisos,
            trabajos,
            dropi,
            "mantenimiento hecho"
        );
        Ok(())
    }
}

/// Encola el mantenimiento de la hora en curso (idempotente: una vez por hora).
pub async fn planificar(cola: &Cola, ahora: Timestamp) -> Result<(), nucleo::ErrorPersistencia> {
    let hora = ahora.strftime("%Y-%m-%dT%H").to_string();
    let mut trabajo = NuevoTrabajo::nuevo(MANTENIMIENTO, serde_json::json!({}));
    trabajo.clave_unica = Some(format!("{MANTENIMIENTO}:{hora}"));
    trabajo.prioridad = 200;
    cola.encolar(trabajo).await?;
    Ok(())
}

/// GES-09 y GES-12 · Empresa por empresa (las activas), avisa a cada quien sus marcas que Dropi no refleja y sus
/// programados de hoy. Cada aviso sale una sola vez (su clave). Una empresa que falla no frena a las demás.
#[derive(Debug)]
pub struct AvisosDeGestion {
    pub pool: PgPool,
    pub reloj: Arc<dyn Reloj>,
}

/// Las empresas activas (con el alcance de la plataforma).
async fn empresas_activas(pool: &PgPool) -> Result<Vec<IdEmpresa>, ErrorPersistencia> {
    let mut c = UnidadDeTrabajo::iniciar(pool, Alcance::Plataforma)
        .await
        .map_err(a_error_persistencia)?;
    let activas = empresas::api::activas(&mut c).await?;
    c.confirmar().await.map_err(a_error_persistencia)?;
    Ok(activas)
}

impl AvisosDeGestion {
    async fn avisar_en(&self, empresa: IdEmpresa, ahora: Timestamp) -> Result<u32, ErrorPersistencia> {
        let mut c = UnidadDeTrabajo::iniciar(&self.pool, Alcance::Sistema { empresa })
            .await
            .map_err(a_error_persistencia)?;
        let personas = gestion::api::avisar(&mut c, empresa, ahora).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(personas)
    }
}

#[async_trait]
impl Manejador for AvisosDeGestion {
    fn tipo(&self) -> &'static str {
        AVISOS_DE_GESTION
    }

    async fn ejecutar(&self, _: &TrabajoTomado) -> Result<(), String> {
        let ahora = self.reloj.ahora();
        let mut personas = 0;
        for empresa in empresas_activas(&self.pool).await.map_err(|e| e.to_string())? {
            match self.avisar_en(empresa, ahora).await {
                Ok(n) => personas += n,
                Err(error) => {
                    tracing::warn!(empresa = %empresa, error = %error, "no se pudieron revisar los avisos de gestión")
                }
            }
        }
        if personas > 0 {
            tracing::debug!(personas, "avisos de gestión revisados");
        }
        Ok(())
    }
}

/// Encola la revisión de los avisos de gestión de cada bloque de 5 minutos (idempotente).
pub async fn planificar_avisos(cola: &Cola, ahora: Timestamp) -> Result<(), nucleo::ErrorPersistencia> {
    let bloque = ahora.as_second() / (AVISOS_DE_GESTION_CADA * 60);
    let mut trabajo = NuevoTrabajo::nuevo(AVISOS_DE_GESTION, serde_json::json!({}));
    trabajo.clave_unica = Some(format!("{AVISOS_DE_GESTION}:{bloque}"));
    trabajo.prioridad = 150;
    cola.encolar(trabajo).await?;
    Ok(())
}

/// COR-01 · Empresa por empresa (las activas), toma los cortes programados que tocan: por tipo, la última hora
/// que ya pasó en su zona, si no se ha tomado. Una empresa que falla no frena a las demás.
#[derive(Debug)]
pub struct CortesProgramados {
    pub pool: PgPool,
    pub reloj: Arc<dyn Reloj>,
}

impl CortesProgramados {
    async fn tomar_en(&self, empresa: IdEmpresa, ahora: Timestamp) -> Result<u32, ErrorPersistencia> {
        let mut c = UnidadDeTrabajo::iniciar(&self.pool, Alcance::Sistema { empresa })
            .await
            .map_err(a_error_persistencia)?;
        let tomados = cortes::api::tomar_programados(&mut c, empresa, ahora, &EquipoApp).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(tomados)
    }
}

#[async_trait]
impl Manejador for CortesProgramados {
    fn tipo(&self) -> &'static str {
        CORTES_PROGRAMADOS
    }

    async fn ejecutar(&self, _: &TrabajoTomado) -> Result<(), String> {
        let ahora = self.reloj.ahora();
        for empresa in empresas_activas(&self.pool).await.map_err(|e| e.to_string())? {
            match self.tomar_en(empresa, ahora).await {
                Ok(0) => {}
                Ok(cortes) => tracing::info!(empresa = %empresa, cortes, "cortes programados tomados"),
                Err(error) => {
                    tracing::warn!(empresa = %empresa, error = %error, "no se pudieron tomar los cortes programados")
                }
            }
        }
        Ok(())
    }
}

/// ENV-09 · Empresa por empresa (las activas), cuenta los usos de las oficinas y renueva sus propuestas con las
/// direcciones de los pedidos guardados. Una empresa que falla no frena a las demás.
#[derive(Debug)]
pub struct RevisarOficinas {
    pub pool: PgPool,
}

impl RevisarOficinas {
    /// La revisión de una empresa, en su propia transacción.
    pub async fn revisar_en(
        &self,
        empresa: IdEmpresa,
    ) -> Result<envios::api::RevisionDeOficinas, ErrorPersistencia> {
        let mut c = UnidadDeTrabajo::iniciar(&self.pool, Alcance::Sistema { empresa })
            .await
            .map_err(a_error_persistencia)?;
        let revision = envios::api::revisar_oficinas(&mut c, empresa, &DireccionesDePedidosApp).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(revision)
    }
}

#[async_trait]
impl Manejador for RevisarOficinas {
    fn tipo(&self) -> &'static str {
        REVISAR_OFICINAS
    }

    async fn ejecutar(&self, _: &TrabajoTomado) -> Result<(), String> {
        for empresa in empresas_activas(&self.pool).await.map_err(|e| e.to_string())? {
            match self.revisar_en(empresa).await {
                Ok(r) if r.hubo_cambios => tracing::info!(
                    empresa = %empresa,
                    pedidos = r.pedidos,
                    en_la_lista = r.en_la_lista,
                    propuestas = r.propuestas,
                    "usos de las oficinas y propuestas al día"
                ),
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(empresa = %empresa, error = %error, "no se pudieron revisar las oficinas")
                }
            }
        }
        Ok(())
    }
}

/// Encola la revisión de las oficinas de la hora en curso (idempotente: una vez por hora), a la media hora (lejos
/// del mantenimiento y de los cortes en punto).
pub async fn planificar_oficinas(cola: &Cola, ahora: Timestamp) -> Result<(), nucleo::ErrorPersistencia> {
    let hora = ahora.as_second().saturating_sub(30 * 60) / 3600;
    let mut trabajo = NuevoTrabajo::nuevo(REVISAR_OFICINAS, serde_json::json!({}));
    trabajo.clave_unica = Some(format!("{REVISAR_OFICINAS}:{hora}"));
    trabajo.prioridad = 200;
    cola.encolar(trabajo).await?;
    Ok(())
}

/// Encola la revisión de los cortes programados de cada minuto (idempotente). Sale antes que la sincronización
/// con Dropi: un corte se toma a su hora.
pub async fn planificar_cortes(cola: &Cola, ahora: Timestamp) -> Result<(), nucleo::ErrorPersistencia> {
    let minuto = ahora.as_second() / 60;
    let mut trabajo = NuevoTrabajo::nuevo(CORTES_PROGRAMADOS, serde_json::json!({}));
    trabajo.clave_unica = Some(format!("{CORTES_PROGRAMADOS}:{minuto}"));
    trabajo.prioridad = 50;
    cola.encolar(trabajo).await?;
    Ok(())
}

pub(crate) async fn ejecutar() -> ExitCode {
    let configuracion = match ConfiguracionWorker::desde(leer_entorno) {
        Ok(configuracion) => configuracion,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(SALIDA_CONFIGURACION);
        }
    };
    telemetria::iniciar(configuracion.comun.formato_logs);
    let cifrador = match composicion::cifrador(&configuracion.dropi) {
        Ok(cifrador) => cifrador,
        Err(error) => {
            eprintln!("NOTIASIS_CLAVE_CIFRADO no sirve: {error}");
            return ExitCode::from(SALIDA_CONFIGURACION);
        }
    };
    let cliente = match ClienteDropi::nuevo(configuracion.dropi.url.clone(), Reintentos::default()) {
        Ok(cliente) => cliente,
        Err(error) => {
            tracing::error!(error = %error, "no se pudo crear el cliente de Dropi");
            return ExitCode::FAILURE;
        }
    };
    let pool = match base_datos::conectar(&configuracion.comun.base_datos).await {
        Ok(pool) => pool,
        Err(error) => {
            tracing::error!(error = %error, "no se pudo conectar con la base de datos");
            return ExitCode::FAILURE;
        }
    };
    let reloj: Arc<dyn Reloj> = Arc::new(RelojSistema);
    let dropi = SincronizacionDropi::nueva(PiezasDeSincronizacion {
        pool: pool.clone(),
        cliente,
        limitador: Arc::new(Limitador::nuevo(Topes::de_produccion(
            configuracion.dropi.peticiones_por_minuto,
        ))),
        cifrador,
        empresas: Arc::new(DirectorioDeEmpresasApp),
        al_cambiar: Arc::new(AlCambiarEstadoApp),
        reloj: reloj.clone(),
        presupuesto: Presupuesto::default(),
    });
    let nombre = std::env::var("HOSTNAME").unwrap_or_else(|_| "worker".into());
    let base = Cola::nueva(pool.clone(), nombre);
    let cola = dropi.manejadores().into_iter().fold(
        base.clone()
            .con(Arc::new(Mantenimiento {
                pool: pool.clone(),
                cola: base,
            }))
            .con(Arc::new(AvisosDeGestion {
                pool: pool.clone(),
                reloj: reloj.clone(),
            }))
            .con(Arc::new(CortesProgramados {
                pool: pool.clone(),
                reloj: reloj.clone(),
            }))
            .con(Arc::new(RevisarOficinas { pool: pool.clone() }))
            .con(Arc::new(RevisarOperacion {
                operacion: Operacion {
                    pool: pool.clone(),
                    estado_respaldos: configuracion.comun.estado_respaldos.clone(),
                },
                reloj: reloj.clone(),
            })),
        Cola::con,
    );
    match cola.devolver_los_propios().await {
        Ok(0) => {}
        Ok(n) => tracing::info!(
            trabajos = n,
            "trabajos que quedaron en proceso, de vuelta a la cola"
        ),
        Err(error) => tracing::warn!(error = %error, "no se pudieron devolver los trabajos en proceso"),
    }
    tracing::info!(carriles = configuracion.carriles, "worker listo");

    // La señal de apagado se revisa también entre un trabajo y otro: si la cola está llena, cada carril
    // termina el trabajo en curso y se detiene (Docker lo mataría a los 10 s).
    let (avisar_apagado, apagado) = watch::channel(false);
    tokio::spawn(async move {
        senales::terminar().await;
        let _ = avisar_apagado.send(true);
    });
    let mut carriles = tokio::task::JoinSet::new();
    for _ in 0..configuracion.carriles {
        carriles.spawn(carril(cola.clone(), apagado.clone()));
    }
    let mut esperar_apagado = apagado.clone();
    let mut minuto = tokio::time::interval(Duration::from_secs(60));
    // Si una vuelta tarda, las perdidas no se recuperan de golpe.
    minuto.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut medio_minuto = tokio::time::interval(PLANIFICAR_DROPI_CADA);
    medio_minuto.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = esperar_apagado.changed() => break,
            _ = minuto.tick() => tareas_de_cada_minuto(&cola, reloj.ahora()).await,
            _ = medio_minuto.tick() => planificar_dropi(&dropi).await,
        }
    }
    while carriles.join_next().await.is_some() {}
    pool.close().await;
    tracing::info!("worker detenido");
    ExitCode::SUCCESS
}

async fn tareas_de_cada_minuto(cola: &Cola, ahora: Timestamp) {
    if let Err(error) = planificar(cola, ahora).await {
        tracing::warn!(error = %error, "no se pudo planificar el mantenimiento");
    }
    if let Err(error) = planificar_avisos(cola, ahora).await {
        tracing::warn!(error = %error, "no se pudieron planificar los avisos de gestión");
    }
    if let Err(error) = planificar_cortes(cola, ahora).await {
        tracing::warn!(error = %error, "no se pudieron planificar los cortes");
    }
    if let Err(error) = alertas::planificar(cola, ahora).await {
        tracing::warn!(error = %error, "no se pudo planificar la revisión de la operación");
    }
    if let Err(error) = planificar_oficinas(cola, ahora).await {
        tracing::warn!(error = %error, "no se pudo planificar la revisión de las oficinas");
    }
    match cola.rescatar_abandonados().await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(trabajos = n, "trabajos abandonados devueltos a la cola"),
        Err(error) => tracing::warn!(error = %error, "no se pudieron rescatar los trabajos abandonados"),
    }
}

async fn planificar_dropi(dropi: &SincronizacionDropi) {
    match dropi.planificar().await {
        Ok(0) => {}
        Ok(n) => tracing::debug!(cuentas = n, "vueltas de Dropi encoladas"),
        Err(error) => tracing::warn!(error = %error, "no se pudo planificar la sincronización con Dropi"),
    }
}

/// Un carril: atiende la cola hasta que se vacía, espera un poco y vuelve. Varios carriles atienden
/// trabajos a la vez (p. ej. la sincronización de varias cuentas); el limitador de Dropi los turna.
async fn carril(cola: Cola, mut apagado: watch::Receiver<bool>) {
    while !*apagado.borrow() {
        atender_la_cola(&cola, &apagado).await;
        tokio::select! {
            _ = apagado.changed() => break,
            () = tokio::time::sleep(ESPERA_DE_UN_CARRIL) => {}
        }
    }
}

/// Atiende todo lo que esté listo antes de volver a esperar (o hasta que pidan apagar).
async fn atender_la_cola(cola: &Cola, apagado: &watch::Receiver<bool>) {
    while !*apagado.borrow() {
        match cola.procesar_uno().await {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                tracing::warn!(error = %error, "la cola no responde");
                break;
            }
        }
    }
}
