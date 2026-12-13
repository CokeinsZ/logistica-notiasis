//! Fachada del módulo para la raíz de composición y el worker: lo único que se puede usar de `cortes`.
//!
//! - [`Equipo`]: lo que `cortes` necesita saber de las personas de la empresa (lo implementa `app` con
//!   `empresas`: este módulo no lee sus tablas).
//! - [`tomar_programados`]: COR-01, lo llama el worker cada minuto, empresa por empresa.
//! - [`sembrar_horas`]: las horas de omisión de una empresa nueva.

use std::collections::HashMap;
use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use notificaciones::api::EventosPg;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::UnidadDeTrabajo;

use crate::aplicacion::toma;
use crate::dominio::Horas;
use crate::infraestructura::otros_modulos::AjustesPg;
use crate::infraestructura::postgres::CortesPg;

/// Las personas de la empresa, como las necesitan los cortes.
#[async_trait]
pub trait Equipo<C: Send>: Send + Sync + fmt::Debug {
    /// El nombre visible de unas personas de la empresa (también de las que ya salieron).
    async fn nombres(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia>;

    /// Quienes confirman: las personas activas con `gestionar_pedidos` que no son administradores. Tienen su fila
    /// en el corte de gestión aunque no hayan registrado nada (como en el sistema anterior).
    async fn quienes_gestionan(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia>;
}

/// COR-01 · Toma los cortes programados que tocan en la empresa (a lo sumo uno por tipo: la última hora que ya
/// pasó, si no se ha tomado). Va en la transacción del llamador, con el alcance de sistema de la empresa. Devuelve
/// cuántos cortes tomó.
pub async fn tomar_programados(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ahora: Timestamp,
    equipo: &dyn Equipo<UnidadDeTrabajo>,
) -> Result<u32, ErrorPersistencia> {
    toma::tomar_programados(&CortesPg, &AjustesPg, equipo, &EventosPg, c, empresa, ahora).await
}

/// CFG-02 · Las horas de omisión de una empresa nueva (las del sistema anterior): gestión a las 08:00, 12:00 y
/// 18:00; plataforma a las 08:00, 12:00, 18:00 y 23:55.
pub async fn sembrar_horas(c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<(), ErrorPersistencia> {
    use crate::aplicacion::puertos::RepositorioCortes;
    CortesPg.guardar_horas(c, empresa, &Horas::de_omision()).await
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
            ("cortes/horas.csv", "cortes.hora_programada", &[]),
            ("cortes/cortes.csv", "cortes.corte", &[]),
            ("cortes/cortes_por_persona.csv", "cortes.corte_persona", &[]),
        ],
    )
    .await
}
