//! Raíz de composición de la plataforma. El mismo ejecutable cumple varios papeles en Docker Compose:
//!
//! - `notiasis api`: servidor HTTP.
//! - `notiasis worker`: cola de trabajos, mantenimiento y la sincronización con Dropi.
//! - `notiasis migrar`: aplica las migraciones de todos los módulos y termina.
//! - `notiasis salud`: verificación de salud para Docker (la imagen no necesita `curl`).
//! - `notiasis openapi`: imprime la especificación OpenAPI (de ella se generan los tipos del frontend).
//! - `notiasis crear-superadministrador <usuario> "<nombre>"` (IDN-09) y
//!   `notiasis crear-empresa "<empresa>" <usuario> ["<nombre>"]` (EMP-01): imprimen el enlace de activación.
//! - `notiasis enlace-acceso <usuario>`: imprime un enlace para que esa cuenta defina o restablezca su
//!   contraseña (el propietario, un superadministrador o quien trabaja con varias empresas).
//! - `notiasis importar-sheets --empresa <id> --archivo copia.xlsx [--config config.json] [--simulacro]` (OPS-01):
//!   pasa el Google Sheets del sistema anterior a una empresa e imprime el informe.
//! - `notiasis borrar-pedidos-viejos [--empresa <id>] [--simulacro]`: la retención de 3 meses (cada mes; guía en
//!   `docs/borrado-mensual.md`).
//! - `notiasis exportar-empresa --empresa <id> --archivo <ruta.zip>` (EMP-19): el ZIP con todos los datos de una
//!   empresa, para la que ya no puede entrar a descargarlo.
//! - `notiasis simulador-dropi`: el simulador de la API de Dropi, para desarrollo (DRO-12).
//! - `notiasis rotar-clave-dropi`: vuelve a cifrar los tokens de Dropi con la clave nueva (ADR 0009).

pub mod acceso;
pub mod borrado;
pub mod composicion;
mod consola;
pub mod enrutador;
pub mod exportacion;
pub mod importar_sheets;
pub mod migraciones;
pub mod openapi;
pub mod operacion;
pub mod reacciones;
mod salud;
mod senales;
pub mod web;
pub mod worker;

use std::net::SocketAddr;
use std::process::ExitCode;

use plataforma::configuracion::{ConfiguracionApi, leer_entorno};
use plataforma::{base_datos, telemetria};

/// Código de salida para un comando mal escrito (EX_USAGE).
pub(crate) const SALIDA_USO: u8 = 64;
/// Código de salida para una configuración inválida (EX_CONFIG).
pub(crate) const SALIDA_CONFIGURACION: u8 = 78;

const USO: &str = "Uso: notiasis <api | worker | migrar | salud | openapi | crear-superadministrador <usuario> \"<nombre>\" | \
                   crear-empresa \"<empresa>\" <usuario> [\"<nombre>\"] | enlace-acceso <usuario> | \
                   importar-sheets --empresa <id> --archivo <copia.xlsx> [--config <config.json>] [--simulacro] | \
                   borrar-pedidos-viejos [--empresa <id>] [--simulacro] | \
                   exportar-empresa --empresa <id> --archivo <ruta.zip> | simulador-dropi | rotar-clave-dropi>";

/// Punto de entrada del binario `notiasis`.
pub async fn principal() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    match argumentos.first().map(String::as_str) {
        Some("api") => api().await,
        Some("worker") => worker::ejecutar().await,
        Some("migrar") => migraciones::ejecutar().await,
        Some("salud") => salud::verificar_desde_entorno().await,
        Some("openapi") => openapi::imprimir(),
        Some("crear-superadministrador") => consola::crear_superadministrador(&argumentos[1..]).await,
        Some("crear-empresa") => consola::crear_empresa(&argumentos[1..]).await,
        Some("enlace-acceso") => consola::enlace_de_acceso(&argumentos[1..]).await,
        Some("importar-sheets") => importar_sheets::ejecutar(&argumentos[1..]).await,
        Some("borrar-pedidos-viejos") => borrado::ejecutar(&argumentos[1..]).await,
        Some("exportar-empresa") => exportacion::ejecutar(&argumentos[1..]).await,
        Some("simulador-dropi") => consola::simulador_dropi().await,
        Some("rotar-clave-dropi") => consola::rotar_clave_dropi().await,
        _ => {
            eprintln!("{USO}");
            ExitCode::from(SALIDA_USO)
        }
    }
}

async fn api() -> ExitCode {
    let configuracion = match ConfiguracionApi::desde(leer_entorno) {
        Ok(configuracion) => configuracion,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(SALIDA_CONFIGURACION);
        }
    };
    telemetria::iniciar(configuracion.comun.formato_logs);
    let pool = match base_datos::conectar(&configuracion.comun.base_datos).await {
        Ok(pool) => pool,
        Err(error) => {
            tracing::error!(error = %error, "no se pudo conectar con la base de datos");
            return ExitCode::FAILURE;
        }
    };
    let central = notificaciones::CentralDeEventos::iniciar(pool.clone());
    let composicion = match composicion::Composicion::nueva(pool.clone(), &configuracion, central) {
        Ok(composicion) => composicion,
        Err(error) => {
            eprintln!("NOTIASIS_CLAVE_CIFRADO no sirve: {error}");
            return ExitCode::from(SALIDA_CONFIGURACION);
        }
    };
    let enrutador = enrutador::construir(&composicion);
    let oyente = match tokio::net::TcpListener::bind(configuracion.direccion_http).await {
        Ok(oyente) => oyente,
        Err(error) => {
            tracing::error!(error = %error, direccion = %configuracion.direccion_http, "no se pudo abrir el puerto");
            return ExitCode::FAILURE;
        }
    };
    tracing::info!(direccion = %configuracion.direccion_http, entorno = ?configuracion.comun.entorno, "API lista");
    let resultado = axum::serve(
        oyente,
        enrutador.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(senales::terminar())
    .await;
    pool.close().await;
    match resultado {
        Ok(()) => {
            tracing::info!("API detenida");
            ExitCode::SUCCESS
        }
        Err(error) => {
            tracing::error!(error = %error, "la API se detuvo con un error");
            ExitCode::FAILURE
        }
    }
}
