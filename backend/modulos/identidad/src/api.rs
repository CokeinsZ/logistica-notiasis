//! Fachada del módulo para los demás: crear cuentas y enlaces dentro de su transacción (la usa
//! `empresas` al invitar, al unir a alguien o al registrar una empresa) y resolver sesiones (la usa
//! `app` en cada petición).

use std::fmt;
use std::sync::Mutex;

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdUsuario};

pub use crate::aplicacion::ErrorIdentidad;
pub use crate::aplicacion::puertos::Proposito;

/// Datos para crear una cuenta. Sin contraseña, la cuenta espera su enlace de activación.
#[derive(Clone)]
pub struct DatosCuentaNueva {
    pub usuario: String,
    pub nombre: String,
    pub contrasena: Option<String>,
}

impl fmt::Debug for DatosCuentaNueva {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatosCuentaNueva")
            .field("usuario", &self.usuario)
            .field("nombre", &self.nombre)
            .finish_non_exhaustive()
    }
}

/// Datos públicos de una cuenta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuentaPublica {
    pub id: IdUsuario,
    pub usuario: String,
    pub nombre: String,
    pub activa: bool,
    pub tiene_contrasena: bool,
    pub es_superadministrador: bool,
}

/// Un enlace de activación o restablecimiento recién creado. El código solo se muestra una vez.
#[derive(Clone)]
pub struct EnlaceGenerado {
    pub codigo: String,
    pub proposito: Proposito,
    pub expira_en: Timestamp,
}

impl fmt::Debug for EnlaceGenerado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnlaceGenerado")
            .field("proposito", &self.proposito)
            .field("expira_en", &self.expira_en)
            .finish_non_exhaustive()
    }
}

/// Cuentas para otros módulos, dentro de su transacción.
#[async_trait]
pub trait Cuentas<C: Send>: Send + Sync + fmt::Debug {
    /// Crea una cuenta (valida usuario, nombre y contraseña). `ErrorIdentidad::UsuarioRepetido` si
    /// el usuario ya existe.
    async fn crear(&self, contexto: &mut C, datos: DatosCuentaNueva) -> Result<IdUsuario, ErrorIdentidad>;
    async fn buscar(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
    ) -> Result<Option<CuentaPublica>, ErrorPersistencia>;
    async fn buscar_por_usuario(
        &self,
        contexto: &mut C,
        usuario: &str,
    ) -> Result<Option<CuentaPublica>, ErrorPersistencia>;
    /// Varias cuentas en una consulta (p. ej. los usuarios de los miembros de una empresa).
    async fn buscar_varias(
        &self,
        contexto: &mut C,
        cuentas: &[IdUsuario],
    ) -> Result<Vec<CuentaPublica>, ErrorPersistencia>;
    /// Crea un enlace de activación (72 h) o de restablecimiento (1 h) y anula los anteriores.
    async fn generar_enlace(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        proposito: Proposito,
        creado_por: Option<IdUsuario>,
    ) -> Result<EnlaceGenerado, ErrorIdentidad>;
    async fn superadministradores(&self, contexto: &mut C) -> Result<Vec<IdUsuario>, ErrorPersistencia>;
    /// Cierra todas las sesiones abiertas de la cuenta, en todos sus dispositivos (p. ej. al bloquear a la
    /// persona en una empresa); devuelve cuántas.
    async fn cerrar_sesiones(&self, contexto: &mut C, cuenta: IdUsuario) -> Result<u64, ErrorPersistencia>;
}

/// Cuentas en memoria, para las pruebas de casos de uso de otros módulos (`C = ()`).
#[derive(Debug, Default)]
pub struct CuentasEnMemoria {
    cuentas: Mutex<Vec<CuentaPublica>>,
    enlaces: Mutex<Vec<(IdUsuario, Proposito)>>,
    sesiones_cerradas: Mutex<Vec<IdUsuario>>,
}

impl CuentasEnMemoria {
    /// Agrega una cuenta con contraseña (activa).
    pub fn con(self, id: i64, usuario: &str, nombre: &str) -> Self {
        if let Ok(mut cuentas) = self.cuentas.lock() {
            cuentas.push(CuentaPublica {
                id: IdUsuario::nuevo(id),
                usuario: usuario.into(),
                nombre: nombre.into(),
                activa: true,
                tiene_contrasena: true,
                es_superadministrador: false,
            });
        }
        self
    }

    /// Agrega una cuenta de superadministrador con contraseña (activa).
    pub fn con_superadministrador(self, id: i64, usuario: &str, nombre: &str) -> Self {
        let cuentas = self.con(id, usuario, nombre);
        if let Ok(mut lista) = cuentas.cuentas.lock()
            && let Some(cuenta) = lista.last_mut()
        {
            cuenta.es_superadministrador = true;
        }
        cuentas
    }

    /// Enlaces generados (cuenta y propósito).
    pub fn enlaces(&self) -> Vec<(IdUsuario, Proposito)> {
        self.enlaces.lock().map(|e| e.clone()).unwrap_or_default()
    }

    /// Las cuentas a las que se les cerraron las sesiones, en orden.
    pub fn sesiones_cerradas(&self) -> Vec<IdUsuario> {
        self.sesiones_cerradas
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }
}

#[async_trait]
impl Cuentas<()> for CuentasEnMemoria {
    async fn crear(&self, _: &mut (), datos: DatosCuentaNueva) -> Result<IdUsuario, ErrorIdentidad> {
        let mut cuentas = self
            .cuentas
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?;
        let usuario = datos.usuario.trim().to_lowercase();
        if cuentas.iter().any(|c| c.usuario == usuario) {
            return Err(ErrorIdentidad::UsuarioRepetido);
        }
        let id = IdUsuario::nuevo(1000 + i64::try_from(cuentas.len()).unwrap_or(0));
        cuentas.push(CuentaPublica {
            id,
            usuario,
            nombre: datos.nombre,
            activa: true,
            tiene_contrasena: datos.contrasena.is_some(),
            es_superadministrador: false,
        });
        Ok(id)
    }

    async fn buscar(
        &self,
        _: &mut (),
        cuenta: IdUsuario,
    ) -> Result<Option<CuentaPublica>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?
            .iter()
            .find(|c| c.id == cuenta)
            .cloned())
    }

    async fn buscar_por_usuario(
        &self,
        _: &mut (),
        usuario: &str,
    ) -> Result<Option<CuentaPublica>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?
            .iter()
            .find(|c| c.usuario == usuario.trim().to_lowercase())
            .cloned())
    }

    async fn buscar_varias(
        &self,
        _: &mut (),
        cuentas: &[IdUsuario],
    ) -> Result<Vec<CuentaPublica>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?
            .iter()
            .filter(|c| cuentas.contains(&c.id))
            .cloned()
            .collect())
    }

    async fn generar_enlace(
        &self,
        _: &mut (),
        cuenta: IdUsuario,
        proposito: Proposito,
        _: Option<IdUsuario>,
    ) -> Result<EnlaceGenerado, ErrorIdentidad> {
        self.enlaces
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?
            .push((cuenta, proposito));
        Ok(EnlaceGenerado {
            codigo: "codigo-de-prueba".into(),
            proposito,
            expira_en: Timestamp::UNIX_EPOCH,
        })
    }

    async fn superadministradores(&self, _: &mut ()) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        Ok(vec![IdUsuario::nuevo(1)])
    }

    async fn cerrar_sesiones(&self, _: &mut (), cuenta: IdUsuario) -> Result<u64, ErrorPersistencia> {
        self.sesiones_cerradas
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?
            .push(cuenta);
        Ok(1)
    }
}
