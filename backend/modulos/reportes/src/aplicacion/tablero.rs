//! REP-01 a REP-04 y CLI-03 · El tablero de pedidos: «Ahora mismo» y los pedidos creados en un periodo, con sus
//! tablas y los clientes con más de un pedido. Pide `ver_pedidos`; el valor entregado, además `ver_valores`.
//! ENV-10 · Cómo le fue a cada transportadora en cada ciudad con los pedidos del periodo (las reglas, en
//! `dominio/rendimiento.rs`).
//! DIN-04 y DIN-05 (fase 11) · Con `ver_valores`, el dinero de «Ahora mismo» y del periodo, por moneda
//! (`dominio/dinero.rs`). DIN-07 · La rentabilidad por producto, con `ver_pedidos` y `ver_valores`
//! (`dominio/rentabilidad.rs`).

use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nucleo::ErrorDeCampo;

use super::puertos::{Agregados, Duplicados};
use super::{CasosDeUso, ErrorReportes};
use crate::dominio::dinero::PedidosDeMoneda;
use crate::dominio::rendimiento::{CiudadConTransportadoras, LIMITE_CIUDADES_RENDIMIENTO, por_ciudad};
use crate::dominio::rentabilidad::Rentabilidad;
use crate::dominio::{Periodo, PorGrupo};

/// Hasta cuántos días de pedidos se ven a la vez en el tablero (dos años).
pub(crate) const MAXIMO_DIAS_TABLERO: i32 = 731;
/// Cuántos clientes con más de un pedido se listan; los demás solo se cuentan (como el sistema anterior).
pub(crate) const LIMITE_DUPLICADOS: u32 = 150;
/// Cuántas ciudades se muestran: las de más pedidos (como el sistema anterior).
pub(crate) const LIMITE_CIUDADES: usize = 60;

/// REP-01 · Cuántos pedidos hay ahora en cada grupo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableroAhora {
    /// El día de la empresa.
    pub(crate) hoy: Date,
    pub(crate) grupos: PorGrupo,
    /// DIN-05 · Con `ver_valores`: el dinero de cada moneda, por grupo.
    pub(crate) dinero: Option<Vec<PedidosDeMoneda>>,
}

/// REP-02 a REP-04 y CLI-03 · Los pedidos creados en el periodo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TableroDelPeriodo {
    pub(crate) hoy: Date,
    /// La zona de la empresa (para mostrar la hora de los pedidos duplicados).
    pub(crate) zona: TimeZone,
    pub(crate) periodo: Periodo,
    /// Sin `ver_valores`, `valor_entregado` va vacío.
    pub(crate) agregados: Agregados,
    pub(crate) duplicados: Duplicados,
    /// Quien pregunta ve los valores.
    pub(crate) valores: bool,
    /// DIN-04 · Con `ver_valores`: el dinero de cada moneda, por grupo.
    pub(crate) dinero: Option<Vec<PedidosDeMoneda>>,
}

/// DIN-07 · La rentabilidad por producto de los pedidos creados en el periodo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RentabilidadDelPeriodo {
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    pub(crate) rentabilidad: Rentabilidad,
}

/// ENV-10 · Cómo le fue a cada transportadora en cada ciudad con los pedidos creados en el periodo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RendimientoDelPeriodo {
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    /// Las de más despachos, hasta 60.
    pub(crate) ciudades: Vec<CiudadConTransportadoras>,
}

fn al_derecho(desde: Option<Date>, hasta: Option<Date>) -> Result<(), ErrorReportes> {
    match (desde, hasta) {
        (Some(d), Some(h)) if d > h => {
            Err(ErrorDeCampo::nuevo("desde", "La fecha inicial va antes de la final.").into())
        }
        _ => Ok(()),
    }
}

