//! Puertos: lo que los casos de uso necesitan del exterior, como traits genéricos en el contexto
//! transaccional `C`. Los implementan `infraestructura` (PostgreSQL y el cifrado) y los dobles de las pruebas.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::Date;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::{Configuracion, Estrategia, TokenDropi};

/// Un país donde opera Dropi (ADR 0014): su moneda, su zona horaria y sus celulares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pais {
    pub(crate) codigo: String,
    pub(crate) nombre: String,
    pub(crate) moneda: String,
    pub(crate) zona_horaria: String,
}

/// Cuándo corrió por última vez cada estrategia.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Ultimas {
    pub(crate) pendientes_en: Option<Timestamp>,
    pub(crate) nuevos_en: Option<Timestamp>,
    pub(crate) cambios_en: Option<Timestamp>,
    pub(crate) conciliacion_en: Option<Timestamp>,
}

/// La última prueba del token (DRO-14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prueba {
    pub(crate) en: Timestamp,
    pub(crate) ok: bool,
    pub(crate) detalle: Option<String>,
}

/// Una cuenta de Dropi de la empresa, como la ve la API (sin el token: solo sus últimos 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cuenta {
    pub(crate) id: i64,
    /// Su fuente de pedidos en `pedidos`: la tienda.
    pub(crate) fuente: i64,
    pub(crate) nombre: String,
    pub(crate) pais: String,
    pub(crate) moneda: String,
    pub(crate) zona_horaria: String,
    pub(crate) token_final: String,
    pub(crate) token_rechazado_en: Option<Timestamp>,
    pub(crate) activa: bool,
    pub(crate) configuracion: Configuracion,
    pub(crate) historial_desde: Option<Date>,
    /// El siguiente día que va a traer el historial.
    pub(crate) historial_cursor: Option<Date>,
    pub(crate) historial_completo_en: Option<Timestamp>,
    pub(crate) ultimas: Ultimas,
    /// Días que le faltan a la conciliación en curso.
    pub(crate) conciliacion_pendiente: u32,
    /// DIN-03 · Los pedidos que esperan su pedido completo (la ganancia exacta), al terminar la última vuelta.
    pub(crate) detalles_pendientes: u32,
    pub(crate) prueba: Option<Prueba>,
    pub(crate) fallos_seguidos: u16,
    pub(crate) pausada_hasta: Option<Timestamp>,
    pub(crate) ultimo_error: Option<String>,
    /// Tiene una vuelta en curso.
    pub(crate) sincronizando: bool,
    pub(crate) version: i32,
    pub(crate) creado_en: Timestamp,
}

/// El token ya cifrado, con la versión de la clave (ADR 0009).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct TokenCifrado {
    pub(crate) bytes: Vec<u8>,
    pub(crate) version: i16,
    /// Sus últimos 4 caracteres: lo único que se muestra.
    pub(crate) final_visible: String,
}

impl fmt::Debug for TokenCifrado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TokenCifrado(…{}, v{})", self.final_visible, self.version)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CuentaNueva {
    pub(crate) id: i64,
    pub(crate) empresa: IdEmpresa,
    pub(crate) nombre: String,
    pub(crate) pais: String,
    pub(crate) token: TokenCifrado,
    pub(crate) configuracion: Configuracion,
    pub(crate) historial_desde: Option<Date>,
    /// El día en que se conecta, en su país: desde él llegan todos sus pedidos (los de antes, con el historial).
    pub(crate) hoy: Date,
    pub(crate) autor: IdUsuario,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EdicionDeCuenta {
    pub(crate) nombre: String,
    /// `Some` si se pegó un token nuevo.
    pub(crate) token: Option<TokenCifrado>,
    pub(crate) activa: bool,
    pub(crate) configuracion: Configuracion,
    pub(crate) historial_desde: Option<Date>,
    pub(crate) autor: IdUsuario,
}

/// Lo que una persona pide a la sincronización de una cuenta (lo atiende la siguiente vuelta).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Solicitud {
    /// «Traer de Dropi»: pendientes, nuevos y cambios aunque no les toque (DRO-06).
    Traer(Timestamp),
    /// Conciliar estos días (DRO-08).
    Conciliar(Vec<Date>),
    /// Volver a traer el historial desde hoy hasta su fecha (DRO-10).
    RecargarHistorial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EstadoEjecucion {
    EnCurso,
    Exitosa,
    Parcial,
    Fallida,
}

