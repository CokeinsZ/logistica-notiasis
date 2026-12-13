//! Fachada del módulo para otros módulos: lo único que pueden usar de `configuracion`.
//!
//! `gestion` lee aquí los ajustes que usa: la zona horaria de la empresa (su «hoy»), el inicio del horario
//! de día, el monto del anticipo, la espera de la marca y qué alertas salen (GES-13, GES-14). `reportes` y
//! `cortes` leen solo la zona horaria ([`zona_horaria`]).

use jiff::civil::Time;
use jiff::tz::TimeZone;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::UnidadDeTrabajo;

/// Los ajustes de una empresa que usa la gestión: los guardados o, si la empresa no los ha cambiado, los de
/// omisión.
#[derive(Debug, Clone, PartialEq)]
pub struct AjustesDeGestion {
    /// La zona horaria de la empresa: define su «hoy» (Mi día, el día de cada gestión, los programados).
    pub zona: TimeZone,
    /// Desde cuándo se avisan los programados del día.
    pub horario_dia_inicio: Time,
    /// El anticipo que se pide, en la unidad menor de la moneda.
    pub monto_anticipo: i64,
    /// Cuántos minutos se espera a que Dropi refleje una marca antes de avisar (GES-09).
    pub minutos_espera_reflejo: u16,
    /// Mostrar la alerta de precio (GES-13).
    pub alerta_precio: bool,
    /// GES-14 · La dirección parece incompleta.
    pub alerta_direccion: bool,
    /// GES-14 · El cliente tiene otro pedido activo.
    pub alerta_otro_pedido: bool,
    /// GES-14 · El cliente tiene devoluciones o cancelados.
    pub alerta_historial_cliente: bool,
    /// GES-14 · El pedido trae [`cantidad_inusual`](Self::cantidad_inusual) unidades o más.
    pub alerta_cantidad: bool,
    /// Desde cuántas unidades es inusual (de 2 a 100).
    pub cantidad_inusual: u16,
}

pub async fn para_gestion(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<AjustesDeGestion, ErrorPersistencia> {
    crate::infraestructura::postgres::para_gestion(c, empresa).await
}

/// La zona horaria de la empresa (la de sus ajustes, o la de Colombia si no los ha cambiado): define su «hoy» y la
/// hora de sus cortes.
pub async fn zona_horaria(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<TimeZone, ErrorPersistencia> {
    Ok(crate::infraestructura::postgres::para_gestion(c, empresa)
        .await?
        .zona)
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
        &[("configuracion/ajustes.csv", "configuracion.ajustes", &[])],
    )
    .await
}
