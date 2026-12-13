//! Logs estructurados con `tracing`. Nunca se registran datos personales de clientes ni secretos.

use tracing_subscriber::EnvFilter;

use crate::configuracion::FormatoLogs;

/// Filtro por defecto si `RUST_LOG` no está definida, está vacía o no se entiende.
const FILTRO: &str = "info,sqlx=warn,tower_http=info";

/// Docker Compose pasa `RUST_LOG=` (vacía) cuando no se define en `.env`: un filtro vacío solo dejaría
/// ver los errores, así que vacía cuenta como no definida.
fn filtro(rust_log: Option<String>) -> EnvFilter {
    rust_log
        .filter(|valor| !valor.trim().is_empty())
        .and_then(|valor| EnvFilter::try_new(valor).ok())
        .unwrap_or_else(|| EnvFilter::new(FILTRO))
}

/// Inicia los logs. Si ya estaban iniciados (p. ej. en pruebas), no hace nada.
pub fn iniciar(formato: FormatoLogs) {
    let base = tracing_subscriber::fmt()
        .with_env_filter(filtro(std::env::var("RUST_LOG").ok()))
        .with_target(false);
    let _ = match formato {
        FormatoLogs::Json => base.json().flatten_event(true).try_init(),
        FormatoLogs::Texto => base.try_init(),
    };
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_rust_log_vacio_o_invalido_usa_el_filtro_por_omision() {
        let por_omision = EnvFilter::new(FILTRO).to_string();
        assert_eq!(filtro(None).to_string(), por_omision);
        assert_eq!(filtro(Some(String::new())).to_string(), por_omision);
        assert_eq!(filtro(Some("  ".into())).to_string(), por_omision);
        assert_eq!(filtro(Some("debug".into())).to_string(), "debug");
    }
}
