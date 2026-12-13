//! Central de cambios en vivo: una conexión `LISTEN notiasis_eventos` (con reconexión) que reparte cada
//! evento a las conexiones SSE abiertas. Cada conexión se queda solo con los de su empresa.

use std::time::Duration;

use serde::Deserialize;
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::broadcast;

use super::postgres::CANAL;

/// Tema que pide a las pantallas recargar todo.
pub const TEMA_TODO: &str = "todo";

/// Un evento recibido de PostgreSQL.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EventoRecibido {
    pub empresa: Option<i64>,
    pub tema: String,
}

impl EventoRecibido {
    /// Tras perder la escucha se pudieron perder cambios: todas las pantallas recargan todo.
    fn recargar_todo() -> Self {
        Self {
            empresa: None,
            tema: TEMA_TODO.into(),
        }
    }

    /// ¿Le llega a una conexión de la empresa? Los suyos y el aviso de recargar todo.
    pub fn es_para(&self, empresa: i64) -> bool {
        match self.empresa {
            Some(de) => de == empresa,
            None => self.tema == TEMA_TODO,
        }
    }
}

/// Reparte los eventos a quien esté suscrito. Si no hay nadie escuchando, se descartan.
#[derive(Debug, Clone)]
pub struct CentralDeEventos {
    emisor: broadcast::Sender<EventoRecibido>,
}

impl CentralDeEventos {
    /// Central sin conexión a la base (pruebas): solo reparte lo que se le entregue con [`Self::entregar`].
    pub fn vacia() -> Self {
        let (emisor, _) = broadcast::channel(256);
        Self { emisor }
    }

    /// Inicia la escucha de `notiasis_eventos` en segundo plano.
    pub fn iniciar(pool: PgPool) -> Self {
        let central = Self::vacia();
        let emisor = central.emisor.clone();
        tokio::spawn(async move {
            let mut es_reconexion = false;
            loop {
                if let Err(error) = escuchar(&pool, &emisor, es_reconexion).await {
                    tracing::warn!(error = %error, "se perdió la escucha de cambios en vivo; reintento en 2 s");
                }
                es_reconexion = true;
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
        central
    }

    pub fn suscribir(&self) -> broadcast::Receiver<EventoRecibido> {
        self.emisor.subscribe()
    }

    /// Entrega un evento a los suscriptores (pruebas).
    pub fn entregar(&self, evento: EventoRecibido) {
        let _ = self.emisor.send(evento);
    }
}

async fn escuchar(
    pool: &PgPool,
    emisor: &broadcast::Sender<EventoRecibido>,
    es_reconexion: bool,
) -> Result<(), sqlx::Error> {
    let mut oyente = PgListener::connect_with(pool).await?;
    oyente.listen(CANAL).await?;
    tracing::info!("escuchando cambios en vivo");
    if es_reconexion {
        let _ = emisor.send(EventoRecibido::recargar_todo());
    }
    loop {
        let notificacion = oyente.recv().await?;
        match serde_json::from_str::<EventoRecibido>(notificacion.payload()) {
            Ok(evento) => {
                let _ = emisor.send(evento);
            }
            Err(error) => tracing::warn!(error = %error, "evento en vivo ilegible"),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn evento(empresa: Option<i64>, tema: &str) -> EventoRecibido {
        EventoRecibido {
            empresa,
            tema: tema.into(),
        }
    }

    #[test]
    fn a_cada_empresa_le_llegan_los_suyos_y_el_aviso_de_recargar_todo() {
        assert!(evento(Some(1), "miembros").es_para(1));
        assert!(!evento(Some(2), "miembros").es_para(1));
        assert!(!evento(None, "empresas").es_para(1), "los de la plataforma no");
        assert!(EventoRecibido::recargar_todo().es_para(1));
    }
}
