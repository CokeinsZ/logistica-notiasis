//! Salud del proceso: `viva` (el proceso responde) y `lista` (además, la base de datos responde).

use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::configuracion::DIRECCION_HTTP_POR_DEFECTO;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// El proceso está vivo.
#[utoipa::path(get, path = "/api/salud/viva", tag = "salud",
    responses((status = 200, description = "El proceso responde", example = json!({"estado": "viva"}))))]
pub(crate) async fn viva() -> Json<Value> {
    Json(json!({ "estado": "viva" }))
}

/// El proceso puede atender: la base de datos responde.
#[utoipa::path(get, path = "/api/salud/lista", tag = "salud",
    responses(
        (status = 200, description = "Lista para atender", example = json!({"estado": "lista"})),
        (status = 503, description = "La base de datos no responde", example = json!({"estado": "sin_base_de_datos"}))
    ))]
pub(crate) async fn lista(State(pool): State<PgPool>) -> (StatusCode, Json<Value>) {
    match sqlx::query("SELECT 1").execute(&pool).await {
        Ok(_) => (StatusCode::OK, Json(json!({ "estado": "lista" }))),
        Err(error) => {
            tracing::warn!(error = %error, "la base de datos no responde");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "estado": "sin_base_de_datos" })),
            )
        }
    }
}

/// `notiasis salud`: consulta `/api/salud/viva` en el puerto local (para el *healthcheck* de Docker).
pub(crate) async fn verificar_desde_entorno() -> ExitCode {
    let puerto = std::env::var("NOTIASIS_HTTP_DIRECCION")
        .ok()
        .and_then(|d| d.parse::<SocketAddr>().ok())
        .map_or(DIRECCION_HTTP_POR_DEFECTO.port(), |d| d.port());
    match tokio::time::timeout(Duration::from_secs(3), consultar(puerto)).await {
        Ok(Ok(true)) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

/// ¿La API del puerto local responde `200` en `/api/salud/viva`?
async fn consultar(puerto: u16) -> std::io::Result<bool> {
    const ESPERADO: &[u8] = b"HTTP/1.1 200";
    let mut conexion = TcpStream::connect(("127.0.0.1", puerto)).await?;
    conexion
        .write_all(b"GET /api/salud/viva HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await?;
    // `read_exact`: la línea de estado puede llegar en más de un pedazo.
    let mut inicio = [0_u8; ESPERADO.len()];
    conexion.read_exact(&mut inicio).await?;
    Ok(inicio == ESPERADO)
}

#[cfg(test)]
mod pruebas {
    use tokio::net::TcpListener;

    use super::*;

    /// Un servidor de una sola respuesta, enviada en dos pedazos; devuelve su puerto.
    async fn servidor(respuesta: &'static [u8]) -> u16 {
        let oyente = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let puerto = oyente.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut conexion, _) = oyente.accept().await.unwrap();
            let mut peticion = [0_u8; 512];
            let _ = conexion.read(&mut peticion).await.unwrap();
            let (a, b) = respuesta.split_at(6);
            conexion.write_all(a).await.unwrap();
            conexion.flush().await.unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
            conexion.write_all(b).await.unwrap();
        });
        puerto
    }

    #[tokio::test]
    async fn la_verificacion_solo_acepta_un_200() {
        let sana = servidor(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n").await;
        assert!(consultar(sana).await.unwrap());
        let caida = servidor(b"HTTP/1.1 503 Service Unavailable\r\n\r\n").await;
        assert!(!consultar(caida).await.unwrap());
    }

    #[tokio::test]
    async fn sin_nadie_escuchando_la_verificacion_falla() {
        let puerto = {
            let oyente = TcpListener::bind("127.0.0.1:0").await.unwrap();
            oyente.local_addr().unwrap().port()
        };
        assert!(consultar(puerto).await.is_err());
    }
}
