//! Puertos del módulo: repositorios de cuentas, sesiones y enlaces, y el límite de intentos por IP.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdUsuario};

use crate::dominio::{NombreDeUsuario, NombrePersona};

/// Lo necesario para decidir un inicio de sesión (la fila queda bloqueada hasta el fin de la
/// transacción: intentos en paralelo se atienden de a uno).
#[derive(Debug, Clone)]
pub(crate) struct CuentaParaEntrar {
    pub(crate) id: IdUsuario,
    pub(crate) nombre: String,
    pub(crate) hash: Option<String>,
    pub(crate) activa: bool,
    pub(crate) es_superadministrador: bool,
    pub(crate) intentos_fallidos: i16,
    pub(crate) bloqueado_hasta: Option<Timestamp>,
}

#[derive(Debug, Clone)]
pub(crate) struct CuentaNueva {
    pub(crate) usuario: NombreDeUsuario,
    pub(crate) nombre: NombrePersona,
    pub(crate) hash: Option<String>,
    pub(crate) es_superadministrador: bool,
}

/// Datos públicos de una cuenta (sin la huella de la contraseña).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cuenta {
    pub(crate) id: IdUsuario,
    pub(crate) usuario: String,
    pub(crate) nombre: String,
    pub(crate) activa: bool,
    pub(crate) tiene_contrasena: bool,
    pub(crate) es_superadministrador: bool,
}

#[async_trait]
pub(crate) trait RepositorioCuentas<C: Send>: Send + Sync + fmt::Debug {
    /// Busca la cuenta y bloquea su fila (`FOR UPDATE`).
    async fn para_entrar(
        &self,
        contexto: &mut C,
        usuario: &str,
    ) -> Result<Option<CuentaParaEntrar>, ErrorPersistencia>;
    async fn anotar_fallo(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        intentos: i16,
        bloqueado_hasta: Option<Timestamp>,
    ) -> Result<(), ErrorPersistencia>;
    async fn anotar_acceso(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia>;
    async fn crear(&self, contexto: &mut C, nueva: CuentaNueva) -> Result<IdUsuario, ErrorPersistencia>;
    async fn por_id(&self, contexto: &mut C, cuenta: IdUsuario) -> Result<Option<Cuenta>, ErrorPersistencia>;
    async fn por_usuario(&self, contexto: &mut C, usuario: &str)
    -> Result<Option<Cuenta>, ErrorPersistencia>;
    async fn varias(&self, contexto: &mut C, cuentas: &[IdUsuario])
    -> Result<Vec<Cuenta>, ErrorPersistencia>;
    async fn huella_de(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
    ) -> Result<Option<String>, ErrorPersistencia>;
    async fn cambiar_contrasena(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        hash: &str,
    ) -> Result<(), ErrorPersistencia>;
    async fn hacer_superadministrador(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
    ) -> Result<(), ErrorPersistencia>;
    async fn superadministradores(&self, contexto: &mut C) -> Result<Vec<IdUsuario>, ErrorPersistencia>;
}

#[derive(Debug, Clone)]
pub(crate) struct SesionNueva {
    pub(crate) usuario: IdUsuario,
    pub(crate) huella: [u8; 32],
    pub(crate) recordarme: bool,
    pub(crate) creada_en: Timestamp,
    pub(crate) expira_en: Timestamp,
    pub(crate) ip: Option<String>,
    pub(crate) agente_usuario: Option<String>,
}

/// Una sesión no revocada ni vencida, de una cuenta activa.
#[derive(Debug, Clone)]
pub(crate) struct SesionVigente {
    pub(crate) id: i64,
    pub(crate) usuario: IdUsuario,
    pub(crate) nombre: String,
    pub(crate) es_superadministrador: bool,
    pub(crate) recordarme: bool,
    pub(crate) creada_en: Timestamp,
    pub(crate) ultimo_uso_en: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SesionListada {
    pub(crate) id: i64,
    pub(crate) creada_en: Timestamp,
    pub(crate) ultimo_uso_en: Timestamp,
    pub(crate) ip: Option<String>,
    pub(crate) agente_usuario: Option<String>,
}

#[async_trait]
pub(crate) trait RepositorioSesiones<C: Send>: Send + Sync + fmt::Debug {
    async fn crear(&self, contexto: &mut C, nueva: SesionNueva) -> Result<i64, ErrorPersistencia>;
    async fn vigente(
        &self,
        contexto: &mut C,
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<SesionVigente>, ErrorPersistencia>;
    async fn tocar(
        &self,
        contexto: &mut C,
        sesion: i64,
        ahora: Timestamp,
        expira_en: Timestamp,
    ) -> Result<(), ErrorPersistencia>;
    async fn revocar_por_huella(
        &self,
        contexto: &mut C,
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia>;
    /// Revoca las sesiones de la persona (salvo `excepto`); devuelve cuántas.
    async fn revocar_de(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        excepto: Option<i64>,
        ahora: Timestamp,
    ) -> Result<u64, ErrorPersistencia>;
    async fn revocar_una(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        sesion: i64,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia>;
    async fn vigentes_de(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Vec<SesionListada>, ErrorPersistencia>;
}

/// Para qué sirve un enlace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Proposito {
    /// Definir la contraseña de una cuenta nueva (invitada).
    Activacion,
    /// Restablecer la contraseña.
    Recuperacion,
}

impl Proposito {
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::Activacion => "activacion",
            Self::Recuperacion => "recuperacion",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct EnlaceVigente {
    pub(crate) id: i64,
    pub(crate) cuenta: IdUsuario,
    pub(crate) proposito: Proposito,
    pub(crate) usuario: String,
    pub(crate) nombre: String,
}

#[derive(Debug, Clone)]
pub(crate) struct EnlaceNuevo {
    pub(crate) cuenta: IdUsuario,
    pub(crate) proposito: Proposito,
    pub(crate) huella: [u8; 32],
    pub(crate) creado_por: Option<IdUsuario>,
    pub(crate) creado_en: Timestamp,
    pub(crate) expira_en: Timestamp,
}

#[async_trait]
pub(crate) trait RepositorioEnlaces<C: Send>: Send + Sync + fmt::Debug {
    async fn crear(&self, contexto: &mut C, nuevo: EnlaceNuevo) -> Result<(), ErrorPersistencia>;
    /// Busca un enlace sin usar y vigente, y bloquea su fila.
    async fn vigente(
        &self,
        contexto: &mut C,
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<EnlaceVigente>, ErrorPersistencia>;
    async fn marcar_usado(
        &self,
        contexto: &mut C,
        enlace: i64,
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia>;
    /// Anula los demás enlaces sin usar de la cuenta.
    async fn anular_de(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia>;
}

/// Intentos fallidos por IP (en memoria).
pub(crate) trait IntentosPorIp: Send + Sync + fmt::Debug {
    fn excedido(&self, ip: &str) -> bool;
    fn anotar_fallo(&self, ip: &str);
}

impl IntentosPorIp for plataforma::limitador::Limitador {
    fn excedido(&self, ip: &str) -> bool {
        plataforma::limitador::Limitador::excedido(self, ip)
    }

    fn anotar_fallo(&self, ip: &str) {
        self.registrar(ip);
    }
}
