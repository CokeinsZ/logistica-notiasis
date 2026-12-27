//! CAJ-02, CAJ-03, CAJ-05 y CAJ-06 · El reporte del periodo (fase 14): los pedidos creados en él, su dinero, la
//! proyección de lo que no termina, la caja y los motivos de cancelación, en la tienda de trabajo y con cada moneda
//! aparte. La pantalla (que se imprime o se guarda en PDF) y el Excel salen de este mismo reporte: no pueden dar números
//! distintos. Pide `ver_pedidos`; el dinero, la proyección y la caja, `ver_valores`; los motivos, `ver_desempeno`; el
//! Excel, `exportar`.

use std::collections::BTreeMap;

use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::Date;
use nucleo::ErrorPersistencia;

use super::libro_del_reporte::libro;
use super::{Archivo, CasosDeUso, ErrorReportes, periodo_del_tablero};
use crate::dominio::caja::Caja;
use crate::dominio::cancelaciones::{MotivoContado, ResumenDeCancelados, ValorDeMotivo};
use crate::dominio::costos::{CostosDelPeriodo, Mes};
use crate::dominio::dinero::PedidosDeMoneda;
use crate::dominio::proyeccion::{Porcentajes, Proyeccion};
use crate::dominio::{Periodo, PorGrupo};

/// Lo que se pide del reporte.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ConsultaDeReporte {
    pub(crate) desde: Option<Date>,
    pub(crate) hasta: Option<Date>,
    /// CAJ-02 · Los porcentajes que se escriben; los que falten, los reales de cada moneda.
    pub(crate) esperado: Porcentajes,
}

/// El dinero del periodo en una moneda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DineroDelReporte {
    pub(crate) pedidos: PedidosDeMoneda,
    /// Los que se cumplen hasta ahora, y los que se usaron en la proyección.
    pub(crate) real: Porcentajes,
    pub(crate) esperado: Porcentajes,
    /// `None` si falta un porcentaje: no se escribió ni hay de dónde sacarlo.
    pub(crate) proyeccion: Option<Proyeccion>,
    pub(crate) caja: Caja,
    /// Los meses del periodo sin los costos de alguna tienda.
    pub(crate) meses_sin_costos: Vec<Mes>,
}

/// Los pedidos que el equipo canceló en el periodo (REP-07), por motivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CancelacionesDelReporte {
    pub(crate) cancelados: u32,
    pub(crate) motivos: Vec<MotivoContado>,
    /// Con `ver_valores`: el valor de cada motivo y moneda.
    pub(crate) valores: Option<Vec<ValorDeMotivo>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReporteDelPeriodo {
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    /// La tienda de trabajo. `None`: todas.
    pub(crate) tienda: Option<String>,
    pub(crate) total: PorGrupo,
    /// Los días con pedidos, del más viejo al más nuevo.
    pub(crate) dias: Vec<(Date, PorGrupo)>,
    /// Con `ver_valores`: por moneda.
    pub(crate) dinero: Option<Vec<DineroDelReporte>>,
    /// Con `ver_desempeno`.
    pub(crate) cancelaciones: Option<CancelacionesDelReporte>,
}

impl<C: Send> CasosDeUso<C> {
    /// CAJ-05 · El reporte del periodo (sin fechas, el de hoy; hasta dos años, como el tablero).
    pub(crate) async fn reporte(
        &self,
        actor: &ActorDeEmpresa,
        consulta: ConsultaDeReporte,
    ) -> Result<ReporteDelPeriodo, ErrorReportes> {
        Self::exigir(actor, Permiso::VerPedidos)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let hoy = self.momento(&mut c, empresa).await?.1.date();
        let periodo = periodo_del_tablero(consulta.desde, consulta.hasta, hoy)?;
        let agregados = self
            .repositorio
            .agregados(&mut c, empresa, periodo, actor.tienda())
            .await?;
        let dinero = if actor.puede(Permiso::VerValores) {
            Some(
                self.dinero_del_reporte(&mut c, actor, periodo, consulta.esperado)
                    .await?,
            )
        } else {
            None
        };
        let cancelaciones = if actor.puede(Permiso::VerDesempeno) {
            Some(self.cancelaciones_del_reporte(&mut c, actor, periodo).await?)
        } else {
            None
        };
        let tienda = match actor.tienda() {
            Some(_) => self
                .tiendas_de_trabajo(&mut c, actor)
                .await?
                .pop()
                .map(|t| t.nombre),
            None => None,
        };
        self.transacciones.confirmar(c).await?;
        Ok(ReporteDelPeriodo {
            hoy,
            periodo,
            tienda,
            total: agregados.total,
            dias: agregados.dias,
            dinero,
            cancelaciones,
        })
    }

