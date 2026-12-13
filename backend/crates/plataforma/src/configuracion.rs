//! Configuración desde variables de entorno, validada al arrancar: si algo falta o no sirve, el
//! proceso no inicia y lista todos los problemas juntos.
//!
//! | Variable | Para qué | Por defecto |
//! |---|---|---|
//! | `NOTIASIS_ENTORNO` | `desarrollo`, `pruebas` o `produccion` | `produccion` |
//! | `DATABASE_URL` | Conexión a PostgreSQL (sin contraseña) | obligatoria |
//! | `PGPASSWORD` | Contraseña de la base, aparte de la URL (admite cualquier carácter) | — |
//! | `NOTIASIS_DB_MAX_CONEXIONES` | Tamaño del pool, de 1 a 100 | 10 |
//! | `NOTIASIS_LOG_FORMATO` | `json` o `texto` | `json` en producción |
//! | `NOTIASIS_HTTP_DIRECCION` | Dirección de la API | `0.0.0.0:8080` |
//! | `NOTIASIS_URL_PUBLICA` | URL del sitio, sin barra final (obligatoria y con HTTPS en producción) | `http://localhost:8000` |
//! | `NOTIASIS_ORIGENES` | Orígenes adicionales permitidos, separados por comas | — |
//! | `NOTIASIS_CONFIAR_PROXY` | `true` detrás del proxy (Traefik): la IP del cliente sale de `X-Forwarded-For`, o de `CF-Connecting-IP` si llega por un nodo de Cloudflare | `false` |
//! | `NOTIASIS_DIRECTORIO_WEB` | Frontend compilado que sirve la API (sin `index.html`, no sirve páginas) | `/app/web` |
//! | `NOTIASIS_DIRECTORIO_ARCHIVOS` | Comprobantes de anticipo: una carpeta por empresa (el volumen `archivos`) | `/datos/archivos` |
//! | `NOTIASIS_ESTADO_RESPALDOS` | El estado de los respaldos que escribe el servicio `respaldo` (el volumen `estado_respaldos`, OPS-03) | `/datos/estado-respaldos/estado.json` |
//! | `NOTIASIS_LIMITE_PUBLICO` | Peticiones por IP cada 15 min a las rutas públicas (registro, invitaciones, enlaces) | 30 |
//! | `NOTIASIS_CLAVE_CIFRADO` | Clave de los tokens de Dropi: 32 bytes en base64 (`openssl rand -base64 32`, ADR 0009) | obligatoria en la API y el worker |
//! | `NOTIASIS_CLAVE_CIFRADO_VERSION` | Versión de esa clave: se sube al rotarla | 1 |
//! | `NOTIASIS_CLAVE_CIFRADO_ANTERIOR` | La clave anterior, mientras se rota (`notiasis rotar-clave-dropi`) | — |
//! | `NOTIASIS_DROPI_URL` | Una URL para todas las cuentas de Dropi (el simulador); no se admite en producción | la del país de cada cuenta |
//! | `NOTIASIS_DROPI_PETICIONES_POR_MINUTO` | Tope global hacia Dropi, de todas las cuentas juntas (ADR 0006) | 30 |
//! | `NOTIASIS_WORKER_CARRILES` | Trabajos que el worker atiende a la vez | 3 |

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// Dirección de la API si no llega `NOTIASIS_HTTP_DIRECCION` (también la usa `notiasis salud`).
pub const DIRECCION_HTTP_POR_DEFECTO: SocketAddr =
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 8080));
/// URL pública en desarrollo y pruebas si no llega `NOTIASIS_URL_PUBLICA`.
pub const URL_PUBLICA_DE_DESARROLLO: &str = "http://localhost:8000";
const MAX_CONEXIONES_POR_DEFECTO: u32 = 10;
const LIMITE_PUBLICO_POR_DEFECTO: usize = 30;
/// El mismo de `infra/respaldo/comun.sh`.
const ESTADO_RESPALDOS_POR_DEFECTO: &str = "/datos/estado-respaldos/estado.json";
const DIRECTORIO_WEB_POR_DEFECTO: &str = "/app/web";
/// Donde van los comprobantes si no se dice otra cosa (el volumen `archivos` de la API).
pub const DIRECTORIO_ARCHIVOS_POR_DEFECTO: &str = "/datos/archivos";
const PETICIONES_A_DROPI_POR_DEFECTO: usize = 30;
const CARRILES_POR_DEFECTO: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entorno {
    Desarrollo,
    Pruebas,
    Produccion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatoLogs {
    Json,
    Texto,
}

/// Valor secreto: no se muestra en `Debug` (ni, por lo tanto, en los logs).
#[derive(Clone, PartialEq, Eq)]
pub struct Secreto(String);

impl Secreto {
    pub fn nuevo(valor: impl Into<String>) -> Self {
        Self(valor.into())
    }

    pub fn exponer(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secreto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secreto(***)")
    }
}

#[derive(Debug, Clone)]
pub struct ConfiguracionBaseDatos {
    pub url: Secreto,
    pub contrasena: Option<Secreto>,
    pub max_conexiones: u32,
}

/// Lo que necesitan todos los procesos (API, worker y migraciones).
#[derive(Debug, Clone)]
pub struct ConfiguracionComun {
    pub entorno: Entorno,
    pub base_datos: ConfiguracionBaseDatos,
    pub formato_logs: FormatoLogs,
    /// El `estado.json` del servicio `respaldo`: la API lo muestra y el worker avisa si algo falla (OPS-03).
    pub estado_respaldos: PathBuf,
}

/// Lo de Dropi que necesitan la API (cifrar los tokens) y el worker (descifrarlos y hablar con Dropi).
#[derive(Debug, Clone)]
pub struct ConfiguracionDropi {
    /// La clave de los tokens, en base64 (32 bytes).
    pub clave_cifrado: Secreto,
    pub clave_cifrado_version: i16,
    /// La de la versión anterior, mientras se rota.
    pub clave_cifrado_anterior: Option<Secreto>,
    /// Una URL para todas las cuentas (el simulador). `None`: la del país de cada cuenta.
    pub url: Option<String>,
    /// Tope global de peticiones por minuto, de todas las cuentas juntas.
    pub peticiones_por_minuto: usize,
}

/// Configuración del worker.
#[derive(Debug, Clone)]
pub struct ConfiguracionWorker {
    pub comun: ConfiguracionComun,
    pub dropi: ConfiguracionDropi,
    /// Cuántos trabajos atiende a la vez (p. ej. tres cuentas de Dropi sincronizando).
    pub carriles: usize,
}

/// Configuración de la API.
#[derive(Debug, Clone)]
pub struct ConfiguracionApi {
    pub comun: ConfiguracionComun,
    pub dropi: ConfiguracionDropi,
    pub direccion_http: SocketAddr,
    /// URL pública del sitio, sin barra final. Su origen siempre está permitido.
    pub url_publica: String,
    /// Orígenes permitidos en peticiones que modifican datos (el de la URL pública incluido).
    pub origenes_permitidos: Vec<String>,
    /// La IP del cliente sale de `X-Forwarded-For` (solo detrás del proxy).
    pub confiar_proxy: bool,
    /// Peticiones por IP cada 15 minutos a las rutas públicas que crean cuentas o usan códigos.
    pub limite_publico: usize,
    /// Directorio del frontend compilado. Si no tiene `index.html`, la API no sirve páginas.
    pub directorio_web: PathBuf,
    /// Donde se guardan los comprobantes de anticipo, en una carpeta por empresa.
    pub directorio_archivos: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("La configuración no es válida:\n{}", .0.iter().map(|e| format!("  - {e}")).collect::<Vec<_>>().join("\n"))]
pub struct ErrorConfiguracion(pub Vec<String>);

/// Lee variables: devuelve `None` si no existe o está vacía.
pub fn leer_entorno(clave: &str) -> Option<String> {
    std::env::var(clave).ok().filter(|v| !v.trim().is_empty())
}

/// Un número dentro de `rango`; si no llega, `por_defecto`. Si llega mal, anota el error.
fn numero_en_rango<T>(
    valor: Option<String>,
    clave: &str,
    rango: RangeInclusive<T>,
    por_defecto: T,
    errores: &mut Vec<String>,
) -> T
where
    T: FromStr + PartialOrd + fmt::Display,
{
    let Some(valor) = valor else {
        return por_defecto;
    };
    match valor.trim().parse::<T>() {
        Ok(n) if rango.contains(&n) => n,
        _ => {
            errores.push(format!(
                "{clave} debe ser un número de {} a {} (llegó «{valor}»).",
                rango.start(),
                rango.end()
            ));
            por_defecto
        }
    }
}

impl ConfiguracionComun {
    pub fn desde(leer: impl Fn(&str) -> Option<String>) -> Result<Self, ErrorConfiguracion> {
        let mut errores = Vec::new();
        let comun = Self::leer(&leer, &mut errores);
        if errores.is_empty() {
            Ok(comun)
        } else {
            Err(ErrorConfiguracion(errores))
        }
    }

    fn leer(leer: &impl Fn(&str) -> Option<String>, errores: &mut Vec<String>) -> Self {
        let entorno = match leer("NOTIASIS_ENTORNO").as_deref() {
            None | Some("produccion") => Entorno::Produccion,
            Some("desarrollo") => Entorno::Desarrollo,
            Some("pruebas") => Entorno::Pruebas,
            Some(otro) => {
                errores.push(format!(
                    "NOTIASIS_ENTORNO debe ser desarrollo, pruebas o produccion (llegó «{otro}»)."
                ));
                Entorno::Produccion
            }
        };
        let url = leer("DATABASE_URL").unwrap_or_else(|| {
            errores.push("Falta DATABASE_URL (p. ej. postgres://notiasis_app@db:5432/notiasis).".into());
            String::new()
        });
        if !url.is_empty() && !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
            errores.push("DATABASE_URL debe empezar por postgres://.".into());
        }
        let max_conexiones = numero_en_rango(
            leer("NOTIASIS_DB_MAX_CONEXIONES"),
            "NOTIASIS_DB_MAX_CONEXIONES",
            1..=100,
            MAX_CONEXIONES_POR_DEFECTO,
            errores,
        );
        let formato_logs = match leer("NOTIASIS_LOG_FORMATO").as_deref() {
            Some("json") => FormatoLogs::Json,
            Some("texto") => FormatoLogs::Texto,
            None if entorno == Entorno::Produccion => FormatoLogs::Json,
            None => FormatoLogs::Texto,
            Some(otro) => {
                errores.push(format!(
                    "NOTIASIS_LOG_FORMATO debe ser json o texto (llegó «{otro}»)."
                ));
                FormatoLogs::Json
            }
        };
        Self {
            entorno,
            base_datos: ConfiguracionBaseDatos {
                url: Secreto::nuevo(url),
                contrasena: leer("PGPASSWORD").map(Secreto::nuevo),
                max_conexiones,
            },
            formato_logs,
            estado_respaldos: leer("NOTIASIS_ESTADO_RESPALDOS")
                .unwrap_or_else(|| ESTADO_RESPALDOS_POR_DEFECTO.into())
                .into(),
        }
    }
}

