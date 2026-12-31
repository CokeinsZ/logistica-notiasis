//! Fachada del módulo para la raíz de composición: lo único que se puede usar de `reportes`.
//!
//! - [`Equipo`]: lo que `reportes` necesita saber de las personas de la empresa (lo implementa `app` con
//!   `empresas`: este módulo no lee sus tablas).
//! - [`Tiendas`]: las tiendas de la empresa con su moneda y desde cuándo están sus pedidos (la implementa `app` con
//!   `pedidos` y `dropi`).
//! - [`guardar_totales`] y [`huella`]: la retención de 3 meses (`notiasis borrar-pedidos-viejos`). Antes de borrar unos
//!   pedidos se guardan sus totales, y la huella de los reportes debe quedar igual.

use std::collections::HashMap;
use std::fmt;

use async_trait::async_trait;
use jiff::civil::{Date, date};
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::UnidadDeTrabajo;

use crate::aplicacion::puertos::{
    Agregados, ConfirmadosDe, FilaDeResultados, RepositorioReportes, SinMarcar,
};
use crate::dominio::cancelaciones::{FilaDeCancelados, ValorDeMotivo};
use crate::dominio::dinero::PedidosDeMoneda;
use crate::dominio::logistica::Hoja;
use crate::dominio::novedades::ConteosDeNovedades;
use crate::dominio::rendimiento::Cruce;
use crate::dominio::rentabilidad::FilaDeRentabilidad;
use crate::dominio::{Periodo, PorGrupo};
use crate::infraestructura::borrados;
use crate::infraestructura::postgres::ReportesPg;

