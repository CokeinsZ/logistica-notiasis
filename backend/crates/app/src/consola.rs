//! Comandos de consola de operación: crear superadministradores (IDN-09) y empresas (EMP-01), y el
//! enlace de acceso de cualquier cuenta. Nunca piden contraseñas: imprimen un enlace (activación,
//! 72 h; restablecimiento, 1 h) para que la persona la defina. También el simulador de Dropi (solo
//! desarrollo) y la rotación de la clave de los tokens de Dropi.

use std::process::ExitCode;
use std::sync::Arc;

use crate::composicion::{cifrador, modulo_empresas};
use identidad::ModuloIdentidad;
use identidad::api::{EnlaceGenerado, Proposito};
use nucleo::RelojSistema;
use plataforma::configuracion::{
    ConfiguracionComun, ConfiguracionWorker, FormatoLogs, URL_PUBLICA_DE_DESARROLLO, leer_entorno,
};
use plataforma::{base_datos, telemetria};
use sqlx::PgPool;

use crate::{SALIDA_CONFIGURACION, SALIDA_USO};

pub(crate) async fn conectar() -> Result<PgPool, ExitCode> {
    let configuracion = ConfiguracionComun::desde(leer_entorno).map_err(|error| {
        eprintln!("{error}");
        ExitCode::from(SALIDA_CONFIGURACION)
    })?;
    telemetria::iniciar(configuracion.formato_logs);
    base_datos::conectar(&configuracion.base_datos)
        .await
        .map_err(|error| {
            eprintln!("No se pudo conectar con la base de datos: {error}");
            ExitCode::FAILURE
        })
}

/// Dirección del enlace: el código va después de `#` (no llega a los logs de ningún servidor).
fn direccion(enlace: &EnlaceGenerado) -> String {
    let base = leer_entorno("NOTIASIS_URL_PUBLICA").unwrap_or_else(|| URL_PUBLICA_DE_DESARROLLO.into());
    direccion_en(&base, &enlace.codigo)
}

fn direccion_en(base: &str, codigo: &str) -> String {
    format!("{}/acceso/enlace#{codigo}", base.trim_end_matches('/'))
}

pub(crate) fn imprimir(texto: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{texto}");
}

