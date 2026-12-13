//! Fachada del módulo para la raíz de composición: lo único que se puede usar de `gestion`.
//!
//! - [`atribuir`]: `app` la llama cuando `pedidos` registra salidas de pendiente (GES-08), en la transacción
//!   de la sincronización.
//! - [`avisar`]: el trabajo del worker que avisa las marcas que Dropi no refleja y los programados del día
//!   (GES-09 y GES-12).
//! - [`Equipo`]: lo que `gestion` necesita saber de la empresa y sus personas (lo implementa `app` con
//!   `empresas`: este módulo no lee sus tablas).
//! - [`borrar_de_pedidos`] y [`comprobantes_en_uso`]: la retención de 3 meses (`notiasis borrar-pedidos-viejos`).

use std::collections::HashMap;
use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use pedidos::api::SalidaDePendiente;
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{RepositorioAsignacion, Salida};
use crate::aplicacion::{atribucion, avisos};
use crate::infraestructura::asignacion::AsignacionPg;
use crate::infraestructura::otros_modulos::OtrosModulosPg;
use crate::infraestructura::postgres::GestionPg;

/// Las personas de la empresa, como las necesita la gestión.
#[async_trait]
pub trait Equipo<C: Send>: Send + Sync + fmt::Debug {
    /// El nombre visible de unas personas de la empresa (también de las que ya salieron: sus gestiones siguen
    /// en la historia).
    async fn nombres(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia>;

    /// Quienes confirman: las personas activas con `gestionar_pedidos` que no son administradores, por nombre
    /// (el «Ver a» de Mi día, GES-03).
    async fn quienes_gestionan(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia>;

    /// El nombre de la empresa: el de `{tienda}` en los mensajes de un pedido que no trae el de su tienda.
    async fn nombre_de_la_empresa(&self, c: &mut C, empresa: IdEmpresa) -> Result<String, ErrorPersistencia>;
}

/// GES-08 · Atribuye cada salida de pendiente a la última marca del pedido (o «sin marcar»), en la
/// transacción de quien registró las salidas. Lo que sale de pendiente ya no es de nadie: se quitan sus asignaciones
/// (toma, reparto o a mano).
pub async fn atribuir(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    salidas: &[SalidaDePendiente],
) -> Result<(), ErrorPersistencia> {
    let salidas: Vec<Salida> = salidas
        .iter()
        .map(|s| Salida {
            historial: s.historial,
            pedido: s.pedido,
            grupo: s.grupo.clone(),
            ocurrido_en: s.ocurrido_en,
        })
        .collect();
    atribucion::atribuir_salidas(&GestionPg, &OtrosModulosPg, c, empresa, &salidas).await?;
    let pedidos: Vec<i64> = salidas.iter().map(|s| s.pedido).collect();
    AsignacionPg.quitar(c, empresa, &pedidos).await?;
    Ok(())
}

/// GES-09 y GES-12 · Avisa a cada quien sus marcas que Dropi no refleja después de la espera de los ajustes, y
/// desde el inicio del horario de día, sus programados de hoy. Cada aviso sale una sola vez. Devuelve cuántas
/// personas recibieron avisos.
pub async fn avisar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ahora: Timestamp,
) -> Result<u32, ErrorPersistencia> {
    avisos::avisar(
        &GestionPg,
        &OtrosModulosPg,
        &notificaciones::api::AvisosPg,
        c,
        empresa,
        ahora,
    )
    .await
}

/// Cuántas gestiones (sin las anuladas) se hicieron desde `desde`, por empresa: la actividad del panel de operación
/// (OPS-03, alcance `Plataforma`). Las empresas sin gestiones no aparecen.
pub async fn hechas_por_empresa(
    c: &mut UnidadDeTrabajo,
    desde: jiff::civil::Date,
) -> Result<HashMap<IdEmpresa, i64>, ErrorPersistencia> {
    let filas: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT empresa_id, count(*) FROM gestion.gestion \
         WHERE fecha_operacion >= $1 AND anulada_en IS NULL GROUP BY empresa_id",
    )
    .bind(jiff_sqlx::ToSqlx::to_sqlx(desde))
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().map(|(e, n)| (IdEmpresa::nuevo(e), n)).collect())
}

/// Lo que se borró de gestión con los pedidos de más de 3 meses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GestionBorrada {
    /// También las anuladas.
    pub gestiones: u64,
    /// También las borradas.
    pub notas: u64,
    /// También los anulados.
    pub anticipos: u64,
    /// Los comprobantes de esos anticipos (los borra `archivos`).
    pub comprobantes: Vec<i64>,
}

/// Retención · Borra todo lo de gestión de esos pedidos (gestiones, notas con sus etiquetas, atribuciones y
/// anticipos), antes de que `pedidos` los borre.
pub async fn borrar_de_pedidos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<GestionBorrada, ErrorPersistencia> {
    crate::infraestructura::retencion::borrar_de_pedidos(c, empresa, pedidos).await
}

/// Retención · Los archivos que usa algún anticipo de la empresa (no se borran aunque sean viejos).
pub async fn comprobantes_en_uso(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<i64>, ErrorPersistencia> {
    crate::infraestructura::retencion::comprobantes_en_uso(c, empresa).await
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
            ("gestion/motivos.csv", "gestion.motivo", &[]),
            ("gestion/etiquetas.csv", "gestion.etiqueta", &[]),
            ("gestion/gestiones.csv", "gestion.gestion", &[]),
            ("gestion/notas.csv", "gestion.nota", &[]),
            ("gestion/etiquetas_de_notas.csv", "gestion.nota_etiqueta", &[]),
            ("gestion/atribuciones.csv", "gestion.atribucion", &[]),
            ("gestion/anticipos.csv", "gestion.anticipo", &[]),
            ("gestion/carteras.csv", "gestion.cartera", &[]),
            ("gestion/asignaciones.csv", "gestion.asignacion", &[]),
        ],
    )
    .await
}
