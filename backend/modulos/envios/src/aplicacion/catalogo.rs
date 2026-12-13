//! Lo que consulta cualquier persona con sesión: el catálogo de transportadoras y los municipios para
//! elegir una ciudad. Son compartidos por todas las empresas: corren con alcance global.

use nucleo::{Alcance, texto};

use super::puertos::MunicipioResumen;
use super::{CasosDeUso, ErrorEnvios, pais_o_inicial};
use crate::dominio::{Pais, Transportadora};

/// Cuántos municipios devuelve una búsqueda (es para sugerir mientras se escribe).
const MUNICIPIOS_POR_BUSQUEDA: i64 = 20;

impl<C: Send> CasosDeUso<C> {
    /// Catálogo de transportadoras de un país (antes, la lista de la pestaña «Transportadoras y
    /// oficinas»), por nombre. Sin país, las del país de las empresas mientras no se elige por cuenta
    /// de Dropi (fase 4).
    pub(crate) async fn transportadoras_del_pais(
        &self,
        pais: Option<&str>,
        incluir_inactivas: bool,
    ) -> Result<Vec<Transportadora>, ErrorEnvios> {
        let pais = pais_o_inicial(pais)?;
        self.transportadoras(Some(&pais), incluir_inactivas).await
    }

    /// Las de todos los países, por país y nombre: para elegir las de la empresa, que puede tener
    /// cuentas de Dropi en varios.
    pub(crate) async fn transportadoras_de_todos_los_paises(
        &self,
        incluir_inactivas: bool,
    ) -> Result<Vec<Transportadora>, ErrorEnvios> {
        self.transportadoras(None, incluir_inactivas).await
    }

    /// Por país y nombre. `pais`: solo las de ese país.
    pub(super) async fn transportadoras(
        &self,
        pais: Option<&Pais>,
        incluir_inactivas: bool,
    ) -> Result<Vec<Transportadora>, ErrorEnvios> {
        let mut c = self.transacciones.iniciar(Alcance::Global).await?;
        let lista = self
            .catalogo
            .transportadoras(&mut c, pais, incluir_inactivas)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    /// ENV-06 · Municipios cuyo nombre (o un alias) contiene el texto, para elegir una ciudad. Con
    /// menos de 2 letras no se busca.
    pub(crate) async fn buscar_municipios(&self, texto: &str) -> Result<Vec<MunicipioResumen>, ErrorEnvios> {
        let texto = texto::espacios_simples(texto);
        if texto.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let mut c = self.transacciones.iniciar(Alcance::Global).await?;
        let lista = self
            .catalogo
            .buscar_municipios(&mut c, &Pais::inicial(), &texto, MUNICIPIOS_POR_BUSQUEDA)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }
}
