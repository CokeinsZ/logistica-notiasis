//! CAL-05 · Las cifras reales para llenar la calculadora (fase 10): de los pedidos creados en el periodo, en cada
//! moneda, el % de confirmación y de entrega, el precio promedio y el flete promedio (las reglas, en
//! `dominio/calculadora.rs`). Pide `ver_pedidos`; el precio y el flete, además `ver_valores`. La calculadora misma
//! corre en el navegador: no necesita al servidor.

use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::Date;

use super::tablero::MAXIMO_DIAS_TABLERO;
use super::{CasosDeUso, ErrorReportes};
use crate::dominio::Periodo;
use crate::dominio::calculadora::{CifrasReales, cifras};

/// CAL-05 · Las cifras reales del periodo.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CifrasDeLaCalculadora {
    /// El día de la empresa.
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    /// Una por moneda, por su código. Sin `ver_valores`, sin precio ni flete.
    pub(crate) monedas: Vec<CifrasReales>,
    /// Quien pregunta ve los valores.
    pub(crate) valores: bool,
}

impl<C: Send> CasosDeUso<C> {
    /// CAL-05 · Las cifras reales de los pedidos creados en el periodo (sin fechas, los de hoy; hasta dos años, como
    /// el tablero).
    pub(crate) async fn cifras_de_la_calculadora(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<CifrasDeLaCalculadora, ErrorReportes> {
        Self::exigir(actor, Permiso::VerPedidos)?;
        let valores = actor.puede(Permiso::VerValores);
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
        let pedidos = self
            .repositorio
            .por_moneda(&mut c, empresa, periodo, actor.tienda())
            .await?;
        self.transacciones.confirmar(c).await?;
        let monedas = pedidos
            .iter()
            .map(|p| {
                let mut c = cifras(p);
                if !valores {
                    c.precio_promedio = None;
                    c.flete_promedio = None;
                }
                c
            })
            .collect();
        Ok(CifrasDeLaCalculadora {
            hoy,
            periodo,
            monedas,
            valores,
        })
    }
}
