//! Puertos: lo que el módulo necesita del exterior, como traits genéricos en el contexto transaccional `C`. Los
//! implementan `infraestructura` (sus tablas y las vistas publicadas de `pedidos` y `gestion`) y los dobles de las
//! pruebas.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::{Cuentas, Fila, GestionDelDia, Horas, Plataforma, SalidaDelDia, Tipo};

/// Los pedidos en el momento del corte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PedidosAhora {
    /// Cuántos pendientes se crearon cada día.
    pub(crate) pendientes_por_dia: Vec<(Date, u32)>,
    pub(crate) creados_dia: u32,
    /// De los creados hoy, cuántos siguen pendientes y cuántos se cancelaron.
    pub(crate) creados_pendientes: u32,
    pub(crate) creados_cancelados: u32,
    pub(crate) por_despachar: u32,
    pub(crate) en_camino: u32,
    pub(crate) en_oficina: u32,
    pub(crate) novedad: u32,
    /// Los que pasaron hoy a entregado o a devolución (su historial).
    pub(crate) entregados_dia: u32,
    pub(crate) devoluciones_dia: u32,
}

/// Un corte por guardar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NuevoCorte {
    pub(crate) tipo: Tipo,
    pub(crate) fecha: Date,
    /// `None`: lo tomó una persona (`tomado_por`).
    pub(crate) hora_programada: Option<Time>,
    pub(crate) tomado_en: Timestamp,
    pub(crate) tomado_por: Option<IdUsuario>,
    pub(crate) plataforma: Plataforma,
    /// Solo en los de gestión: las de todas las tiendas o, al leer con una tienda, las de esa tienda (vacías en un
    /// corte de antes del 17/12/2026, que no las tiene).
    pub(crate) filas: Vec<(Fila, Cuentas)>,
    /// Solo al guardar uno de gestión: las filas de cada tienda de la empresa.
    pub(crate) por_tienda: Vec<(i64, Vec<(Fila, Cuentas)>)>,
}

/// Un corte guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Corte {
    pub(crate) id: i64,
    pub(crate) datos: NuevoCorte,
}

#[async_trait]
pub(crate) trait RepositorioCortes<C: Send>: Send + Sync + fmt::Debug {
    /// Las horas activas de la empresa.
    async fn horas(&self, c: &mut C, empresa: IdEmpresa) -> Result<Horas, ErrorPersistencia>;

    /// Reemplaza las horas de la empresa.
    async fn guardar_horas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        horas: &Horas,
    ) -> Result<(), ErrorPersistencia>;

    /// Las horas programadas que ya se tomaron ese día, por tipo.
    async fn tomadas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<(Tipo, Time)>, ErrorPersistencia>;

    /// Cuándo se tomó el último corte de gestión de ese día (programado o no).
    async fn ultimo_de_gestion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Option<Timestamp>, ErrorPersistencia>;

    /// Las tiendas de la empresa (las fuentes de `pedidos`), por id.
    async fn tiendas(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<i64>, ErrorPersistencia>;

    /// Los pedidos de la empresa en este momento, con `hoy` como el día del corte.
    async fn pedidos_ahora(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        hoy: Date,
    ) -> Result<PedidosAhora, ErrorPersistencia>;

    /// Los avisos y programados de confirmación de ese día; `en_corte`, los registrados después de `desde`.
    async fn gestiones_del_dia(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        fecha: Date,
        desde: Option<Timestamp>,
    ) -> Result<Vec<GestionDelDia>, ErrorPersistencia>;

    /// Las salidas de pendiente de ese día; `en_corte`, las que se supieron después de `desde`.
    async fn salidas_del_dia(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        fecha: Date,
        desde: Option<Timestamp>,
    ) -> Result<Vec<SalidaDelDia>, ErrorPersistencia>;

    /// Guarda el corte con sus filas. `None` si ese corte programado ya estaba (otra vuelta lo tomó).
    async fn guardar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        corte: &NuevoCorte,
    ) -> Result<Option<i64>, ErrorPersistencia>;

    /// Los cortes tomados entre esos días, del más nuevo al más viejo, con las filas de todas las tiendas (`None`) o
    /// las de una.
    async fn cortes(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        desde: Date,
        hasta: Date,
        tienda: Option<i64>,
    ) -> Result<Vec<Corte>, ErrorPersistencia>;
}

/// Lo que se necesita de los ajustes de la empresa.
#[async_trait]
pub(crate) trait AjustesDeLaEmpresa<C: Send>: Send + Sync + fmt::Debug {
    /// Su zona horaria: define su «hoy» y la hora de sus cortes.
    async fn zona(&self, c: &mut C, empresa: IdEmpresa) -> Result<TimeZone, ErrorPersistencia>;
}
