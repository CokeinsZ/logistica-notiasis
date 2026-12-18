//! Fachada del módulo para los demás: avisar a personas y publicar cambios en vivo, dentro de su
//! transacción (si la acción se revierte, no hay aviso ni evento). `gestion` lee aquí las plantillas de
//! WhatsApp activas y las rellena con los datos de un pedido.

use std::fmt;
use std::sync::Mutex;

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::UnidadDeTrabajo;
use serde::Serialize;

pub use crate::dominio::plantilla::{
    CANTIDADES_CON_PRECIO, Contexto, DATOS, Grupo, VARIABLES, Variable, de_datos, linea_de_dato, rellenar,
};
pub use crate::infraestructura::postgres::{AvisosPg, EventosPg};

/// Tipos de aviso (los de `notificaciones.tipo_aviso`; `empresa_pendiente` quedó sin uso al quitar el
/// registro público de empresas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoAviso {
    MiembroPendiente,
    /// Una marca que Dropi no refleja después de la espera de los ajustes (GES-09).
    MarcaSinReflejar,
    /// Los programados de hoy (GES-12).
    ProgramadosHoy,
    General,
}

impl TipoAviso {
    pub const fn clave(self) -> &'static str {
        match self {
            Self::MiembroPendiente => "miembro_pendiente",
            Self::MarcaSinReflejar => "marca_sin_reflejar",
            Self::ProgramadosHoy => "programados_hoy",
            Self::General => "general",
        }
    }
}

/// Una plantilla de WhatsApp activa de la empresa (NOT-02 y NOT-03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlantillaActiva {
    pub id: i64,
    pub nombre: String,
    /// Para el aviso 1 o el 2; `None`, para cualquier momento.
    pub para_aviso: Option<u8>,
    /// `Some(true)`: solo si se espera anticipo; `Some(false)`: solo si no; `None`: en los dos casos.
    pub con_anticipo: Option<bool>,
    /// Los productos del catálogo (IDs) para cuyos pedidos sale; vacío, para cualquier producto.
    pub productos: Vec<i64>,
    /// Con variables (`{nombre}`…): se rellena con [`rellenar`]. Puede tener `{datos}`.
    pub mensaje: String,
    /// NOT-10 · Los datos que salen marcados para `{datos}` (claves de [`VARIABLES`]), en su orden.
    pub datos: Vec<String>,
}

/// Las plantillas activas de la empresa para un proceso (confirmar, una novedad u oficina), en el orden que eligió.
pub async fn plantillas_activas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    contexto: Contexto,
) -> Result<Vec<PlantillaActiva>, ErrorPersistencia> {
    let lista = crate::infraestructura::plantillas::lista(c, empresa, true, Some(contexto)).await?;
    Ok(lista
        .into_iter()
        .map(|p| PlantillaActiva {
            id: p.id,
            nombre: p.datos.nombre,
            para_aviso: p.datos.para_aviso,
            con_anticipo: p.datos.con_anticipo,
            productos: p.datos.productos,
            mensaje: p.datos.mensaje,
            datos: p.datos.datos,
        })
        .collect())
}

/// Un aviso para varias personas (una fila por persona). Con `clave`, no se repite para la misma
/// persona (p. ej. `miembro_pendiente:12:34`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoNuevo {
    /// `None`: aviso de plataforma (superadministradores).
    pub empresa: Option<IdEmpresa>,
    pub destinatarios: Vec<IdUsuario>,
    pub tipo: TipoAviso,
    pub titulo: String,
    pub detalle: Option<String>,
    /// Ruta de la app (empieza por `/`).
    pub enlace: Option<String>,
    pub clave: Option<String>,
}

#[async_trait]
pub trait Avisos<C: Send>: Send + Sync + fmt::Debug {
    async fn avisar(&self, contexto: &mut C, aviso: AvisoNuevo) -> Result<(), ErrorPersistencia>;
}

/// Un cambio que las pantallas abiertas de una empresa deben ver (p. ej. `miembros` cuando cambia
/// el equipo). Se entrega solo si la transacción se confirma (`pg_notify`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Evento {
    /// `None`: de plataforma (lo ven los superadministradores).
    pub empresa: Option<i64>,
    /// Qué cambió: el frontend invalida las consultas de ese tema.
    pub tema: &'static str,
}

#[async_trait]
pub trait Eventos<C: Send>: Send + Sync + fmt::Debug {
    async fn publicar(&self, contexto: &mut C, evento: Evento) -> Result<(), ErrorPersistencia>;
}

/// Avisos y eventos en memoria, para las pruebas de los casos de uso de otros módulos.
#[derive(Debug, Default)]
pub struct NotificacionesEnMemoria {
    avisos: Mutex<Vec<AvisoNuevo>>,
    eventos: Mutex<Vec<Evento>>,
}

impl NotificacionesEnMemoria {
    pub fn avisos(&self) -> Vec<AvisoNuevo> {
        self.avisos.lock().map(|a| a.clone()).unwrap_or_default()
    }

    pub fn temas(&self) -> Vec<&'static str> {
        self.eventos
            .lock()
            .map(|e| e.iter().map(|x| x.tema).collect())
            .unwrap_or_default()
    }
}

#[async_trait]
impl Avisos<()> for NotificacionesEnMemoria {
    async fn avisar(&self, _: &mut (), aviso: AvisoNuevo) -> Result<(), ErrorPersistencia> {
        self.avisos
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?
            .push(aviso);
        Ok(())
    }
}

#[async_trait]
impl Eventos<()> for NotificacionesEnMemoria {
    async fn publicar(&self, _: &mut (), evento: Evento) -> Result<(), ErrorPersistencia> {
        self.eventos
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?
            .push(evento);
        Ok(())
    }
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
            ("notificaciones/plantillas.csv", "notificaciones.plantilla", &[]),
            (
                "notificaciones/productos_de_plantillas.csv",
                "notificaciones.plantilla_producto",
                &[],
            ),
        ],
    )
    .await
}