/// Una clave de cifrado: 32 bytes en base64.
fn clave_de_cifrado(valor: Option<String>, clave: &str, errores: &mut Vec<String>) -> Option<Secreto> {
    let valor = valor?;
    if STANDARD.decode(valor.trim()).is_ok_and(|bytes| bytes.len() == 32) {
        Some(Secreto::nuevo(valor.trim()))
    } else {
        errores.push(format!(
            "{clave} debe ser una clave de 32 bytes en base64 (genérala con openssl rand -base64 32)."
        ));
        None
    }
}

impl ConfiguracionDropi {
    fn leer(leer: &impl Fn(&str) -> Option<String>, entorno: Entorno, errores: &mut Vec<String>) -> Self {
        let clave_cifrado = match leer("NOTIASIS_CLAVE_CIFRADO") {
            None => {
                errores.push(
                    "Falta NOTIASIS_CLAVE_CIFRADO, la clave de los tokens de Dropi (genérala con openssl rand -base64 32)."
                        .into(),
                );
                None
            }
            valor => clave_de_cifrado(valor, "NOTIASIS_CLAVE_CIFRADO", errores),
        };
        let clave_cifrado_anterior = clave_de_cifrado(
            leer("NOTIASIS_CLAVE_CIFRADO_ANTERIOR"),
            "NOTIASIS_CLAVE_CIFRADO_ANTERIOR",
            errores,
        );
        let clave_cifrado_version = numero_en_rango(
            leer("NOTIASIS_CLAVE_CIFRADO_VERSION"),
            "NOTIASIS_CLAVE_CIFRADO_VERSION",
            1..=1000,
            1,
            errores,
        );
        if clave_cifrado_anterior.is_some() && clave_cifrado_version < 2 {
            errores.push(
                "Con NOTIASIS_CLAVE_CIFRADO_ANTERIOR, NOTIASIS_CLAVE_CIFRADO_VERSION debe ser 2 o más (la anterior es la versión de antes)."
                    .into(),
            );
        }
        let url = leer("NOTIASIS_DROPI_URL").map(|u| u.trim().trim_end_matches('/').to_owned());
        if let Some(url) = &url {
            if entorno == Entorno::Produccion {
                errores.push(
                    "NOTIASIS_DROPI_URL solo se usa en desarrollo y pruebas: en producción cada cuenta usa la URL de su país."
                        .into(),
                );
            } else if !url.starts_with("http://") && !url.starts_with("https://") {
                errores.push("NOTIASIS_DROPI_URL debe empezar por http:// o https://.".into());
            }
        }
        let peticiones_por_minuto = numero_en_rango(
            leer("NOTIASIS_DROPI_PETICIONES_POR_MINUTO"),
            "NOTIASIS_DROPI_PETICIONES_POR_MINUTO",
            1..=1000,
            PETICIONES_A_DROPI_POR_DEFECTO,
            errores,
        );
        Self {
            clave_cifrado: clave_cifrado.unwrap_or_else(|| Secreto::nuevo("")),
            clave_cifrado_version,
            clave_cifrado_anterior,
            url,
            peticiones_por_minuto,
        }
    }
}

