//! El cliente de la API de integraciones de Dropi (solo lectura: nunca confirma ni cambia pedidos). Todo lo
//! que se sabe de esa API está en `docs/diseno/integracion-dropi.md`:
//!
//! - `GET /integrations/orders/myorders` con `dropi-integration-key`; páginas de hasta 100, filtros por día
//!   (`from` y `until` incluidos) y orden ascendente.
//! - Los errores pueden llegar con HTTP 200 y `isSuccess: false`: se valida siempre.
//! - `401 Access denied`: el token no sirve (revocado o inválido).
//! - Ante un 429, un 5xx o sin respuesta, reintenta tras 20, 40, 60 y 90 s, o lo que pida `Retry-After`
//!   (hasta 90 s). Cada intento pasa por el [`Limitador`].
//!
//! El token va solo en la cabecera: no aparece en la URL, en los errores ni en los logs.

use std::fmt;
use std::time::Duration;

use jiff::civil::Date;
use reqwest::StatusCode;
use reqwest::header::{ACCEPT, HeaderMap, RETRY_AFTER};
use serde_json::Value;

use super::limitador::Limitador;
use crate::dominio::limite::Senales;
use crate::dominio::recorrido::TAMANO_DE_PAGINA;

const RUTA_PEDIDOS: &str = "/integrations/orders/myorders";
const TIEMPO_MAXIMO: Duration = Duration::from_secs(60);
const TIEMPO_DE_CONEXION: Duration = Duration::from_secs(10);

/// Por qué fecha filtra una lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FechaDe {
    Creacion,
    CambioDeEstado,
}

impl FechaDe {
    const fn clave(self) -> &'static str {
        match self {
            Self::Creacion => "FECHA DE CREADO",
            Self::CambioDeEstado => "FECHA DE CAMBIO DE ESTATUS",
        }
    }
}

/// Un filtro de la lista de pedidos: días (incluidos), por qué fecha y, si se quiere, un estado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Filtro {
    pub(crate) desde: Date,
    pub(crate) hasta: Date,
    pub(crate) fecha_de: FechaDe,
    pub(crate) estado: Option<&'static str>,
}

impl Filtro {
    pub(crate) fn creados(dia: Date) -> Self {
        Self {
            desde: dia,
            hasta: dia,
            fecha_de: FechaDe::Creacion,
            estado: None,
        }
    }

    pub(crate) fn con_cambio_de_estado(dia: Date) -> Self {
        Self {
            fecha_de: FechaDe::CambioDeEstado,
            ..Self::creados(dia)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ErrorDropi {
    #[error("Dropi rechazó el token (401): genera uno nuevo en Dropi y pégalo en la cuenta")]
    TokenRechazado,
    #[error("Dropi respondió con un error ({estado}): {mensaje}")]
    Respuesta { estado: u16, mensaje: String },
    #[error("Dropi no responde: {0}")]
    SinRespuesta(String),
}

/// Las esperas entre reintentos. Las pruebas usan unas cortas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reintentos {
    /// Una por reintento: cuántos hay y cuánto espera cada uno si Dropi no dice `Retry-After`.
    pub esperas: Vec<Duration>,
    /// Lo más que se espera aunque `Retry-After` pida más.
    pub maxima: Duration,
}

impl Default for Reintentos {
    fn default() -> Self {
        Self {
            esperas: [20, 40, 60, 90].map(Duration::from_secs).to_vec(),
            maxima: Duration::from_secs(90),
        }
    }
}

pub struct ClienteDropi {
    http: reqwest::Client,
    reintentos: Reintentos,
    /// Una URL para todas las cuentas (el simulador, en desarrollo y pruebas); si no, la del país de cada una.
    url_forzada: Option<String>,
}

impl fmt::Debug for ClienteDropi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClienteDropi")
            .field("url_forzada", &self.url_forzada)
            .finish_non_exhaustive()
    }
}

