//! Las tiendas de la empresa: una por cuenta de Dropi (sus fuentes de pedidos). La persona elige con cuál trabaja
//! en el encabezado y la app la manda en `X-Notiasis-Tienda`; sin ella, todas.

use axum::Json;
use axum::extract::State;
use plataforma::http::{ConEmpresa, ErrorHttp};
use serde::Serialize;
use utoipa::ToSchema;

use super::Estado;
use crate::aplicacion::puertos::Tienda;

/// Una tienda de la empresa (una cuenta de Dropi).
#[derive(Serialize, ToSchema)]
pub(crate) struct TiendaRespuesta {
    /// Va en `X-Notiasis-Tienda` para trabajar solo con ella.
    id: i64,
    /// El nombre de la cuenta de Dropi.
    #[schema(example = "Tienda Colombia")]
    nombre: String,
    /// ISO 3166-1 alfa-2.
    #[schema(example = "CO")]
    pais: String,
}

impl From<Tienda> for TiendaRespuesta {
    fn from(t: Tienda) -> Self {
        Self {
            id: t.id,
            nombre: t.nombre,
            pais: t.pais,
        }
    }
}

/// Las tiendas de la empresa, por país y nombre, para elegir con cuál se trabaja. Con una tienda en
/// `X-Notiasis-Tienda`, Mi día, «Por pasar a Dropi», «Novedades y oficina», el reparto, los pedidos (búsqueda, listas
/// y descargas), los productos sin catálogo, el tablero, el desempeño, los cortes y la sincronización muestran solo lo
/// de esa tienda. Cualquier miembro las ve.
#[utoipa::path(get, path = "/tiendas", tag = "pedidos",
    responses((status = 200, description = "Correcto", body = [TiendaRespuesta])))]
pub(crate) async fn tiendas(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<TiendaRespuesta>>, ErrorHttp> {
    let tiendas = casos.tiendas(&actor).await?;
    Ok(Json(tiendas.into_iter().map(Into::into).collect()))
}
