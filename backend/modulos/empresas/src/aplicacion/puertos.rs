//! Puertos del módulo: el repositorio de empresas (empresas, miembros, permisos, perfiles e
//! invitaciones). Las cuentas, la auditoría y los avisos llegan por la API de sus módulos.

use std::fmt;

use async_trait::async_trait;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::{Empresa, EstadoEmpresa, EstadoMiembro, Miembro, TipoInvitacion};

#[derive(Debug, Clone)]
pub(crate) struct EmpresaNueva {
    pub(crate) nombre: String,
    pub(crate) nit: Option<String>,
    pub(crate) estado: EstadoEmpresa,
    pub(crate) aprobada_por: Option<IdUsuario>,
    pub(crate) aprobada_en: Option<Timestamp>,
}

/// Una empresa con su uso, para la superadministración (EMP-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EmpresaConUso {
    pub(crate) empresa: Empresa,
    pub(crate) miembros_activos: i64,
    pub(crate) miembros_pendientes: i64,
}

/// Una empresa donde trabaja la persona (selector, EMP-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MiEmpresa {
    pub(crate) id: IdEmpresa,
    pub(crate) nombre: String,
    pub(crate) estado_empresa: EstadoEmpresa,
    pub(crate) estado_miembro: EstadoMiembro,
    pub(crate) rol: Rol,
    pub(crate) es_propietario: bool,
    /// Permisos marcados (el administrador, además, los tiene todos).
    pub(crate) permisos: Vec<Permiso>,
    /// Por qué la plataforma la inhabilitó (solo si está `suspendida`).
    pub(crate) motivo_suspension: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Perfil {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    pub(crate) descripcion: Option<String>,
    pub(crate) permisos: Vec<Permiso>,
}

#[derive(Debug, Clone)]
pub(crate) struct InvitacionNueva {
    pub(crate) empresa: IdEmpresa,
    pub(crate) tipo: TipoInvitacion,
    pub(crate) huella: [u8; 32],
    pub(crate) rol: Rol,
    pub(crate) perfil: Option<i64>,
    pub(crate) nombre_sugerido: Option<String>,
    pub(crate) creada_por: IdUsuario,
    pub(crate) creada_en: Timestamp,
    pub(crate) expira_en: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Invitacion {
    pub(crate) id: i64,
    pub(crate) empresa: IdEmpresa,
    pub(crate) tipo: TipoInvitacion,
    pub(crate) rol: Rol,
    pub(crate) perfil: Option<i64>,
    pub(crate) nombre_sugerido: Option<String>,
    pub(crate) usos: i32,
    pub(crate) creada_por: IdUsuario,
    pub(crate) creada_en: Timestamp,
    pub(crate) expira_en: Timestamp,
}

/// Lo que hacen otros módulos al crearse una empresa, en la misma transacción (plan §4.4,
/// `EmpresaCreada`): si se pidió `con_ejemplos`, `envios` siembra sus transportadoras, recomendaciones y
/// oficinas de ejemplo (ENV-07). Lo implementa `app`, que conoce a todos los módulos; `empresas` no depende
/// de ellos. Si falla, la empresa no se crea.
#[async_trait]
pub trait AlCrearEmpresa<C: Send>: Send + Sync + fmt::Debug {
    async fn empresa_creada(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        con_ejemplos: bool,
    ) -> Result<(), ErrorPersistencia>;
}

#[async_trait]
pub(crate) trait RepositorioEmpresas<C: Send>: Send + Sync + fmt::Debug {
    // Empresas
    async fn crear_empresa(&self, c: &mut C, nueva: EmpresaNueva) -> Result<IdEmpresa, ErrorPersistencia>;
    /// Busca la empresa y bloquea su fila.
    async fn empresa(&self, c: &mut C, empresa: IdEmpresa) -> Result<Option<Empresa>, ErrorPersistencia>;
    async fn guardar_empresa(&self, c: &mut C, empresa: &Empresa) -> Result<(), ErrorPersistencia>;
    async fn empresas_con_uso(&self, c: &mut C) -> Result<Vec<EmpresaConUso>, ErrorPersistencia>;
    // Miembros
    async fn crear_miembro(&self, c: &mut C, miembro: &Miembro) -> Result<(), ErrorPersistencia>;
    /// Busca el miembro y bloquea su fila.
    async fn miembro(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuario: IdUsuario,
    ) -> Result<Option<Miembro>, ErrorPersistencia>;
    async fn guardar_miembro(&self, c: &mut C, miembro: &Miembro) -> Result<(), ErrorPersistencia>;
    /// Los miembros de la empresa con sus permisos, pendientes primero (sin los retirados).
    async fn miembros(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<(Miembro, Vec<Permiso>)>, ErrorPersistencia>;
    async fn administradores(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<IdUsuario>, ErrorPersistencia>;
    async fn permisos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuario: IdUsuario,
    ) -> Result<Vec<Permiso>, ErrorPersistencia>;
    async fn reemplazar_permisos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuario: IdUsuario,
        permisos: &[Permiso],
        otorgado_por: IdUsuario,
    ) -> Result<(), ErrorPersistencia>;
    /// Membresías de la cuenta en otras empresas (sin las retiradas). Corre en modo plataforma.
    async fn otras_membresias(
        &self,
        c: &mut C,
        usuario: IdUsuario,
        excepto: IdEmpresa,
    ) -> Result<i64, ErrorPersistencia>;
    // Acceso
    /// El actor, si la persona es miembro activo de la empresa y la empresa está activa. Anota el
    /// último acceso (como mucho cada 15 minutos).
    async fn actor(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuario: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Option<ActorDeEmpresa>, ErrorPersistencia>;
    async fn empresas_de(&self, c: &mut C, usuario: IdUsuario) -> Result<Vec<MiEmpresa>, ErrorPersistencia>;
    // Perfiles
    async fn perfiles(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<Perfil>, ErrorPersistencia>;
    async fn perfil(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        perfil: i64,
    ) -> Result<Option<Perfil>, ErrorPersistencia>;
    async fn crear_perfil(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        perfil: &Perfil,
    ) -> Result<i64, ErrorPersistencia>;
    async fn guardar_perfil(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        perfil: &Perfil,
    ) -> Result<bool, ErrorPersistencia>;
    async fn borrar_perfil(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        perfil: i64,
    ) -> Result<bool, ErrorPersistencia>;
    // Invitaciones
    async fn crear_invitacion(&self, c: &mut C, nueva: InvitacionNueva) -> Result<i64, ErrorPersistencia>;
    /// Invitaciones vigentes (no revocadas, no vencidas y, las personales, sin usar).
    async fn invitaciones(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        ahora: Timestamp,
    ) -> Result<Vec<Invitacion>, ErrorPersistencia>;
    /// Busca por código una invitación vigente y bloquea su fila (modo plataforma).
    async fn invitacion_por_huella(
        &self,
        c: &mut C,
        huella: [u8; 32],
        ahora: Timestamp,
    ) -> Result<Option<Invitacion>, ErrorPersistencia>;
    async fn usar_invitacion(&self, c: &mut C, invitacion: i64) -> Result<(), ErrorPersistencia>;
    async fn revocar_invitacion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        invitacion: i64,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia>;
    /// Revoca el enlace abierto vigente de la empresa (antes de crear uno nuevo).
    async fn revocar_abierta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        ahora: Timestamp,
    ) -> Result<(), ErrorPersistencia>;
}