impl<C: Send> CasosDeUso<C> {
    /// REP-01 · «Ahora mismo»: los pedidos de cada grupo, de los creados entre `desde` y `hasta` (sin fechas, todos).
    pub(crate) async fn tablero_ahora(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<TableroAhora, ErrorReportes> {
        Self::exigir(actor, Permiso::VerPedidos)?;
        al_derecho(desde, hasta)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let hoy = self.momento(&mut c, empresa).await?.1.date();
        let grupos = self
            .repositorio
            .por_grupo(&mut c, empresa, desde, hasta, actor.tienda())
            .await?;
        let dinero = if actor.puede(Permiso::VerValores) {
            Some(
                self.repositorio
                    .por_moneda(&mut c, empresa, desde, hasta, actor.tienda())
                    .await?,
            )
        } else {
            None
        };
        self.transacciones.confirmar(c).await?;
        Ok(TableroAhora { hoy, grupos, dinero })
    }

    /// REP-02 a REP-04 y CLI-03 · Los pedidos creados en el periodo (sin fechas, los de hoy; hasta dos años).
    pub(crate) async fn tablero_del_periodo(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<TableroDelPeriodo, ErrorReportes> {
        Self::exigir(actor, Permiso::VerPedidos)?;
        al_derecho(desde, hasta)?;
        let valores = actor.puede(Permiso::VerValores);
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (zona, ahora) = self.momento(&mut c, empresa).await?;
        let hoy = ahora.date();
        let periodo = Periodo::nuevo(
            desde,
            hasta,
            hoy,
            MAXIMO_DIAS_TABLERO,
            "El periodo puede ser de hasta dos años.",
        )?;
        let mut agregados = self
            .repositorio
            .agregados(&mut c, empresa, periodo, actor.tienda())
            .await?;
        let duplicados = self
            .repositorio
            .duplicados(&mut c, empresa, periodo, LIMITE_DUPLICADOS, actor.tienda())
            .await?;
        let dinero = if valores {
            Some(
                self.repositorio
                    .por_moneda(
                        &mut c,
                        empresa,
                        Some(periodo.desde),
                        Some(periodo.hasta),
                        actor.tienda(),
                    )
                    .await?,
            )
        } else {
            None
        };
        self.transacciones.confirmar(c).await?;
        agregados.ciudades.truncate(LIMITE_CIUDADES);
        if !valores {
            agregados.valor_entregado.clear();
        }
        Ok(TableroDelPeriodo {
            hoy,
            zona,
            periodo,
            agregados,
            duplicados,
            valores,
            dinero,
        })
    }

    /// DIN-07 · La rentabilidad por producto de los pedidos creados en el periodo (sin fechas, los de hoy; hasta dos
    /// años). Pide `ver_pedidos` y `ver_valores`: es todo dinero.
    pub(crate) async fn rentabilidad(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<RentabilidadDelPeriodo, ErrorReportes> {
        Self::exigir(actor, Permiso::VerPedidos)?;
        Self::exigir(actor, Permiso::VerValores)?;
        al_derecho(desde, hasta)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let hoy = self.momento(&mut c, empresa).await?.1.date();
        let periodo = Periodo::nuevo(
            desde,
            hasta,
            hoy,
            MAXIMO_DIAS_TABLERO,
            "El periodo puede ser de hasta dos años.",
        )?;
        let filas = self
            .repositorio
            .rentabilidad(&mut c, empresa, periodo, actor.tienda())
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(RentabilidadDelPeriodo {
            hoy,
            periodo,
            rentabilidad: Rentabilidad::de(filas),
        })
    }

    /// ENV-10 · Cómo le fue a cada transportadora en cada ciudad con los pedidos creados en el periodo (sin
    /// fechas, los de hoy; hasta dos años).
    pub(crate) async fn rendimiento_de_transportadoras(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<RendimientoDelPeriodo, ErrorReportes> {
        Self::exigir(actor, Permiso::VerPedidos)?;
        al_derecho(desde, hasta)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let hoy = self.momento(&mut c, empresa).await?.1.date();
        let periodo = Periodo::nuevo(
            desde,
            hasta,
            hoy,
            MAXIMO_DIAS_TABLERO,
            "El periodo puede ser de hasta dos años.",
        )?;
        let cruces = self
            .repositorio
            .cruces(&mut c, empresa, periodo, actor.tienda())
            .await?;
        let tiempos = self
            .repositorio
            .tiempos_de_entrega(&mut c, empresa, periodo, actor.tienda())
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(RendimientoDelPeriodo {
            hoy,
            periodo,
            ciudades: por_ciudad(&cruces, &tiempos, LIMITE_CIUDADES_RENDIMIENTO),
        })
    }
}
