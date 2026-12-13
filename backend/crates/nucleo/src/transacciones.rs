//! Unidad de trabajo abstracta.
//!
//! Los casos de uso coordinan transacciones sin conocer la base de datos: dependen de
//! [`Transacciones<C>`], donde `C` es el contexto transaccional. En producción `C` es la unidad
//! de trabajo de PostgreSQL (`plataforma`), que además fija el [`Alcance`] para la seguridad por
//! filas; en las pruebas de casos de uso es `()`, con [`SinTransaccion`] y repositorios en memoria.

use std::fmt;

use async_trait::async_trait;

use crate::alcance::Alcance;
use crate::errores::ErrorPersistencia;

#[async_trait]
pub trait Transacciones<C: Send>: Send + Sync + fmt::Debug {
    /// Abre un contexto que solo ve los datos del alcance indicado.
    async fn iniciar(&self, alcance: Alcance) -> Result<C, ErrorPersistencia>;

    /// Confirma lo escrito. Si el contexto se descarta sin confirmar, todo se revierte.
    async fn confirmar(&self, contexto: C) -> Result<(), ErrorPersistencia>;
}

/// Transacciones vacías para pruebas en memoria (`C = ()`).
#[derive(Debug, Default, Clone, Copy)]
pub struct SinTransaccion;

#[async_trait]
impl Transacciones<()> for SinTransaccion {
    async fn iniciar(&self, _alcance: Alcance) -> Result<(), ErrorPersistencia> {
        Ok(())
    }

    async fn confirmar(&self, _contexto: ()) -> Result<(), ErrorPersistencia> {
        Ok(())
    }
}
