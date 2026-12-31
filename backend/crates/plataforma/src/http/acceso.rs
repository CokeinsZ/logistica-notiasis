//! Quién hace la petición. El *middleware* de acceso de `app` resuelve la cookie de sesión y la
//! cabecera `X-Notiasis-Empresa` (con las API de `identidad` y `empresas`) y deja un [`ContextoDeAcceso`]
//! en la petición; los módulos piden lo que necesitan con estos extractores, sin conocer a esos
//! módulos (`docs/decisiones/0012-acceso-sesiones-y-actor-de-empresa.md`). La tienda de trabajo
//! (`X-Notiasis-Tienda`) va en el actor que entrega [`ConEmpresa`].

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use contratos::acceso::{ActorDeEmpresa, SesionActiva};

use super::problema::ErrorHttp;
use crate::configuracion::Secreto;

/// Cabecera con la empresa de trabajo.
pub const CABECERA_EMPRESA: &str = "x-notiasis-empresa";

/// Cabecera con la tienda de trabajo: una fuente de pedidos de la empresa (una cuenta de Dropi). Sin ella, todas.
pub const CABECERA_TIENDA: &str = "x-notiasis-tienda";

/// La tienda que pidió la petición en `X-Notiasis-Tienda`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TiendaPedida {
    /// No llegó: todas las tiendas de la empresa.
    #[default]
    Todas,
    Una(i64),
    /// Llegó, pero no es un id positivo: 404, como una empresa que no existe.
    MalFormada,
}

impl TiendaPedida {
    /// El valor de la cabecera, si llegó.
    pub fn de_cabecera(valor: Option<&str>) -> Self {
        match valor.map(|v| v.trim().parse::<i64>()) {
            None => Self::Todas,
            Some(Ok(id)) if id > 0 => Self::Una(id),
            Some(_) => Self::MalFormada,
        }
    }
}

/// La empresa que pidió la petición.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmpresaPedida {
    /// No llegó `X-Notiasis-Empresa` (ni `?empresa=` en los eventos).
    Ninguna,
    /// No existe, no está activa o la persona no es miembro activo: siempre 404.
    NoEncontrada,
    /// Confirma y está en una pausa activa que le programó un administrador (EMP-21): 403 hasta que termine.
    EnPausa,
    Actor(ActorDeEmpresa),
}

/// Lo que se sabe de quien hace la petición.
#[derive(Debug, Clone)]
pub struct ContextoDeAcceso {
    pub ip: IpAddr,
    /// El sitio se sirve por HTTPS (nombre y atributos de la cookie).
    pub https: bool,
    /// Valor de la cookie de sesión, si llegó (para cerrarla).
    pub token_sesion: Option<Secreto>,
    pub sesion: Option<SesionActiva>,
    /// EMP-21 · La sesión se acaba de cerrar porque la persona está en una pausa activa: a qué hora vuelve.
    pub en_pausa_hasta: Option<String>,
    pub empresa: EmpresaPedida,
    pub tienda: TiendaPedida,
}

impl ContextoDeAcceso {
    /// Petición anónima (para pruebas y rutas públicas).
    pub fn anonimo() -> Self {
        Self {
            ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            https: false,
            token_sesion: None,
            sesion: None,
            en_pausa_hasta: None,
            empresa: EmpresaPedida::Ninguna,
            tienda: TiendaPedida::Todas,
        }
    }
}