impl ConfiguracionWorker {
    pub fn desde(leer: impl Fn(&str) -> Option<String>) -> Result<Self, ErrorConfiguracion> {
        let mut errores = Vec::new();
        let comun = ConfiguracionComun::leer(&leer, &mut errores);
        let dropi = ConfiguracionDropi::leer(&leer, comun.entorno, &mut errores);
        let carriles = numero_en_rango(
            leer("NOTIASIS_WORKER_CARRILES"),
            "NOTIASIS_WORKER_CARRILES",
            1..=32,
            CARRILES_POR_DEFECTO,
            &mut errores,
        );
        if errores.is_empty() {
            Ok(Self {
                comun,
                dropi,
                carriles,
            })
        } else {
            Err(ErrorConfiguracion(errores))
        }
    }
}

impl ConfiguracionApi {
    pub fn desde(leer: impl Fn(&str) -> Option<String>) -> Result<Self, ErrorConfiguracion> {
        let mut errores = Vec::new();
        let comun = ConfiguracionComun::leer(&leer, &mut errores);
        let dropi = ConfiguracionDropi::leer(&leer, comun.entorno, &mut errores);

        let direccion_http = match leer("NOTIASIS_HTTP_DIRECCION") {
            None => DIRECCION_HTTP_POR_DEFECTO,
            Some(valor) => valor.parse().unwrap_or_else(|_| {
                errores.push(format!(
                    "NOTIASIS_HTTP_DIRECCION debe ser IP:puerto, p. ej. 0.0.0.0:8080 (llegó «{valor}»)."
                ));
                DIRECCION_HTTP_POR_DEFECTO
            }),
        };

        let url_publica = match leer("NOTIASIS_URL_PUBLICA") {
            Some(url) => url.trim_end_matches('/').to_owned(),
            None if comun.entorno == Entorno::Produccion => {
                errores.push("Falta NOTIASIS_URL_PUBLICA (p. ej. https://logistica.ejemplo.co).".into());
                String::new()
            }
            None => URL_PUBLICA_DE_DESARROLLO.to_owned(),
        };
        if !url_publica.is_empty() {
            if !url_publica.starts_with("http://") && !url_publica.starts_with("https://") {
                errores.push("NOTIASIS_URL_PUBLICA debe empezar por http:// o https://.".into());
            } else if comun.entorno == Entorno::Produccion && !url_publica.starts_with("https://") {
                errores.push("En producción NOTIASIS_URL_PUBLICA debe usar https://.".into());
            }
        }

        let mut origenes_permitidos = vec![origen_de(&url_publica)];
        origenes_permitidos.extend(
            leer("NOTIASIS_ORIGENES")
                .unwrap_or_default()
                .split(',')
                .map(|o| o.trim().trim_end_matches('/').to_owned())
                .filter(|o| !o.is_empty()),
        );

        let confiar_proxy = match leer("NOTIASIS_CONFIAR_PROXY").as_deref() {
            None | Some("false") => false,
            Some("true") => true,
            Some(otro) => {
                errores.push(format!(
                    "NOTIASIS_CONFIAR_PROXY debe ser true o false (llegó «{otro}»)."
                ));
                false
            }
        };

        let limite_publico = numero_en_rango(
            leer("NOTIASIS_LIMITE_PUBLICO"),
            "NOTIASIS_LIMITE_PUBLICO",
            1..=100_000,
            LIMITE_PUBLICO_POR_DEFECTO,
            &mut errores,
        );

        let directorio_web = leer("NOTIASIS_DIRECTORIO_WEB")
            .unwrap_or_else(|| DIRECTORIO_WEB_POR_DEFECTO.into())
            .into();
        let directorio_archivos = leer("NOTIASIS_DIRECTORIO_ARCHIVOS")
            .unwrap_or_else(|| DIRECTORIO_ARCHIVOS_POR_DEFECTO.into())
            .into();

        if errores.is_empty() {
            Ok(Self {
                comun,
                dropi,
                direccion_http,
                url_publica,
                origenes_permitidos,
                confiar_proxy,
                limite_publico,
                directorio_web,
                directorio_archivos,
            })
        } else {
            Err(ErrorConfiguracion(errores))
        }
    }