/// `notiasis crear-superadministrador <usuario> "<nombre>"`.
pub(crate) async fn crear_superadministrador(argumentos: &[String]) -> ExitCode {
    let [usuario, nombre] = argumentos else {
        eprintln!("Uso: notiasis crear-superadministrador <usuario> \"<nombre>\"");
        return ExitCode::from(SALIDA_USO);
    };
    let pool = match conectar().await {
        Ok(pool) => pool,
        Err(salida) => return salida,
    };
    let resultado = ModuloIdentidad::nuevo(pool.clone())
        .crear_superadministrador(usuario, nombre)
        .await;
    pool.close().await;
    match resultado {
        Ok(Some(enlace)) => {
            imprimir(&format!(
                "Superadministrador «{usuario}» creado. Para definir su contraseña (vale 72 h):\n{}",
                direccion(&enlace)
            ));
            ExitCode::SUCCESS
        }
        Ok(None) => {
            imprimir(&format!(
                "La cuenta «{usuario}» ya existía y ahora es superadministradora."
            ));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("No se pudo crear: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `notiasis crear-empresa "<empresa>" <usuario> ["<nombre>"]`: con nombre, crea la cuenta del propietario.
pub(crate) async fn crear_empresa(argumentos: &[String]) -> ExitCode {
    let (empresa, usuario, nombre) = match argumentos {
        [empresa, usuario] => (empresa, usuario, None),
        [empresa, usuario, nombre] => (empresa, usuario, Some(nombre.as_str())),
        _ => {
            eprintln!(
                "Uso: notiasis crear-empresa \"<empresa>\" <usuario-del-propietario> [\"<nombre del propietario>\"]"
            );
            return ExitCode::from(SALIDA_USO);
        }
    };
    let pool = match conectar().await {
        Ok(pool) => pool,
        Err(salida) => return salida,
    };
    let identidad = ModuloIdentidad::nuevo(pool.clone());
    let resultado = modulo_empresas(pool.clone(), &identidad)
        .crear_desde_consola(empresa, None, usuario, nombre)
        .await;
    pool.close().await;
    match resultado {
        Ok((id, enlace)) => {
            imprimir(&format!(
                "Empresa «{empresa}» creada (id {id}) con «{usuario}» como propietario."
            ));
            if let Some(enlace) = enlace {
                imprimir(&format!(
                    "Para que defina su contraseña (vale 72 h):\n{}",
                    direccion(&enlace)
                ));
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("No se pudo crear: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `notiasis enlace-acceso <usuario>`: para el propietario de una empresa, un superadministrador o
/// quien trabaja con varias empresas (desde la app, nadie les genera el enlace).
pub(crate) async fn enlace_de_acceso(argumentos: &[String]) -> ExitCode {
    let [usuario] = argumentos else {
        eprintln!("Uso: notiasis enlace-acceso <usuario>");
        return ExitCode::from(SALIDA_USO);
    };
    let pool = match conectar().await {
        Ok(pool) => pool,
        Err(salida) => return salida,
    };
    let resultado = ModuloIdentidad::nuevo(pool.clone())
        .enlace_de_acceso(usuario)
        .await;
    pool.close().await;
    match resultado {
        Ok(enlace) => {
            let vigencia = match enlace.proposito {
                Proposito::Activacion => "definir su contraseña (vale 72 h)",
                Proposito::Recuperacion => "restablecer su contraseña (vale 1 h)",
            };
            imprimir(&format!(
                "Enlace de «{usuario}» para {vigencia}:\n{}",
                direccion(&enlace)
            ));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("No se pudo generar: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Dónde escucha el simulador si no llega `NOTIASIS_SIMULADOR_DIRECCION`.
const DIRECCION_DEL_SIMULADOR: &str = "0.0.0.0:8090";

/// `notiasis simulador-dropi` (DRO-12): la API de Dropi simulada, para desarrollo (el worker la usa con
/// `NOTIASIS_DROPI_URL`). Se niega a correr en producción.
pub(crate) async fn simulador_dropi() -> ExitCode {
    if leer_entorno("NOTIASIS_ENTORNO").is_none_or(|e| e == "produccion") {
        eprintln!("El simulador de Dropi es solo para desarrollo y pruebas (NOTIASIS_ENTORNO=desarrollo).");
        return ExitCode::from(SALIDA_CONFIGURACION);
    }
    telemetria::iniciar(FormatoLogs::Texto);
    let direccion =
        leer_entorno("NOTIASIS_SIMULADOR_DIRECCION").unwrap_or_else(|| DIRECCION_DEL_SIMULADOR.into());
    let oyente = match tokio::net::TcpListener::bind(&direccion).await {
        Ok(oyente) => oyente,
        Err(error) => {
            eprintln!("No se pudo abrir {direccion}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let simulador = dropi::simulador::Simulador::nuevo(Arc::new(RelojSistema));
    tracing::info!(direccion = %direccion, "simulador de Dropi listo");
    match axum::serve(oyente, simulador.rutas())
        .with_graceful_shutdown(crate::senales::terminar())
        .await
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("El simulador se detuvo con un error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `notiasis rotar-clave-dropi` (ADR 0009): con la clave nueva en `NOTIASIS_CLAVE_CIFRADO` (y su
/// `NOTIASIS_CLAVE_CIFRADO_VERSION`) y la de antes en `NOTIASIS_CLAVE_CIFRADO_ANTERIOR`, vuelve a cifrar todos los tokens
/// con la nueva. Todo o nada. Después se quita la anterior. Ver docs/despliegue.md.
pub(crate) async fn rotar_clave_dropi() -> ExitCode {
    let configuracion = match ConfiguracionWorker::desde(leer_entorno) {
        Ok(configuracion) => configuracion,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(SALIDA_CONFIGURACION);
        }
    };
    if configuracion.dropi.clave_cifrado_anterior.is_none() {
        eprintln!(
            "Falta NOTIASIS_CLAVE_CIFRADO_ANTERIOR: la clave con la que están cifrados los tokens ahora."
        );
        return ExitCode::from(SALIDA_CONFIGURACION);
    }
    telemetria::iniciar(configuracion.comun.formato_logs);
    let cifrador = match cifrador(&configuracion.dropi) {
        Ok(cifrador) => cifrador,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(SALIDA_CONFIGURACION);
        }
    };
    let pool = match base_datos::conectar(&configuracion.comun.base_datos).await {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("No se pudo conectar con la base de datos: {error}");
            return ExitCode::FAILURE;
        }
    };
    let resultado = dropi::api::rotar_clave(&pool, &cifrador).await;
    pool.close().await;
    match resultado {
        Ok(rotados) => {
            imprimir(&format!(
                "Tokens cifrados de nuevo con la versión {}: {rotados}. Ya puedes quitar NOTIASIS_CLAVE_CIFRADO_ANTERIOR.",
                cifrador.version_actual()
            ));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("No se rotó ningún token: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_codigo_del_enlace_va_despues_de_la_almohadilla() {
        assert_eq!(
            direccion_en("https://logistica.ejemplo.co/", "abc"),
            "https://logistica.ejemplo.co/acceso/enlace#abc"
        );
    }
}
