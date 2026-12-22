//! NOV-02 a NOV-05 · El análisis de novedades (fase 12): de los pedidos creados en el periodo que la transportadora ya
//! recogió, en la tienda de trabajo, cuántos pasaron por novedad en cada transportadora, por qué motivo, con o sin
//! solución, gestionados o no y cómo terminaron (las reglas, en `dominio/novedades.rs`). Pide `ver_pedidos`.

use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::Date;

use super::tablero::MAXIMO_DIAS_TABLERO;
use super::{CasosDeUso, ErrorReportes};
use crate::dominio::Periodo;
use crate::dominio::novedades::{Analisis, Filtro, analizar};

/// El análisis de novedades del periodo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AnalisisDeNovedades {
    /// El día de la empresa.
    pub(crate) hoy: Date,
    pub(crate) periodo: Periodo,
    pub(crate) analisis: Analisis,
}

impl<C: Send> CasosDeUso<C> {
    /// NOV-02 a NOV-05 · El análisis de los pedidos creados en el periodo (sin fechas, los de hoy; hasta dos años, como
    /// el tablero), con lo que se eligió en los filtros.
    pub(crate) async fn analisis_de_novedades(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
        filtro: Filtro,
    ) -> Result<AnalisisDeNovedades, ErrorReportes> {
        Self::exigir(actor, Permiso::VerPedidos)?;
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
        let conteos = self
            .repositorio
            .novedades(&mut c, empresa, periodo, actor.tienda())
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(AnalisisDeNovedades {
            hoy,
            periodo,
            analisis: analizar(&conteos.enviados, &conteos.pedidos, &conteos.motivos, &filtro),
        })
    }
}