impl ClienteDropi {
    pub fn nuevo(url_forzada: Option<String>, reintentos: Reintentos) -> Result<Self, String> {
        // TLS con rustls y ring, el mismo que cifra los tokens. rustls lo marca obsoleto porque ring no trae
        // intercambio de claves poscuántico; el otro proveedor (aws-lc-rs) compila C. Si rustls deja de
        // traer ring, se cambia aquí. Si ya estaba instalado, no pasa nada.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .user_agent("notiasis-logistica")
            .connect_timeout(TIEMPO_DE_CONEXION)
            .timeout(TIEMPO_MAXIMO)
            .build()
            .map_err(|e| format!("no se pudo crear el cliente HTTP: {e}"))?;
        Ok(Self {
            http,
            reintentos,
            url_forzada: url_forzada.map(|u| u.trim_end_matches('/').to_owned()),
        })
    }

    /// Las peticiones de una cuenta. `url_del_pais`: la de su país (`dropi.pais.url_api`).
    pub(crate) fn conexion<'a>(
        &'a self,
        limitador: &'a Limitador,
        cuenta: i64,
        url_del_pais: &str,
        token: String,
    ) -> Conexion<'a> {
        let base = self
            .url_forzada
            .clone()
            .unwrap_or_else(|| url_del_pais.trim_end_matches('/').to_owned());
        Conexion {
            cliente: self,
            limitador,
            cuenta,
            base,
            token,
            peticiones: 0,
            esperas_por_limite: 0,
        }
    }
}

/// Las peticiones de una cuenta durante una vuelta, con su cuenta de peticiones y esperas.
pub(crate) struct Conexion<'a> {
    cliente: &'a ClienteDropi,
    limitador: &'a Limitador,
    cuenta: i64,
    base: String,
    token: String,
    pub(crate) peticiones: u32,
    pub(crate) esperas_por_limite: u32,
}

impl fmt::Debug for Conexion<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conexion")
            .field("cuenta", &self.cuenta)
            .field("peticiones", &self.peticiones)
            .finish_non_exhaustive()
    }
}

/// Lo que dice Dropi de su límite en las cabeceras.
fn senales(estado: StatusCode, cabeceras: &HeaderMap) -> Senales {
    let numero = |nombre: &str| {
        cabeceras
            .get(nombre)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
    };
    Senales {
        restantes: numero("x-ratelimit-remaining").and_then(|n| u32::try_from(n).ok()),
        reintentar_en: numero(RETRY_AFTER.as_str()).map(Duration::from_secs),
        limitada: estado == StatusCode::TOO_MANY_REQUESTS,
    }
}

/// El mensaje de error de una respuesta de Dropi (`error` o `message`), corto.
fn mensaje(cuerpo: &Value) -> String {
    ["error", "message"]
        .iter()
        .find_map(|c| cuerpo.get(*c).and_then(Value::as_str))
        .unwrap_or("sin detalle")
        .chars()
        .take(200)
        .collect()
}

enum Intento {
    Listo(Value),
    Reintentar(Option<Duration>, ErrorDropi),
}

