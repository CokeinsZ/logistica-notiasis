//! `notiasis migrar`: reúne las migraciones de todos los módulos, las aplica en orden y otorga los
//! permisos del rol de la aplicación. Con `NOTIASIS_RESPALDO_PASSWORD`, prepara también el rol de los
//! respaldos (`notiasis_respaldo`, OPS-02). Corre con el rol dueño de la base.

use std::process::ExitCode;

use plataforma::base_datos::{self, MIGRACIONES_BASE, OrigenMigraciones};
use plataforma::configuracion::{ConfiguracionComun, leer_entorno};
use plataforma::telemetria;

use crate::SALIDA_CONFIGURACION;

/// Migraciones de todos los módulos. Un módulo nuevo agrega aquí su `MIGRACIONES` (el orden lo da la
/// versión de cada archivo).
pub fn origenes() -> [OrigenMigraciones; 16] {
    [
        OrigenMigraciones {
            modulo: "base",
            migraciones: &MIGRACIONES_BASE,
        },
        OrigenMigraciones {
            modulo: "envios",
            migraciones: &envios::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "productos",
            migraciones: &productos::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "identidad",
            migraciones: &identidad::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "empresas",
            migraciones: &empresas::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "auditoria",
            migraciones: &auditoria::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "configuracion",
            migraciones: &configuracion::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "trabajos",
            migraciones: &trabajos::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "notificaciones",
            migraciones: &notificaciones::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "clientes",
            migraciones: &clientes::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "pedidos",
            migraciones: &pedidos::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "dropi",
            migraciones: &dropi::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "archivos",
            migraciones: &archivos::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "gestion",
            migraciones: &gestion::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "cortes",
            migraciones: &cortes::MIGRACIONES,
        },
        OrigenMigraciones {
            modulo: "reportes",
            migraciones: &reportes::MIGRACIONES,
        },
    ]
}

pub(crate) async fn ejecutar() -> ExitCode {
    let configuracion = match ConfiguracionComun::desde(leer_entorno) {
        Ok(configuracion) => configuracion,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(SALIDA_CONFIGURACION);
        }
    };
    telemetria::iniciar(configuracion.formato_logs);
    let migrador = match base_datos::combinar_migraciones(&origenes()) {
        Ok(migrador) => migrador,
        Err(error) => {
            tracing::error!(error = %error, "migraciones inconsistentes");
            return ExitCode::FAILURE;
        }
    };
    let pool = match base_datos::conectar(&configuracion.base_datos).await {
        Ok(pool) => pool,
        Err(error) => {
            tracing::error!(error = %error, "no se pudo conectar con la base de datos");
            return ExitCode::FAILURE;
        }
    };
    let resultado = base_datos::aplicar_migraciones(&pool, &migrador).await;
    if let Err(error) = resultado {
        pool.close().await;
        tracing::error!(error = %error, "las migraciones fallaron");
        return ExitCode::FAILURE;
    }
    tracing::info!(total = migrador.iter().count(), "migraciones al día");
    let respaldo = match leer_entorno("NOTIASIS_RESPALDO_PASSWORD") {
        Some(contrasena) => base_datos::preparar_rol_respaldo(&pool, ROL_RESPALDO, &contrasena).await,
        None => {
            tracing::warn!("sin NOTIASIS_RESPALDO_PASSWORD: no se prepara el rol de los respaldos");
            Ok(())
        }
    };
    pool.close().await;
    match respaldo {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(error = %error, "no se pudo preparar el rol de los respaldos");
            ExitCode::FAILURE
        }
    }
}

/// El rol con el que el servicio `respaldo` saca los volcados (docker-compose.yml).
const ROL_RESPALDO: &str = "notiasis_respaldo";

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Ninguna versión se repite entre módulos y no se pierde ninguna migración al combinarlas.
    #[test]
    fn las_migraciones_de_los_modulos_no_chocan() {
        let origenes = origenes();
        let migrador = base_datos::combinar_migraciones(&origenes).unwrap();
        let por_modulo: usize = origenes.iter().map(|o| o.migraciones.iter().count()).sum();
        assert_eq!(migrador.iter().count(), por_modulo);
        assert!(origenes.iter().all(|o| o.migraciones.iter().count() > 0));
    }
}
