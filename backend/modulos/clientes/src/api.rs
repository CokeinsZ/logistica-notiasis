//! Fachada del módulo para otros módulos: lo único que pueden usar de `clientes`.
//!
//! `pedidos` reconoce a los clientes ([`identificar`]); `gestion` lee sus celulares y sus marcas para las alertas
//! ([`marcas_vigentes`], GES-14); `app` borra los que se quedan sin pedidos ([`borrar`]) y le da al módulo los
//! nombres del equipo ([`Equipo`]).

use std::collections::HashMap;
use std::fmt;

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, Telefono};
use plataforma::base_datos::UnidadDeTrabajo;

pub use crate::dominio::marca::TipoDeMarca;

/// Las personas de la empresa, como las necesitan las marcas (quién la puso).
#[async_trait]
pub trait Equipo<C: Send>: Send + Sync + fmt::Debug {
    /// El nombre visible de unas personas de la empresa (también de las que ya salieron).
    async fn nombres(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia>;
}

/// CLI-04 · Una marca vigente, para la alerta de «cliente marcado» (GES-14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarcaVigente {
    pub tipo: TipoDeMarca,
    pub motivo: String,
}

/// Las marcas vigentes de unos clientes de la empresa, en el orden de los tipos. Los que no tienen no aparecen.
pub async fn marcas_vigentes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    clientes: &[i64],
) -> Result<HashMap<i64, Vec<MarcaVigente>>, ErrorPersistencia> {
    use crate::aplicacion::puertos::Marcas;
    let mut mapa: HashMap<i64, Vec<MarcaVigente>> = HashMap::new();
    for m in crate::infraestructura::postgres::MarcasPg
        .vigentes(c, empresa, clientes)
        .await?
    {
        mapa.entry(m.cliente).or_default().push(MarcaVigente {
            tipo: m.datos.tipo,
            motivo: m.datos.motivo,
        });
    }
    Ok(mapa)
}

/// Largo máximo del nombre guardado (el resto se corta).
pub const LARGO_NOMBRE: usize = 200;

/// CLI-01 · Reconoce a los clientes de unos pedidos por su celular, dentro de la empresa y de la
/// transacción de quien llama (la sincronización): crea los que no existían y les deja el nombre con
/// que llegaron. Si un celular viene dos veces, gana el último nombre. Devuelve el ID de cada celular.
pub async fn identificar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    clientes: &[(Telefono, String)],
) -> Result<HashMap<Telefono, i64>, ErrorPersistencia> {
    crate::infraestructura::postgres::identificar(c, empresa, clientes).await
}

/// El celular de unos clientes de la empresa (con el prefijo de su país), para escribirles por WhatsApp
/// (NOT-02). Los anonimizados y los que no son de la empresa no aparecen.
pub async fn celulares(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<HashMap<i64, Telefono>, ErrorPersistencia> {
    crate::infraestructura::postgres::celulares(c, empresa, ids).await
}

/// Retención de 3 meses · Borra esos clientes de la empresa, con sus marcas: los que se quedaron sin pedidos al
/// borrar los viejos (los elige `pedidos`). Devuelve cuántos borró.
pub async fn borrar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<u64, ErrorPersistencia> {
    crate::infraestructura::postgres::borrar(c, empresa, ids).await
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
            ("clientes/clientes.csv", "clientes.cliente", &[]),
            ("clientes/marcas.csv", "clientes.marca", &[]),
        ],
    )
    .await
}