    /// CAJ-06 · El mismo reporte en Excel. Pide además `exportar`.
    pub(crate) async fn exportar_reporte(
        &self,
        actor: &ActorDeEmpresa,
        consulta: ConsultaDeReporte,
    ) -> Result<Archivo, ErrorReportes> {
        Self::exigir(actor, Permiso::Exportar)?;
        let reporte = self.reporte(actor, consulta).await?;
        Ok(Archivo {
            nombre: format!("reporte_{}_{}.xlsx", reporte.periodo.desde, reporte.periodo.hasta),
            contenido: libro(&reporte).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?,
        })
    }

    /// Una por moneda, por su código: las de los pedidos del periodo y las de los costos escritos (una tienda pudo
    /// gastar sin vender).
    async fn dinero_del_reporte(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        periodo: Periodo,
        escrito: Porcentajes,
    ) -> Result<Vec<DineroDelReporte>, ErrorReportes> {
        let empresa = actor.empresa;
        let (desde, hasta) = (periodo.desde, periodo.hasta);
        let pedidos = self
            .repositorio
            .por_moneda(c, empresa, Some(desde), Some(hasta), actor.tienda())
            .await?;
        let guardados = self
            .costos
            .entre(c, empresa, Mes::de(desde), Mes::de(hasta), actor.tienda())
            .await?;
        let tiendas = self.tiendas_de_trabajo(c, actor).await?;

        let mut monedas: BTreeMap<String, PedidosDeMoneda> =
            pedidos.into_iter().map(|p| (p.moneda.clone(), p)).collect();
        for g in &guardados {
            monedas
                .entry(g.moneda.clone())
                .or_insert_with(|| PedidosDeMoneda {
                    moneda: g.moneda.clone(),
                    ..PedidosDeMoneda::default()
                });
        }
        Ok(monedas
            .into_values()
            .map(|pedidos| {
                let de_la_moneda = tiendas.iter().filter(|t| t.moneda == pedidos.moneda).count();
                let costos = CostosDelPeriodo::de(&guardados, &pedidos.moneda, de_la_moneda, periodo);
                let real = Porcentajes::reales(&pedidos);
                let esperado = escrito.o(real);
                let proyeccion = Proyeccion::de(&pedidos, esperado);
                DineroDelReporte {
                    caja: Caja::de(&pedidos, costos.costos, proyeccion.as_ref()),
                    meses_sin_costos: costos.sin_escribir,
                    real,
                    esperado,
                    proyeccion,
                    pedidos,
                }
            })
            .collect())
    }

    async fn cancelaciones_del_reporte(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        periodo: Periodo,
    ) -> Result<CancelacionesDelReporte, ErrorReportes> {
        let filas = self
            .repositorio
            .cancelados(c, actor.empresa, periodo, actor.tienda())
            .await?;
        let valores = if actor.puede(Permiso::VerValores) {
            Some(
                self.repositorio
                    .valor_de_cancelados(c, actor.empresa, periodo, actor.tienda())
                    .await?,
            )
        } else {
            None
        };
        let resumen = ResumenDeCancelados::de(filas);
        Ok(CancelacionesDelReporte {
            cancelados: resumen.cancelados,
            motivos: resumen.motivos,
            valores,
        })
    }
}
