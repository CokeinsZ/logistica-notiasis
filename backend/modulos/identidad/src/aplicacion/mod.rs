//! Casos de uso de `identidad`. Dependen de puertos (traits), nunca de SQLx ni de Axum.

mod cuentas;
pub(crate) mod errores;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;
mod sesiones;

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use auditoria::api::Auditar;
use nucleo::{IdUsuario, Reloj, Transacciones};

pub use self::errores::ErrorIdentidad;
use self::puertos::{IntentosPorIp, RepositorioCuentas, RepositorioEnlaces, RepositorioSesiones};

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) cuentas: Arc<dyn RepositorioCuentas<C>>,
    pub(crate) sesiones: Arc<dyn RepositorioSesiones<C>>,
    pub(crate) enlaces: Arc<dyn RepositorioEnlaces<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) reloj: Arc<dyn Reloj>,
    pub(crate) intentos_ip: Arc<dyn IntentosPorIp>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

/// Datos para iniciar sesión.
#[derive(Clone)]
pub(crate) struct Credenciales {
    pub(crate) usuario: String,
    pub(crate) contrasena: String,
    pub(crate) recordarme: bool,
    pub(crate) ip: IpAddr,
    pub(crate) agente_usuario: Option<String>,
}

impl fmt::Debug for Credenciales {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credenciales")
            .field("usuario", &self.usuario)
            .field("recordarme", &self.recordarme)
            .finish_non_exhaustive()
    }
}

/// Resumen de la cuenta con sesión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuentaResumen {
    pub id: IdUsuario,
    pub usuario: String,
    pub nombre: String,
    pub es_superadministrador: bool,
}

/// Sesión recién abierta: el token va a la cookie y nunca a otro lado.
pub(crate) struct SesionIniciada {
    pub(crate) token: String,
    pub(crate) cuenta: CuentaResumen,
    /// Segundos de vida de la cookie («Recordarme»); `None`: cookie de sesión del navegador.
    pub(crate) max_edad: Option<u64>,
}

impl fmt::Debug for SesionIniciada {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SesionIniciada")
            .field("cuenta", &self.cuenta)
            .finish_non_exhaustive()
    }
}