/// 401: no hay sesión o, si se cerró por una pausa activa (EMP-21), hasta cuándo dura.
fn sin_sesion(contexto: Option<&ContextoDeAcceso>) -> ErrorHttp {
    match contexto.and_then(|c| c.en_pausa_hasta.as_deref()) {
        Some(hasta) => ErrorHttp::nuevo(
            StatusCode::UNAUTHORIZED,
            "pausa_activa",
            format!("Estás en una pausa activa hasta las {hasta}. Cuando termine, vuelve a entrar."),
        ),
        None => ErrorHttp::nuevo(
            StatusCode::UNAUTHORIZED,
            "sesion_requerida",
            "Tu sesión terminó. Vuelve a entrar.",
        ),
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ContextoDeAcceso {
    type Rejection = ErrorHttp;

    async fn from_request_parts(partes: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(partes
            .extensions
            .get::<ContextoDeAcceso>()
            .cloned()
            .unwrap_or_else(ContextoDeAcceso::anonimo))
    }
}

/// Exige una sesión válida → si no, 401 `sesion_requerida` (o `pausa_activa`, si la cerró una pausa: EMP-21).
#[derive(Debug, Clone)]
pub struct ConSesion(pub SesionActiva);

impl<S: Send + Sync> FromRequestParts<S> for ConSesion {
    type Rejection = ErrorHttp;

    async fn from_request_parts(partes: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let contexto = partes.extensions.get::<ContextoDeAcceso>();
        contexto
            .and_then(|c| c.sesion.clone())
            .map(Self)
            .ok_or_else(|| sin_sesion(contexto))
    }
}

/// Exige un miembro activo de una empresa activa (cabecera `X-Notiasis-Empresa`). El actor lleva la tienda de
/// trabajo de `X-Notiasis-Tienda`, si llegó; una que no es un id da 404 `tienda_no_encontrada`.
#[derive(Debug, Clone)]
pub struct ConEmpresa(pub ActorDeEmpresa);

impl<S: Send + Sync> FromRequestParts<S> for ConEmpresa {
    type Rejection = ErrorHttp;

    async fn from_request_parts(partes: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let contexto = partes
            .extensions
            .get::<ContextoDeAcceso>()
            .ok_or_else(|| sin_sesion(None))?;
        if contexto.sesion.is_none() {
            return Err(sin_sesion(Some(contexto)));
        }
        match &contexto.empresa {
            EmpresaPedida::Actor(actor) => match contexto.tienda {
                TiendaPedida::Todas => Ok(Self(actor.clone())),
                TiendaPedida::Una(tienda) => Ok(Self(actor.clone().con_tienda(Some(tienda)))),
                TiendaPedida::MalFormada => Err(ErrorHttp::nuevo(
                    StatusCode::NOT_FOUND,
                    "tienda_no_encontrada",
                    "Esa tienda no existe. Elige otra arriba.",
                )),
            },
            EmpresaPedida::Ninguna => Err(ErrorHttp::nuevo(
                StatusCode::BAD_REQUEST,
                "empresa_requerida",
                "Elige con qué empresa vas a trabajar.",
            )),
            EmpresaPedida::NoEncontrada => Err(ErrorHttp::nuevo(
                StatusCode::NOT_FOUND,
                "empresa_no_encontrada",
                "No tienes acceso a esa empresa.",
            )),
            EmpresaPedida::EnPausa => Err(ErrorHttp::nuevo(
                StatusCode::FORBIDDEN,
                "pausa_activa",
                "Estás en una pausa activa. Cuando termine, sigues trabajando.",
            )),
        }
    }
}

/// Exige un superadministrador. A los demás se les responde 404, como si la ruta no existiera.
#[derive(Debug, Clone)]
pub struct ConSuperadministrador(pub SesionActiva);

impl<S: Send + Sync> FromRequestParts<S> for ConSuperadministrador {
    type Rejection = ErrorHttp;

    async fn from_request_parts(partes: &mut Parts, estado: &S) -> Result<Self, Self::Rejection> {
        let ConSesion(sesion) = ConSesion::from_request_parts(partes, estado).await?;
        if sesion.es_superadministrador {
            Ok(Self(sesion))
        } else {
            Err(ErrorHttp::no_encontrado())
        }
    }
}

/// Los rangos de Cloudflare, como los publica en <https://www.cloudflare.com/ips/> (revisados el
/// 05/12/2026). Si Cloudflare agrega uno, las peticiones que lleguen por él se ven con la IP de su nodo
/// (como si no hubiera esta regla) hasta que se agregue aquí.
const RANGOS_CLOUDFLARE: [(&str, u8); 22] = [
    ("173.245.48.0", 20),
    ("103.21.244.0", 22),
    ("103.22.200.0", 22),
    ("103.31.4.0", 22),
    ("141.101.64.0", 18),
    ("108.162.192.0", 18),
    ("190.93.240.0", 20),
    ("188.114.96.0", 20),
    ("197.234.240.0", 22),
    ("198.41.128.0", 17),
    ("162.158.0.0", 15),
    ("104.16.0.0", 13),
    ("104.24.0.0", 14),
    ("172.64.0.0", 13),
    ("131.0.72.0", 22),
    ("2400:cb00::", 32),
    ("2606:4700::", 32),
    ("2803:f800::", 32),
    ("2405:b500::", 32),
    ("2405:8100::", 32),
    ("2a06:98c0::", 29),
    ("2c0f:f248::", 32),
];

/// La IP es de un nodo de Cloudflare.
fn es_de_cloudflare(ip: IpAddr) -> bool {
    RANGOS_CLOUDFLARE
        .iter()
        .any(|(red, prefijo)| match (ip, red.parse::<IpAddr>()) {
            (IpAddr::V4(ip), Ok(IpAddr::V4(red))) => {
                let mascara = u32::MAX.checked_shl(32 - u32::from(*prefijo)).unwrap_or(0);
                u32::from(ip) & mascara == u32::from(red) & mascara
            }
            (IpAddr::V6(ip), Ok(IpAddr::V6(red))) => {
                let mascara = u128::MAX.checked_shl(128 - u32::from(*prefijo)).unwrap_or(0);
                u128::from(ip) & mascara == u128::from(red) & mascara
            }
            _ => false,
        })
}

fn ip_de_cabecera(cabeceras: &HeaderMap, nombre: &str) -> Option<IpAddr> {
    cabeceras
        .get(nombre)?
        .to_str()
        .ok()?
        .trim()
        .parse::<IpAddr>()
        .ok()
        .map(|ip| ip.to_canonical())
}

/// IP del cliente.
///
/// Detrás del proxy (`confiar_proxy`) se busca en dos partes:
/// 1. la última de `X-Forwarded-For`: la agrega el proxy (Traefik) con la IP de la conexión; lo que mande
///    el cliente queda antes;
/// 2. si esa IP es de un nodo de Cloudflare (el dominio con su proxy encendido), la de `CF-Connecting-IP`,
///    que Cloudflare pone con la IP del visitante. Solo entonces: si alguien llega directo al servidor, la
///    última de `X-Forwarded-For` es la suya y lo que diga en `CF-Connecting-IP` no se cree. Con el proxy
///    de Cloudflare apagado, vale el paso 1.
///
/// Sin proxy de confianza, la de la conexión.
pub fn ip_del_cliente(cabeceras: &HeaderMap, conexion: Option<SocketAddr>, confiar_proxy: bool) -> IpAddr {
    let de_la_conexion = conexion.map(|c| c.ip().to_canonical());
    let del_proxy = confiar_proxy
        .then(|| cabeceras.get("x-forwarded-for")?.to_str().ok())
        .flatten()
        .and_then(|valor| valor.rsplit(',').next())
        .and_then(|ip| ip.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical());
    let ip = match del_proxy {
        Some(nodo) if es_de_cloudflare(nodo) => {
            Some(ip_de_cabecera(cabeceras, "cf-connecting-ip").unwrap_or(nodo))
        }
        Some(ip) => Some(ip),
        None => de_la_conexion,
    };
    ip.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
}

#[cfg(test)]
mod pruebas {
    use axum::http::HeaderValue;

    use super::*;

    fn cabeceras(pares: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut cabeceras = HeaderMap::new();
        for (nombre, valor) in pares {
            cabeceras.insert(*nombre, HeaderValue::from_static(valor));
        }
        cabeceras
    }

    #[test]
    fn la_tienda_llega_como_un_id_positivo_o_no_existe() {
        for (valor, esperada) in [
            (None, TiendaPedida::Todas),
            (Some(" 7 "), TiendaPedida::Una(7)),
            (Some("siete"), TiendaPedida::MalFormada),
            (Some(""), TiendaPedida::MalFormada),
            (Some("0"), TiendaPedida::MalFormada),
            (Some("-3"), TiendaPedida::MalFormada),
        ] {
            assert_eq!(TiendaPedida::de_cabecera(valor), esperada, "{valor:?}");
        }
    }

    #[tokio::test]
    async fn con_empresa_entrega_el_actor_con_su_tienda() {
        use contratos::acceso::Rol;
        use nucleo::{IdEmpresa, IdUsuario};

        let actor = ActorDeEmpresa::nuevo(
            IdEmpresa::nuevo(1),
            IdUsuario::nuevo(2),
            Rol::Confirmador,
            false,
            [],
        );
        let pedir = |tienda: TiendaPedida| {
            let mut contexto = ContextoDeAcceso::anonimo();
            contexto.sesion = Some(SesionActiva {
                sesion: 1,
                usuario: IdUsuario::nuevo(2),
                nombre: "Ana".into(),
                es_superadministrador: false,
            });
            contexto.empresa = EmpresaPedida::Actor(actor.clone());
            contexto.tienda = tienda;
            let (mut partes, ()) = axum::http::Request::new(()).into_parts();
            partes.extensions.insert(contexto);
            async move { ConEmpresa::from_request_parts(&mut partes, &()).await }
        };
        let todas = pedir(TiendaPedida::Todas).await.unwrap().0;
        assert_eq!(todas.tienda(), None);
        let una = pedir(TiendaPedida::Una(9)).await.unwrap().0;
        assert_eq!(una.tienda(), Some(9));
        let error = pedir(TiendaPedida::MalFormada).await.unwrap_err();
        assert_eq!(error.codigo(), "tienda_no_encontrada");
    }

    #[test]
    fn la_ip_del_proxy_solo_vale_si_se_confia_en_el() {
        let cabeceras = cabeceras(&[("x-forwarded-for", "1.1.1.1, 203.0.113.7")]);
        let conexion: SocketAddr = "172.18.0.5:5000".parse().unwrap();
        assert_eq!(
            ip_del_cliente(&cabeceras, Some(conexion), true).to_string(),
            "203.0.113.7"
        );
        assert_eq!(
            ip_del_cliente(&cabeceras, Some(conexion), false).to_string(),
            "172.18.0.5"
        );
        assert_eq!(
            ip_del_cliente(&HeaderMap::new(), None, true).to_string(),
            "0.0.0.0"
        );
    }

    #[test]
    fn detras_de_cloudflare_vale_la_ip_que_pone_cloudflare() {
        let conexion: SocketAddr = "172.18.0.5:5000".parse().unwrap();
        // Traefik pone al final el nodo de Cloudflare (IPv4 e IPv6); Cloudflare, la del visitante.
        for (nodo, visitante) in [
            ("1.1.1.1, 172.70.34.12", "190.25.1.10"),
            ("162.158.1.2", "2800:e2:2a80::1"),
            ("2a06:98c1:3120::3", "181.49.7.8"),
            ("::ffff:104.23.10.1", "186.80.3.4"),
        ] {
            let mut c = HeaderMap::new();
            c.insert("x-forwarded-for", HeaderValue::from_str(nodo).unwrap());
            c.insert("cf-connecting-ip", HeaderValue::from_str(visitante).unwrap());
            assert_eq!(
                ip_del_cliente(&c, Some(conexion), true).to_string(),
                visitante,
                "{nodo}"
            );
            // Sin proxy de confianza no se cree ninguna cabecera.
            assert_eq!(
                ip_del_cliente(&c, Some(conexion), false).to_string(),
                "172.18.0.5"
            );
        }
    }

    #[test]
    fn lejos_de_cloudflare_su_cabecera_no_se_cree() {
        // Alguien que llega directo al servidor (o el proxy de Cloudflare apagado): la última de
        // X-Forwarded-For es la suya, diga lo que diga en CF-Connecting-IP.
        let c = cabeceras(&[
            ("x-forwarded-for", "10.0.0.1, 203.0.113.7"),
            ("cf-connecting-ip", "8.8.8.8"),
        ]);
        assert_eq!(ip_del_cliente(&c, None, true).to_string(), "203.0.113.7");
        // Justo fuera de un rango (172.64.0.0/13 termina en 172.71.255.255).
        let c = cabeceras(&[("x-forwarded-for", "172.72.0.1"), ("cf-connecting-ip", "8.8.8.8")]);
        assert_eq!(ip_del_cliente(&c, None, true).to_string(), "172.72.0.1");
    }

    #[test]
    fn de_cloudflare_sin_su_cabecera_queda_la_del_nodo() {
        for cf in [None, Some("no es una ip")] {
            let mut c = cabeceras(&[("x-forwarded-for", "172.68.20.30")]);
            if let Some(valor) = cf {
                c.insert("cf-connecting-ip", HeaderValue::from_static(valor));
            }
            assert_eq!(ip_del_cliente(&c, None, true).to_string(), "172.68.20.30");
        }
    }

    #[test]
    fn los_rangos_de_cloudflare_se_leen_y_tienen_sus_bordes() {
        for (red, _) in RANGOS_CLOUDFLARE {
            assert!(red.parse::<IpAddr>().is_ok(), "{red}");
        }
        for (ip, de_cloudflare) in [
            ("173.245.48.0", true),
            ("173.245.63.255", true),
            ("173.245.64.0", false),
            ("104.16.0.1", true),
            ("104.23.255.255", true),
            ("104.27.255.255", true), // 104.24.0.0/14
            ("104.28.0.0", false),
            ("2606:4700:10::6816:1", true),
            ("2606:4701::1", false),
            ("2a06:98c7:ffff::1", true),
            ("2a06:98c8::1", false),
            ("190.25.1.10", false),
        ] {
            assert_eq!(es_de_cloudflare(ip.parse().unwrap()), de_cloudflare, "{ip}");
        }
    }
}
