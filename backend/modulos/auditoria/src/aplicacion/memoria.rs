//! Auditoría en memoria, para las pruebas de los casos de uso de los demás módulos.

use std::sync::Mutex;

use async_trait::async_trait;
use nucleo::ErrorPersistencia;

use super::puertos::Auditar;
use crate::dominio::EntradaAuditoria;

#[derive(Debug, Default)]
pub struct AuditoriaEnMemoria {
    entradas: Mutex<Vec<EntradaAuditoria>>,
}

impl AuditoriaEnMemoria {
    /// Acciones registradas, en orden.
    pub fn acciones(&self) -> Vec<&'static str> {
        self.entradas
            .lock()
            .map(|e| e.iter().map(|x| x.accion).collect())
            .unwrap_or_default()
    }

    pub fn entradas(&self) -> Vec<EntradaAuditoria> {
        self.entradas.lock().map(|e| e.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl Auditar<()> for AuditoriaEnMemoria {
    async fn registrar(&self, _: &mut (), entrada: EntradaAuditoria) -> Result<(), ErrorPersistencia> {
        self.entradas
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?
            .push(entrada);
        Ok(())
    }
}