/// Las personas de la empresa, como las necesita el desempeño.
#[async_trait]
pub trait Equipo<C: Send>: Send + Sync + fmt::Debug {
    /// El nombre visible de unas personas de la empresa (también de las que ya salieron: sus gestiones siguen en
    /// la historia).
    async fn nombres(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia>;

    /// Quienes confirman: las personas activas con `gestionar_pedidos` que no son administradores. Salen en el
    /// desempeño aunque no hayan registrado nada (como en el sistema anterior).
    async fn quienes_gestionan(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia>;
}

/// Una tienda de la empresa: una cuenta de Dropi (una fuente de `pedidos`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tienda {
    pub id: i64,
    pub nombre: String,
    /// ISO 4217: la del país de su cuenta.
    pub moneda: String,
    /// El primer día desde el que están todos sus pedidos (`None`: no se sabe).
    pub completa_desde: Option<Date>,
}

/// Las tiendas de la empresa, como las necesitan los costos del mes, el reporte (CAJ-01, CAJ-05) y la logística (LOG-05).
#[async_trait]
pub trait Tiendas<C: Send>: Send + Sync + fmt::Debug {
    /// Todas, por país y nombre.
    async fn tiendas(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<Tienda>, ErrorPersistencia>;
}

/// Lo que se guardó de unos pedidos antes de borrarlos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TotalesGuardados {
    /// Los que cuentan en el tablero (sin los retirados).
    pub pedidos: u64,
    /// Sus días de creación.
    pub dias: u64,
}

/// Retención · Guarda los totales de esos pedidos (los que se van a borrar): lo que agrupa el tablero, las unidades
/// de cada producto, el desempeño de quienes los gestionaron, los motivos de cancelación, la efectividad real y las
/// salidas de pendiente sin marcar. Sin datos personales. Hay que llamarla antes de que `gestion` y `pedidos` los borren, en la misma transacción.
pub async fn guardar_totales(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<TotalesGuardados, ErrorPersistencia> {
    borrados::guardar(c, empresa, pedidos).await
}

/// Lo que muestran el tablero, el desempeño y las cifras de la calculadora de la empresa en todo su historial (sin
/// los clientes duplicados, que necesitan los datos personales). Se compara antes y después de borrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Huella {
    por_grupo: PorGrupo,
    agregados: Agregados,
    resultados: Vec<FilaDeResultados>,
    sin_marcar: Vec<(Date, SinMarcar)>,
    cancelados: Vec<FilaDeCancelados>,
    /// ENV-10 (sin los días hasta entregar, que salen del historial de lo que se guarda).
    cruces: Vec<Cruce>,
    /// REP-06.
    efectividad: Vec<ConfirmadosDe>,
    /// CAL-05, DIN-04 y DIN-05: por moneda y grupo, con su dinero.
    por_moneda: Vec<PedidosDeMoneda>,
    /// DIN-06.
    valor_de_cancelados: Vec<ValorDeMotivo>,
    /// DIN-07.
    rentabilidad: Vec<FilaDeRentabilidad>,
    /// NOV-02 a NOV-05.
    novedades: ConteosDeNovedades,
    /// LOG-01 a LOG-08 (sin el tiempo en curso, que depende del momento en que se mira).
    logistica: Vec<Hoja>,
}

/// Retención · La [`Huella`] de los reportes de la empresa (o de una de sus tiendas: una fuente de `pedidos`). Si los
/// totales se guardaron bien, es la misma antes y después de borrar.
pub async fn huella(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    tienda: Option<i64>,
) -> Result<Huella, ErrorPersistencia> {
    let todo = Periodo {
        desde: date(2000, 1, 1),
        hasta: date(2999, 12, 31),
    };
    let mut resultados = ReportesPg.resultados(c, empresa, todo, tienda).await?;
    resultados.sort_by_key(|f| (f.fecha, f.usuario.map(IdUsuario::valor), f.resultado, f.franja));
    Ok(Huella {
        por_grupo: ReportesPg.por_grupo(c, empresa, None, None, tienda).await?,
        agregados: ReportesPg.agregados(c, empresa, todo, tienda).await?,
        resultados,
        sin_marcar: ReportesPg.sin_marcar(c, empresa, todo, tienda).await?,
        cancelados: ReportesPg.cancelados(c, empresa, todo, tienda).await?,
        cruces: ReportesPg.cruces(c, empresa, todo, tienda).await?,
        efectividad: ReportesPg
            .confirmados_por_persona(c, empresa, todo, tienda)
            .await?,
        por_moneda: ReportesPg.por_moneda(c, empresa, None, None, tienda).await?,
        valor_de_cancelados: ReportesPg.valor_de_cancelados(c, empresa, todo, tienda).await?,
        rentabilidad: ReportesPg.rentabilidad(c, empresa, todo, tienda).await?,
        novedades: ReportesPg.novedades(c, empresa, todo, tienda).await?,
        logistica: ReportesPg
            .logistica(c, empresa, todo, tienda, jiff::Timestamp::UNIX_EPOCH)
            .await?,
    })
}

/// EMP-19 · Lo de este módulo para la exportación de la empresa: un CSV por tabla, sin secretos. En la
/// transacción de quien exporta.
pub async fn exportar(
    c: &mut plataforma::base_datos::UnidadDeTrabajo,
    empresa: nucleo::IdEmpresa,
) -> Result<Vec<plataforma::exportacion::ArchivoExportado>, nucleo::ErrorPersistencia> {
    plataforma::exportacion::tablas(
        c,
        empresa,
        &[
            ("costos_del_mes.csv", "reportes.costo_del_mes", &[]),
            (
                "totales_de_lo_borrado/pedidos.csv",
                "reportes.pedidos_borrados",
                &[],
            ),
            (
                "totales_de_lo_borrado/productos.csv",
                "reportes.productos_borrados",
                &[],
            ),
            (
                "totales_de_lo_borrado/resultados.csv",
                "reportes.resultados_borrados",
                &[],
            ),
            (
                "totales_de_lo_borrado/sin_marcar.csv",
                "reportes.sin_marcar_borrados",
                &[],
            ),
            (
                "totales_de_lo_borrado/cancelaciones.csv",
                "reportes.cancelaciones_borradas",
                &[],
            ),
            (
                "totales_de_lo_borrado/cancelaciones_por_producto.csv",
                "reportes.cancelaciones_por_producto_borradas",
                &[],
            ),
            (
                "totales_de_lo_borrado/efectividad.csv",
                "reportes.efectividad_borrada",
                &[],
            ),
            (
                "totales_de_lo_borrado/pedidos_con_novedad.csv",
                "reportes.pedidos_con_novedad_borrados",
                &[],
            ),
            (
                "totales_de_lo_borrado/motivos_de_novedad.csv",
                "reportes.motivos_de_novedad_borrados",
                &[],
            ),
            (
                "totales_de_lo_borrado/logistica.csv",
                "reportes.logistica_borrada",
                &[],
            ),
        ],
    )
    .await
}
