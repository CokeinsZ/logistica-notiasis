//! Puertos: lo que el módulo necesita del exterior, como traits genéricos en el contexto transaccional `C`. Los
//! implementan `infraestructura` (las vistas de PostgreSQL) y los dobles de las pruebas.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::cancelaciones::{FilaDeCancelados, ValorDeMotivo};
use crate::dominio::costos::{CostoGuardado, Costos, Mes};
use crate::dominio::dinero::PedidosDeMoneda;
use crate::dominio::logistica::Hoja;
use crate::dominio::novedades::ConteosDeNovedades;
use crate::dominio::rendimiento::{Cruce, TiempoDeEntrega};
use crate::dominio::rentabilidad::FilaDeRentabilidad;
use crate::dominio::{Periodo, PorGrupo, Resultado};

/// Los pedidos de una ciudad (como la escribe el origen) en el periodo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ciudad {
    pub(crate) ciudad: String,
    pub(crate) departamento: String,
    /// El municipio reconocido, si se reconoció (para la transportadora recomendada).
    pub(crate) municipio_id: Option<i32>,
    pub(crate) grupos: PorGrupo,
}

/// Cuántos pedidos tienen un estado del origen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EstadoContado {
    pub(crate) estado: String,
    pub(crate) grupo: String,
    pub(crate) pedidos: u32,
}

/// La suma de los pedidos entregados en una moneda (nunca se suman monedas distintas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ValorPorMoneda {
    pub(crate) moneda: String,
    /// En la unidad menor de la moneda.
    pub(crate) total: i64,
}

/// REP-02 a REP-04 · Los pedidos creados en el periodo, por grupo y en cada tabla.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Agregados {
    pub(crate) total: PorGrupo,
    pub(crate) valor_entregado: Vec<ValorPorMoneda>,
    /// Solo los días con pedidos, del más viejo al más nuevo.
    pub(crate) dias: Vec<(Date, PorGrupo)>,
    /// Las de más pedidos primero. Sin transportadora: «Sin transportadora».
    pub(crate) transportadoras: Vec<(String, PorGrupo)>,
    /// Las de más pedidos primero.
    pub(crate) ciudades: Vec<Ciudad>,
    /// Los de más pedidos primero.
    pub(crate) estados: Vec<EstadoContado>,
}

/// Un pedido de un cliente con más de uno en el periodo (sin datos personales).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PedidoDuplicado {
    pub(crate) id: i64,
    pub(crate) id_externo: i64,
    pub(crate) creado_en: Timestamp,
    pub(crate) estado: String,
    pub(crate) grupo: String,
    /// Hasta 80 letras.
    pub(crate) productos: String,
}

/// Un cliente con más de un pedido en el periodo: la ciudad de su primer pedido y sus pedidos, del más viejo al
/// más nuevo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClienteDuplicado {
    pub(crate) ciudad: String,
    pub(crate) departamento: String,
    pub(crate) pedidos: Vec<PedidoDuplicado>,
}

/// CLI-03 · Los clientes (reconocidos por su celular) con más de un pedido en el periodo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Duplicados {
    /// Σ (pedidos del cliente − 1).
    pub(crate) pedidos: u32,
    pub(crate) clientes: u32,
    /// Pedidos sin un celular reconocible (no se pueden comparar).
    pub(crate) sin_telefono: u32,
    /// Los de primer pedido más reciente primero, hasta el límite.
    pub(crate) lista: Vec<ClienteDuplicado>,
}

/// Cuántos pedidos tuvieron un resultado en un día y una franja, por persona o para el equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FilaDeResultados {
    pub(crate) fecha: Date,
    /// `None`: el equipo (un pedido trabajado por dos personas cuenta una vez).
    pub(crate) usuario: Option<IdUsuario>,
    pub(crate) resultado: Resultado,
    /// 0: antes de las 12:00; 1: de 12:00 a 18:00; 2: desde las 18:00.
    pub(crate) franja: usize,
    pub(crate) pedidos: u32,
}

/// REP-06 · Los pedidos confirmados de una persona (o sin marcar), por su grupo de hoy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ConfirmadosDe {
    /// `None`: las salidas confirmadas que nadie marcó.
    pub(crate) usuario: Option<IdUsuario>,
    pub(crate) grupos: PorGrupo,
}

/// Las salidas de pendiente que nadie marcó en un día.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SinMarcar {
    pub(crate) confirmados: u32,
    pub(crate) cancelados: u32,
}

