//! El trabajo del worker que revisa la operación cada 10 minutos y avisa a los superadministradores los problemas
//! graves. Un problema se avisa una vez al día mientras dure: la clave del aviso lleva el problema y el día.

use std::sync::Arc;

use async_trait::async_trait;
use identidad::ModuloIdentidad;
use jiff::Timestamp;
use notificaciones::api::{AvisoNuevo, Avisos, AvisosPg, TipoAviso};
use nucleo::{Alcance, ErrorPersistencia, Reloj};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use sqlx::PgPool;
use trabajos::api::NuevoTrabajo;
use trabajos::{Cola, Manejador, TrabajoTomado};

use super::{Operacion, Problema, zona};

/// Tipo del trabajo.
pub const REVISAR_OPERACION: &str = "operacion.revisar";
/// Cada cuántos minutos se revisa.
const CADA_MINUTOS: i64 = 10;
/// Dónde ver los detalles.
const ENLACE: &str = "/app/plataforma?seccion=operacion";
/// Los límites de `notificaciones.aviso`.
const TITULO_MAXIMO: usize = 120;
const DETALLE_MAXIMO: usize = 1000;

#[derive(Debug)]
pub struct RevisarOperacion {
    pub operacion: Operacion,
    pub reloj: Arc<dyn Reloj>,
}

#[async_trait]
impl Manejador for RevisarOperacion {
    fn tipo(&self) -> &'static str {
        REVISAR_OPERACION
    }

    async fn ejecutar(&self, _: &TrabajoTomado) -> Result<(), String> {
        let ahora = self.reloj.ahora();
        let panorama = self.operacion.completa(ahora).await.map_err(|e| e.to_string())?;
        let graves: Vec<Problema> = panorama.problemas().into_iter().filter(|p| p.grave).collect();
        if graves.is_empty() {
            return Ok(());
        }
        let claves: Vec<&str> = graves.iter().map(|p| p.clave.as_str()).collect();
        tracing::warn!(problemas = ?claves, "problemas de operación");
        avisar(&self.operacion.pool, &graves, ahora)
            .await
            .map_err(|e| e.to_string())
    }
}

/// Avisa los problemas a todos los superadministradores (avisos de plataforma, sin empresa).
pub async fn avisar(
    pool: &PgPool,
    problemas: &[Problema],
    ahora: Timestamp,
) -> Result<(), ErrorPersistencia> {
    let mut c = UnidadDeTrabajo::iniciar(pool, Alcance::Plataforma)
        .await
        .map_err(a_error_persistencia)?;
    let destinatarios = ModuloIdentidad::nuevo(pool.clone())
        .cuentas()
        .superadministradores(&mut c)
        .await?;
    let dia = zona().to_datetime(ahora).date();
    if !destinatarios.is_empty() {
        for p in problemas {
            let aviso = AvisoNuevo {
                empresa: None,
                destinatarios: destinatarios.clone(),
                tipo: TipoAviso::General,
                titulo: recortar(&p.titulo, TITULO_MAXIMO),
                detalle: p.detalle.as_deref().map(|d| recortar(d, DETALLE_MAXIMO)),
                enlace: Some(ENLACE.into()),
                clave: Some(format!("operacion:{}:{dia}", p.clave)),
            };
            AvisosPg.avisar(&mut c, aviso).await?;
        }
    }
    c.confirmar().await.map_err(a_error_persistencia)
}

/// A lo sumo `maximo` caracteres (con «…» si se cortó).
fn recortar(texto: &str, maximo: usize) -> String {
    if texto.chars().count() <= maximo {
        return texto.to_owned();
    }
    let mut corto: String = texto.chars().take(maximo - 1).collect();
    corto.push('…');
    corto
}

/// Encola la revisión de cada bloque de 10 minutos (idempotente).
pub async fn planificar(cola: &Cola, ahora: Timestamp) -> Result<(), ErrorPersistencia> {
    let bloque = ahora.as_second() / (CADA_MINUTOS * 60);
    let mut trabajo = NuevoTrabajo::nuevo(REVISAR_OPERACION, serde_json::json!({}));
    trabajo.clave_unica = Some(format!("{REVISAR_OPERACION}:{bloque}"));
    trabajo.prioridad = 150;
    cola.encolar(trabajo).await?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_textos_largos_se_recortan_por_caracteres() {
        assert_eq!(recortar("corto", 120), "corto");
        let largo = "ñ".repeat(130);
        let recortado = recortar(&largo, 120);
        assert_eq!(recortado.chars().count(), 120);
        assert!(recortado.ends_with('…'));
    }
}