impl EstadoEjecucion {
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::EnCurso => "en_curso",
            Self::Exitosa => "exitosa",
            Self::Parcial => "parcial",
            Self::Fallida => "fallida",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        [Self::EnCurso, Self::Exitosa, Self::Parcial, Self::Fallida]
            .into_iter()
            .find(|e| e.clave() == clave)
    }
}

/// Lo que cambió en una vuelta.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Conteos {
    pub(crate) peticiones: u32,
    pub(crate) pedidos_recibidos: u32,
    pub(crate) pedidos_nuevos: u32,
    pub(crate) pedidos_actualizados: u32,
    pub(crate) pedidos_retirados: u32,
    pub(crate) cambios_de_grupo: u32,
    pub(crate) esperas_por_limite: u32,
}

/// Una vuelta de la sincronización de una cuenta (DRO-09).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ejecucion {
    pub(crate) id: i64,
    pub(crate) cuenta: i64,
    pub(crate) estrategias: Vec<Estrategia>,
    pub(crate) solicitada: bool,
    pub(crate) estado: EstadoEjecucion,
    pub(crate) iniciada_en: Timestamp,
    pub(crate) terminada_en: Option<Timestamp>,
    pub(crate) conteos: Conteos,
    pub(crate) error: Option<String>,
}

/// La conciliación de un día (DRO-08).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Conciliacion {
    pub(crate) cuenta: i64,
    pub(crate) dia: Date,
    pub(crate) en_dropi: u32,
    pub(crate) guardados: u32,
    pub(crate) nuevos: u32,
    pub(crate) actualizados: u32,
    pub(crate) retirados: u32,
    pub(crate) revisado_en: Timestamp,
}

#[async_trait]
pub(crate) trait RepositorioDropi<C: Send>: Send + Sync {
    /// Los países activos.
    async fn paises(&self, c: &mut C) -> Result<Vec<Pais>, ErrorPersistencia>;

    async fn cuentas(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<Cuenta>, ErrorPersistencia>;

    async fn cuenta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Cuenta>, ErrorPersistencia>;

    /// Reserva el ID de una cuenta nueva: el token se cifra atado a él antes de guardarla.
    async fn nuevo_id(&self, c: &mut C) -> Result<i64, ErrorPersistencia>;

    /// Crea la cuenta con su fuente de pedidos. `Duplicado` si el nombre ya existe en la empresa.
    async fn crear(&self, c: &mut C, cuenta: &CuentaNueva) -> Result<(), ErrorPersistencia>;

    /// `false` si la cuenta cambió desde `version`. Editar quita la pausa y, con un token nuevo, lo que se
    /// sabía del anterior (rechazo y prueba).
    async fn editar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        edicion: &EdicionDeCuenta,
    ) -> Result<bool, ErrorPersistencia>;

    async fn solicitar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        cuenta: i64,
        solicitud: &Solicitud,
    ) -> Result<(), ErrorPersistencia>;

    /// La cuenta y el número en Dropi de un pedido de la empresa (DRO-07). `None` si no es de una cuenta de
    /// Dropi de la empresa.
    async fn ubicar_pedido(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Option<(i64, i64)>, ErrorPersistencia>;

    async fn pedir_refresco(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        cuenta: i64,
        id_dropi: i64,
        autor: IdUsuario,
    ) -> Result<(), ErrorPersistencia>;

    /// Las últimas vueltas, de la más nueva a la más vieja.
    async fn ejecuciones(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        cuenta: Option<i64>,
        limite: u32,
    ) -> Result<Vec<Ejecucion>, ErrorPersistencia>;

    /// Las conciliaciones de los días desde `desde`, del más nuevo al más viejo.
    async fn conciliaciones(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        desde: Date,
    ) -> Result<Vec<Conciliacion>, ErrorPersistencia>;
}

/// El cifrado de los tokens (ADR 0009). Lo implementa `infraestructura::cifrado::Cifrador`.
pub(crate) trait Cifrado: Send + Sync + fmt::Debug {
    fn cifrar_token(
        &self,
        token: &TokenDropi,
        empresa: IdEmpresa,
        cuenta: i64,
    ) -> Result<TokenCifrado, String>;
}
