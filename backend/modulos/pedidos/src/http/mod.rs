//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traducen entre HTTP y los
//! casos de uso: sin reglas de negocio.
//!
//! - `pedidos`: búsqueda y ficha (PED-07), listas por grupos y fechas (PED-10) y su descarga (PED-11), y
//!   productos que llegan sin catálogo (PED-09).
//! - `estados`: los estados de Dropi y su grupo (PED-04).
//! - `motivos`: los motivos de novedad y sus reglas (NOV-01).
//! - `tiendas`: las tiendas de la empresa (sus fuentes, una por cuenta de Dropi), para elegir la de trabajo.
//!
//! Los datos del cliente salen solo con `ver_clientes` y los montos solo con `ver_valores` (si no, `null`). La
//! búsqueda, las listas, sus descargas y los productos sin catálogo son de la tienda de trabajo
//! (`X-Notiasis-Tienda`), si se eligió una.

mod estados;
mod motivos;
mod pedidos;
mod tiendas;

use std::sync::Arc;

use plataforma::base_datos::UnidadDeTrabajo;
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::CasosDeUso;
use crate::dominio::Grupo;

type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda sin
/// documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de una misma
/// ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(pedidos::buscar_pedidos))
        .routes(routes!(pedidos::exportar_pedidos_csv))
        .routes(routes!(pedidos::exportar_pedidos_xlsx))
        .routes(routes!(pedidos::ficha_de_pedido))
        .routes(routes!(pedidos::productos_sin_catalogo))
        .routes(routes!(estados::estados_dropi))
        .routes(routes!(estados::asignar_grupo_a_estado))
        .routes(routes!(
            motivos::motivos_de_novedad,
            motivos::crear_motivo_de_novedad
        ))
        .routes(routes!(
            motivos::editar_motivo_de_novedad,
            motivos::borrar_motivo_de_novedad
        ))
        .routes(routes!(motivos::ordenar_motivos_de_novedad))
        .routes(routes!(motivos::textos_sin_motivo))
        .routes(routes!(tiendas::tiendas))
}

#[derive(OpenApi)]
#[openapi(tags((name = "pedidos", description = "Pedidos de cada empresa: estados y su grupo, historial, líneas y búsqueda")))]
struct Documentacion;

/// El grupo de un estado: lo que la plataforma entiende de él (tablero, listas y Mi día).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GrupoEstado {
    PendienteConfirmacion,
    Cancelado,
    PorDespachar,
    EnCamino,
    EnOficina,
    Novedad,
    Entregado,
    Devolucion,
    IndemnizadoPerdido,
    SinEstado,
}

impl From<Grupo> for GrupoEstado {
    fn from(g: Grupo) -> Self {
        match g {
            Grupo::PendienteConfirmacion => Self::PendienteConfirmacion,
            Grupo::Cancelado => Self::Cancelado,
            Grupo::PorDespachar => Self::PorDespachar,
            Grupo::EnCamino => Self::EnCamino,
            Grupo::EnOficina => Self::EnOficina,
            Grupo::Novedad => Self::Novedad,
            Grupo::Entregado => Self::Entregado,
            Grupo::Devolucion => Self::Devolucion,
            Grupo::IndemnizadoPerdido => Self::IndemnizadoPerdido,
            Grupo::SinEstado => Self::SinEstado,
        }
    }
}

impl From<GrupoEstado> for Grupo {
    fn from(g: GrupoEstado) -> Self {
        match g {
            GrupoEstado::PendienteConfirmacion => Self::PendienteConfirmacion,
            GrupoEstado::Cancelado => Self::Cancelado,
            GrupoEstado::PorDespachar => Self::PorDespachar,
            GrupoEstado::EnCamino => Self::EnCamino,
            GrupoEstado::EnOficina => Self::EnOficina,
            GrupoEstado::Novedad => Self::Novedad,
            GrupoEstado::Entregado => Self::Entregado,
            GrupoEstado::Devolucion => Self::Devolucion,
            GrupoEstado::IndemnizadoPerdido => Self::IndemnizadoPerdido,
            GrupoEstado::SinEstado => Self::SinEstado,
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_grupo_viaja_con_la_clave_de_la_base() {
        for grupo in Grupo::TODOS {
            let dto = GrupoEstado::from(grupo);
            assert_eq!(
                serde_json::to_value(dto).unwrap(),
                serde_json::json!(grupo.clave())
            );
            assert_eq!(Grupo::from(dto), grupo);
        }
    }
}