    /// El sitio se sirve por HTTPS: la API agrega HSTS.
    pub fn usa_https(&self) -> bool {
        self.url_publica.starts_with("https://")
    }
}

/// Origen (`esquema://anfitrión[:puerto]`) de una URL.
fn origen_de(url: &str) -> String {
    let Some((esquema, resto)) = url.split_once("://") else {
        return url.to_owned();
    };
    let anfitrion = resto.split('/').next().unwrap_or_default();
    format!("{esquema}://{anfitrion}")
}

#[cfg(test)]
mod pruebas {
    use std::collections::HashMap;

    use super::*;

    /// 32 bytes de prueba en base64.
    const CLAVE: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";

    /// Las variables, con una clave de cifrado válida si no traen otra.
    fn variables(pares: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let mut mapa: HashMap<String, String> =
            HashMap::from([("NOTIASIS_CLAVE_CIFRADO".to_owned(), CLAVE.to_owned())]);
        mapa.extend(pares.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())));
        move |clave| mapa.get(clave).cloned().filter(|v| !v.is_empty())
    }

    #[test]
    fn en_produccion_exige_url_publica_con_https() {
        let error = ConfiguracionApi::desde(variables(&[(
            "DATABASE_URL",
            "postgres://notiasis_app@db/notiasis",
        )]))
        .unwrap_err();
        assert_eq!(
            error.0,
            ["Falta NOTIASIS_URL_PUBLICA (p. ej. https://logistica.ejemplo.co)."]
        );

        let error = ConfiguracionApi::desde(variables(&[
            ("DATABASE_URL", "postgres://notiasis_app@db/notiasis"),
            ("NOTIASIS_URL_PUBLICA", "http://logistica.ejemplo.co"),
        ]))
        .unwrap_err();
        assert_eq!(
            error.0,
            ["En producción NOTIASIS_URL_PUBLICA debe usar https://."]
        );
    }

    #[test]
    fn junta_todos_los_errores() {
        let error = ConfiguracionApi::desde(variables(&[
            ("NOTIASIS_ENTORNO", "otro"),
            ("DATABASE_URL", "mysql://notiasis"),
            ("NOTIASIS_DB_MAX_CONEXIONES", "0"),
            ("NOTIASIS_LOG_FORMATO", "xml"),
            ("NOTIASIS_HTTP_DIRECCION", "no"),
            ("NOTIASIS_URL_PUBLICA", "ftp://logistica.ejemplo.co"),
            ("NOTIASIS_CONFIAR_PROXY", "si"),
            ("NOTIASIS_LIMITE_PUBLICO", "muchos"),
            ("NOTIASIS_CLAVE_CIFRADO", "corta"),
            ("NOTIASIS_DROPI_URL", "http://simulador:8090"),
        ]))
        .unwrap_err();
        for variable in [
            "NOTIASIS_ENTORNO",
            "DATABASE_URL",
            "NOTIASIS_DB_MAX_CONEXIONES",
            "NOTIASIS_LOG_FORMATO",
            "NOTIASIS_HTTP_DIRECCION",
            "NOTIASIS_URL_PUBLICA",
            "NOTIASIS_CONFIAR_PROXY",
            "NOTIASIS_LIMITE_PUBLICO",
            "NOTIASIS_CLAVE_CIFRADO ",
            "NOTIASIS_DROPI_URL",
        ] {
            assert_eq!(
                error.0.iter().filter(|e| e.starts_with(variable)).count(),
                1,
                "{variable}: {error}"
            );
        }
        assert_eq!(error.0.len(), 10, "{error}");
    }

    #[test]
    fn los_numeros_fuera_de_rango_explican_el_rango() {
        let error = ConfiguracionComun::desde(variables(&[
            ("DATABASE_URL", "postgres://notiasis_app@db/notiasis"),
            ("NOTIASIS_DB_MAX_CONEXIONES", "101"),
        ]))
        .unwrap_err();
        assert_eq!(
            error.0,
            ["NOTIASIS_DB_MAX_CONEXIONES debe ser un número de 1 a 100 (llegó «101»)."]
        );
    }

    #[test]
    fn en_desarrollo_tiene_valores_por_defecto_y_suma_origenes() {
        let configuracion = ConfiguracionApi::desde(variables(&[
            ("NOTIASIS_ENTORNO", "desarrollo"),
            ("DATABASE_URL", "postgres://notiasis_app@db:5432/notiasis"),
            ("PGPASSWORD", "clave/con+signos="),
            (
                "NOTIASIS_ORIGENES",
                "http://localhost:4321/, http://127.0.0.1:8000",
            ),
        ]))
        .unwrap();
        assert_eq!(configuracion.comun.formato_logs, FormatoLogs::Texto);
        assert_eq!(configuracion.comun.base_datos.max_conexiones, 10);
        assert_eq!(configuracion.direccion_http, DIRECCION_HTTP_POR_DEFECTO);
        assert_eq!(configuracion.url_publica, URL_PUBLICA_DE_DESARROLLO);
        assert_eq!(
            configuracion.origenes_permitidos,
            [
                "http://localhost:8000",
                "http://localhost:4321",
                "http://127.0.0.1:8000"
            ]
        );
        assert!(!configuracion.confiar_proxy);
        assert_eq!(configuracion.limite_publico, 30);
        assert_eq!(configuracion.directorio_web, PathBuf::from("/app/web"));
        assert_eq!(
            configuracion.comun.estado_respaldos,
            PathBuf::from("/datos/estado-respaldos/estado.json")
        );
        assert!(!configuracion.usa_https());
        assert_eq!(
            configuracion
                .comun
                .base_datos
                .contrasena
                .as_ref()
                .map(Secreto::exponer),
            Some("clave/con+signos=")
        );
    }

    #[test]
    fn en_produccion_lee_cada_variable() {
        let configuracion = ConfiguracionApi::desde(variables(&[
            ("DATABASE_URL", "postgresql://notiasis_app@notiasis-db/notiasis"),
            ("NOTIASIS_DB_MAX_CONEXIONES", "20"),
            ("NOTIASIS_HTTP_DIRECCION", "127.0.0.1:9000"),
            ("NOTIASIS_URL_PUBLICA", "https://logistica.ejemplo.co/"),
            ("NOTIASIS_CONFIAR_PROXY", "true"),
            ("NOTIASIS_LIMITE_PUBLICO", "50"),
            ("NOTIASIS_DIRECTORIO_WEB", "/srv/web"),
            ("NOTIASIS_ESTADO_RESPALDOS", "/srv/respaldos/estado.json"),
        ]))
        .unwrap();
        assert_eq!(configuracion.comun.entorno, Entorno::Produccion);
        assert_eq!(configuracion.comun.formato_logs, FormatoLogs::Json);
        assert_eq!(configuracion.comun.base_datos.max_conexiones, 20);
        assert_eq!(configuracion.direccion_http.to_string(), "127.0.0.1:9000");
        assert_eq!(configuracion.url_publica, "https://logistica.ejemplo.co");
        assert_eq!(
            configuracion.origenes_permitidos,
            ["https://logistica.ejemplo.co"]
        );
        assert!(configuracion.confiar_proxy);
        assert_eq!(configuracion.limite_publico, 50);
        assert_eq!(configuracion.directorio_web, PathBuf::from("/srv/web"));
        assert_eq!(
            configuracion.comun.estado_respaldos,
            PathBuf::from("/srv/respaldos/estado.json")
        );
        assert!(configuracion.usa_https());
    }

    #[test]
    fn la_api_y_el_worker_necesitan_la_clave_de_los_tokens() {
        let sin_clave = variables(&[
            ("NOTIASIS_ENTORNO", "desarrollo"),
            ("DATABASE_URL", "postgres://notiasis_app@db/notiasis"),
            ("NOTIASIS_CLAVE_CIFRADO", ""),
        ]);
        let falta = "Falta NOTIASIS_CLAVE_CIFRADO, la clave de los tokens de Dropi (genérala con openssl rand -base64 32).";
        assert_eq!(ConfiguracionApi::desde(&sin_clave).unwrap_err().0, [falta]);
        assert_eq!(ConfiguracionWorker::desde(&sin_clave).unwrap_err().0, [falta]);
        assert!(
            ConfiguracionComun::desde(&sin_clave).is_ok(),
            "las migraciones no la necesitan"
        );

        let error = ConfiguracionWorker::desde(variables(&[
            ("NOTIASIS_ENTORNO", "desarrollo"),
            ("DATABASE_URL", "postgres://notiasis_app@db/notiasis"),
            ("NOTIASIS_CLAVE_CIFRADO_ANTERIOR", CLAVE),
        ]))
        .unwrap_err();
        assert_eq!(
            error.0.len(),
            1,
            "con la anterior, la versión debe subir: {error}"
        );
    }

    #[test]
    fn el_worker_lee_lo_de_dropi_y_sus_carriles() {
        let configuracion = ConfiguracionWorker::desde(variables(&[
            ("NOTIASIS_ENTORNO", "desarrollo"),
            ("DATABASE_URL", "postgres://notiasis_app@db/notiasis"),
            ("NOTIASIS_CLAVE_CIFRADO_VERSION", "2"),
            (
                "NOTIASIS_CLAVE_CIFRADO_ANTERIOR",
                "ZmVkY2JhOTg3NjU0MzIxMGZlZGNiYTk4NzY1NDMyMTA=",
            ),
            ("NOTIASIS_DROPI_URL", "http://dropi-simulador:8090/"),
            ("NOTIASIS_DROPI_PETICIONES_POR_MINUTO", "60"),
            ("NOTIASIS_WORKER_CARRILES", "5"),
        ]))
        .unwrap();
        let dropi = &configuracion.dropi;
        assert_eq!(dropi.clave_cifrado.exponer(), CLAVE);
        assert_eq!(dropi.clave_cifrado_version, 2);
        assert!(dropi.clave_cifrado_anterior.is_some());
        assert_eq!(dropi.url.as_deref(), Some("http://dropi-simulador:8090"));
        assert_eq!(dropi.peticiones_por_minuto, 60);
        assert_eq!(configuracion.carriles, 5);

        let por_omision = ConfiguracionWorker::desde(variables(&[(
            "DATABASE_URL",
            "postgres://notiasis_app@db/notiasis",
        )]))
        .unwrap();
        assert_eq!(por_omision.dropi.url, None);
        assert_eq!(por_omision.dropi.clave_cifrado_version, 1);
        assert_eq!(por_omision.dropi.peticiones_por_minuto, 30);
        assert_eq!(por_omision.carriles, 3);
        assert!(
            !format!("{por_omision:?}").contains(CLAVE),
            "la clave no sale en los logs"
        );
    }

    #[test]
    fn los_secretos_no_se_muestran() {
        assert_eq!(format!("{:?}", Secreto::nuevo("clave")), "Secreto(***)");
    }

    #[test]
    fn el_origen_ignora_la_ruta() {
        assert_eq!(
            origen_de("https://logistica.ejemplo.co/app"),
            "https://logistica.ejemplo.co"
        );
        assert_eq!(origen_de("http://localhost:8000"), "http://localhost:8000");
    }
}