impl Conexion<'_> {
    /// Una página de la lista: hasta 100 pedidos desde `inicio`, en orden ascendente.
    pub(crate) async fn pagina(&mut self, filtro: &Filtro, inicio: u32) -> Result<Vec<Value>, ErrorDropi> {
        self.lista(filtro, inicio, TAMANO_DE_PAGINA).await
    }

    async fn lista(&mut self, filtro: &Filtro, inicio: u32, cuantos: u32) -> Result<Vec<Value>, ErrorDropi> {
        let mut consulta = vec![
            ("result_number", cuantos.to_string()),
            ("start", inicio.to_string()),
            ("from", filtro.desde.to_string()),
            ("until", filtro.hasta.to_string()),
            ("filter_date_by", filtro.fecha_de.clave().to_owned()),
            ("orderDirection", "asc".to_owned()),
        ];
        if let Some(estado) = filtro.estado {
            consulta.push(("status", estado.to_owned()));
        }
        let url = format!("{}{RUTA_PEDIDOS}", self.base);
        let cuerpo = self.obtener(&url, &consulta).await?;
        match cuerpo.get("objects") {
            Some(Value::Array(pedidos)) => Ok(pedidos.clone()),
            _ => Err(ErrorDropi::Respuesta {
                estado: 200,
                mensaje: "la respuesta no trae la lista de pedidos".into(),
            }),
        }
    }

    /// Un pedido con su historial de estados (`GET /myorders/{id}`). `None` si Dropi no lo encuentra.
    pub(crate) async fn pedido(&mut self, id: i64) -> Result<Option<Value>, ErrorDropi> {
        let url = format!("{}{RUTA_PEDIDOS}/{id}", self.base);
        match self.obtener(&url, &[]).await {
            Ok(cuerpo) => Ok(cuerpo.get("objects").filter(|o| o.is_object()).cloned()),
            Err(ErrorDropi::Respuesta { estado: 404, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// DRO-14 · La prueba del asistente: la misma consulta del sistema actual, de un solo pedido.
    pub(crate) async fn probar(&mut self, hoy: Date) -> Result<(), ErrorDropi> {
        self.lista(&Filtro::creados(hoy), 0, 1).await.map(|_| ())
    }

    async fn obtener(&mut self, url: &str, consulta: &[(&str, String)]) -> Result<Value, ErrorDropi> {
        let mut reintento = 0;
        loop {
            let (espera, error) = match self.intentar(url, consulta).await? {
                Intento::Listo(cuerpo) => return Ok(cuerpo),
                Intento::Reintentar(espera, error) => (espera, error),
            };
            let Some(por_omision) = self.cliente.reintentos.esperas.get(reintento) else {
                return Err(error);
            };
            let espera = espera.map_or(*por_omision, |e| e.min(self.cliente.reintentos.maxima));
            tracing::debug!(cuenta = self.cuenta, reintento, espera_ms = espera.as_millis() as u64, error = %error, "reintento a Dropi");
            tokio::time::sleep(espera).await;
            reintento += 1;
        }
    }

    async fn intentar(&mut self, url: &str, consulta: &[(&str, String)]) -> Result<Intento, ErrorDropi> {
        if self.limitador.turno(self.cuenta).await {
            self.esperas_por_limite += 1;
        }
        self.peticiones += 1;
        let respuesta = self
            .cliente
            .http
            .get(url)
            .query(consulta)
            .header("dropi-integration-key", &self.token)
            .header(ACCEPT, "application/json")
            .send()
            .await;
        let respuesta = match respuesta {
            Ok(r) => r,
            Err(e) => {
                return Ok(Intento::Reintentar(
                    None,
                    ErrorDropi::SinRespuesta(e.without_url().to_string()),
                ));
            }
        };
        let estado = respuesta.status();
        let senales = senales(estado, respuesta.headers());
        self.limitador.registrar_respuesta(self.cuenta, senales);
        if estado == StatusCode::UNAUTHORIZED {
            return Err(ErrorDropi::TokenRechazado);
        }
        if estado == StatusCode::TOO_MANY_REQUESTS || estado.is_server_error() {
            let error = ErrorDropi::SinRespuesta(format!("HTTP {}", estado.as_u16()));
            return Ok(Intento::Reintentar(senales.reintentar_en, error));
        }
        let cuerpo: Value = match respuesta.json().await {
            Ok(cuerpo) => cuerpo,
            Err(_) => {
                return Err(ErrorDropi::Respuesta {
                    estado: estado.as_u16(),
                    mensaje: "la respuesta no es JSON".into(),
                });
            }
        };
        if !estado.is_success() {
            return Err(ErrorDropi::Respuesta {
                estado: estado.as_u16(),
                mensaje: mensaje(&cuerpo),
            });
        }
        // Dropi responde errores con HTTP 200: vale su `isSuccess` y su `status`.
        if cuerpo.get("isSuccess").and_then(Value::as_bool) != Some(true) {
            let estado = cuerpo
                .get("status")
                .and_then(Value::as_u64)
                .and_then(|s| u16::try_from(s).ok())
                .unwrap_or(200);
            if estado == 401 {
                return Err(ErrorDropi::TokenRechazado);
            }
            return Err(ErrorDropi::Respuesta {
                estado,
                mensaje: mensaje(&cuerpo),
            });
        }
        Ok(Intento::Listo(cuerpo))
    }
}
