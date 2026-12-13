//! Los trabajos de `dropi` en la cola del worker: una vuelta de sincronización de una cuenta y la prueba de
//! su token. La carga es `{"cuenta": id}` y el trabajo trae la empresa.

use std::sync::Arc;

use async_trait::async_trait;
use nucleo::IdEmpresa;
use trabajos::{Manejador, TrabajoTomado};

use super::sincronizador::Sincronizador;
use crate::aplicacion::{TRABAJO_PROBAR, TRABAJO_SINCRONIZAR};

fn cuenta_y_empresa(trabajo: &TrabajoTomado) -> Result<(IdEmpresa, i64), String> {
    let empresa = trabajo.empresa.ok_or("el trabajo no trae empresa")?;
    let cuenta = trabajo
        .carga
        .get("cuenta")
        .and_then(serde_json::Value::as_i64)
        .ok_or("la carga no trae la cuenta")?;
    Ok((empresa, cuenta))
}

#[derive(Debug)]
pub(crate) struct Sincronizar(pub(crate) Arc<Sincronizador>);

#[async_trait]
impl Manejador for Sincronizar {
    fn tipo(&self) -> &'static str {
        TRABAJO_SINCRONIZAR
    }

    async fn ejecutar(&self, trabajo: &TrabajoTomado) -> Result<(), String> {
        let (empresa, cuenta) = cuenta_y_empresa(trabajo)?;
        let solicitada = trabajo
            .carga
            .get("solicitada")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        self.0
            .sincronizar(empresa, cuenta, solicitada)
            .await
            .map_err(|e| e.to_string())
    }
}

#[derive(Debug)]
pub(crate) struct Probar(pub(crate) Arc<Sincronizador>);

#[async_trait]
impl Manejador for Probar {
    fn tipo(&self) -> &'static str {
        TRABAJO_PROBAR
    }

    async fn ejecutar(&self, trabajo: &TrabajoTomado) -> Result<(), String> {
        let (empresa, cuenta) = cuenta_y_empresa(trabajo)?;
        self.0.probar(empresa, cuenta).await.map_err(|e| e.to_string())
    }
}