/// Todas reciben la tienda de trabajo (`tienda`: una fuente de `pedidos`, una cuenta de Dropi): con ella, solo lo de
/// sus pedidos; sin ella, toda la empresa.
#[async_trait]
pub(crate) trait RepositorioReportes<C: Send>: Send + Sync + fmt::Debug {
    /// REP-01 · Cuántos pedidos (sin retirar) hay en cada grupo, de los creados entre `desde` y `hasta` (cada uno,
    /// si llega).
    async fn por_grupo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
        tienda: Option<i64>,
    ) -> Result<PorGrupo, ErrorPersistencia>;

    /// REP-02 a REP-04 · Los pedidos creados en el periodo, en cada tabla.
    async fn agregados(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Agregados, ErrorPersistencia>;

    /// CLI-03 · Los clientes con más de un pedido creado en el periodo (hasta `limite` en la lista).
    async fn duplicados(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        limite: u32,
        tienda: Option<i64>,
    ) -> Result<Duplicados, ErrorPersistencia>;

    /// REP-05 · Un resultado por pedido, día y persona (y por pedido y día para el equipo), de las gestiones de
    /// confirmación del periodo.
    async fn resultados(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeResultados>, ErrorPersistencia>;

    /// REP-05 · Las salidas de pendiente sin marcar de cada día del periodo (solo los días que tienen).
    async fn sin_marcar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<(Date, SinMarcar)>, ErrorPersistencia>;

    /// REP-07 · Los pedidos que el equipo canceló en el periodo (uno por pedido y día, como en `resultados`), por
    /// motivo, y por producto y motivo. Ordenadas.
    async fn cancelados(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeCancelados>, ErrorPersistencia>;

    /// REP-06 · Los pedidos (sin retirar) cuya última salida confirmada de pendiente fue en el periodo, por quien
    /// la marcó y por su grupo de hoy, también los borrados. Ordenados por persona («sin marcar» al final).
    async fn confirmados_por_persona(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<ConfirmadosDe>, ErrorPersistencia>;

    /// ENV-10 · Los pedidos creados en el periodo que ya recogió cada transportadora en cada ciudad (en camino, en
    /// oficina, en novedad, entregados, devueltos o perdidos), por grupo, también los borrados. Ordenados.
    async fn cruces(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<Cruce>, ErrorPersistencia>;

    /// ENV-10 · Cuánto tardó cada transportadora en entregar en cada ciudad, de los pedidos creados en el periodo
    /// que se entregaron (solo los que se guardan: lo borrado no tiene historial).
    async fn tiempos_de_entrega(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<TiempoDeEntrega>, ErrorPersistencia>;

    /// DIN-04, DIN-05 y CAL-05 · Los pedidos (sin retirar) creados entre `desde` y `hasta` (cada uno, si llega), en
    /// cada moneda y por grupo, con las sumas de su dinero (valor, flete, costo y ganancia), también los borrados.
    /// Ordenados por moneda.
    async fn por_moneda(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
        tienda: Option<i64>,
    ) -> Result<Vec<PedidosDeMoneda>, ErrorPersistencia>;

    /// DIN-06 · El valor de los cancelados del equipo en el periodo (los mismos de `cancelados`, sin los retirados), por
    /// motivo y moneda, también los borrados. Ordenados.
    async fn valor_de_cancelados(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<ValorDeMotivo>, ErrorPersistencia>;

    /// DIN-07 · Los pedidos creados en el periodo que llevaban cada producto, por moneda y grupo, con su parte del
    /// dinero de cada pedido, también los borrados. Ordenados.
    async fn rentabilidad(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeRentabilidad>, ErrorPersistencia>;

    /// NOV-02 a NOV-05 · De los pedidos creados en el periodo que la transportadora ya recogió (también los borrados):
    /// los enviados de cada transportadora, los que pasaron por novedad y lo mismo por motivo. Ordenados.
    async fn novedades(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<ConteosDeNovedades, ErrorPersistencia>;

    /// LOG-01 a LOG-08 · Las hojas de la logística de los pedidos confirmados creados en el periodo (también los
    /// borrados), en todas las monedas, ordenadas. El tiempo en curso se mide hasta `ahora`.
    async fn logistica(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
        ahora: Timestamp,
    ) -> Result<Vec<Hoja>, ErrorPersistencia>;

    /// LOG-08 · El proveedor del producto del catálogo con ese ID en el origen, si tiene.
    async fn proveedor(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        producto_id_externo: i64,
        hoy: Date,
    ) -> Result<Option<String>, ErrorPersistencia>;
}

/// Los costos que se escriben de una tienda en un mes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CostoNuevo {
    pub(crate) tienda: i64,
    pub(crate) mes: Mes,
    /// La de la tienda.
    pub(crate) moneda: String,
    pub(crate) costos: Costos,
    /// La que se leyó. `None`: no había costos de ese mes.
    pub(crate) version: Option<i32>,
}

/// CAJ-01 · Los costos del mes de cada tienda.
#[async_trait]
pub(crate) trait RepositorioCostos<C: Send>: Send + Sync + fmt::Debug {
    /// Los que hay entre dos meses (incluidos), de una tienda o de todas. Ordenados por mes y tienda.
    async fn entre(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        desde: Mes,
        hasta: Mes,
        tienda: Option<i64>,
    ) -> Result<Vec<CostoGuardado>, ErrorPersistencia>;

    /// Guarda los de una tienda en un mes. `None` si ya no están en la versión que se leyó.
    async fn guardar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        costo: CostoNuevo,
    ) -> Result<Option<CostoGuardado>, ErrorPersistencia>;
}

/// Lo que se necesita de los ajustes de la empresa.
#[async_trait]
pub(crate) trait AjustesDeLaEmpresa<C: Send>: Send + Sync + fmt::Debug {
    /// Su zona horaria: define su «hoy».
    async fn zona(&self, c: &mut C, empresa: IdEmpresa) -> Result<TimeZone, ErrorPersistencia>;
}
