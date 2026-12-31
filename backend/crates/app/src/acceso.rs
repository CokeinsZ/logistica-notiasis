//! *Middleware* de acceso: en cada petición a `/api/v1` resuelve la cookie de sesión (API de
//! `identidad`) y la empresa pedida en `X-Notiasis-Empresa` (API de `empresas`) y deja un
//! `ContextoDeAcceso` para los extractores de `plataforma::http` (ADR 0012), con la tienda de trabajo de
//! `X-Notiasis-Tienda` (sin consultar la base: lo de una tienda que no es de la empresa no se ve).
//!
//! EMP-21 · A quien está en una pausa activa y no tiene otra empresa donde trabajar se le cierra aquí la sesión, en
//! su primera petición: toda ruta con sesión le responde 401 `pausa_activa`. Si vuelve a entrar antes de que
//! termine la pausa, igual.
//!
//! La empresa también puede llegar en `?empresa=` solo en `/api/v1/eventos`: `EventSource` no
//! envía cabeceras.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use empresas::ModuloEmpresas;
use empresas::api::AccesoAEmpresa;
use identidad::ModuloIdentidad;
use nucleo::IdEmpresa;
use plataforma::configuracion::Secreto;
use plataforma::http::acceso::{CABECERA_EMPRESA, CABECERA_TIENDA, TiendaPedida, ip_del_cliente};
use plataforma::http::cookies::{leer_cookie, nombre_cookie};
use plataforma::http::{ContextoDeAcceso, EmpresaPedida, ErrorHttp};
use plataforma::limitador::Limitador;

#[derive(Debug, Clone)]
pub struct EstadoAcceso {
    pub identidad: ModuloIdentidad,
    pub empresas: ModuloEmpresas,
    pub https: bool,
    pub confiar_proxy: bool,
    /// Límite por IP de las rutas públicas que crean cuentas o usan códigos.
    pub limite_publico: Arc<Limitador>,
}

/// Ventana del límite de las rutas públicas.
pub const VENTANA_PUBLICA: Duration = Duration::from_secs(15 * 60);

/// Rutas públicas que crean cuentas o prueban códigos (dentro de `/api/v1`, sin el prefijo). Cada
/// una calcula Argon2 o consulta la base: sin límite, alguien podría agotar la API o llenarla de
/// cuentas. El inicio de sesión tiene su propio límite de intentos fallidos (`identidad`).
fn es_publica_limitada(peticion: &Request) -> bool {
    peticion.method() == Method::POST
        && matches!(
            peticion.uri().path().trim_start_matches("/api/v1"),
            "/registro/invitacion"
                | "/registro/invitacion/consulta"
                | "/auth/enlace"
                | "/auth/enlace/consulta"
        )
}

/// La empresa que pide la petición, tal como llegó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmpresaEnPeticion {
    Ausente,
    Valida(IdEmpresa),
    /// Llegó, pero no es un id (o no es positivo): se trata como una empresa que no existe.
    MalFormada,
}

fn id_de_empresa(texto: &str) -> EmpresaEnPeticion {
    match texto.trim().parse::<i64>() {
        Ok(id) if id > 0 => EmpresaEnPeticion::Valida(IdEmpresa::nuevo(id)),
        _ => EmpresaEnPeticion::MalFormada,
    }
}

/// La empresa de `X-Notiasis-Empresa` o, solo en `/eventos`, de `?empresa=`.
fn empresa_pedida(peticion: &Request) -> EmpresaEnPeticion {
    if let Some(valor) = peticion.headers().get(CABECERA_EMPRESA) {
        return valor
            .to_str()
            .map_or(EmpresaEnPeticion::MalFormada, id_de_empresa);
    }
    // Dentro de `/api/v1` (anidado) la ruta llega sin el prefijo.
    if !matches!(peticion.uri().path(), "/eventos" | "/api/v1/eventos") {
        return EmpresaEnPeticion::Ausente;
    }
    peticion
        .uri()
        .query()
        .and_then(|consulta| consulta.split('&').find_map(|par| par.strip_prefix("empresa=")))
        .map_or(EmpresaEnPeticion::Ausente, id_de_empresa)
}

fn demasiadas_solicitudes() -> Response {
    ErrorHttp::nuevo(
        StatusCode::TOO_MANY_REQUESTS,
        "demasiadas_solicitudes",
        "Demasiadas solicitudes desde tu conexión. Intenta de nuevo en unos minutos.",
    )
    .into_response()
}

pub async fn resolver_acceso(
    State(estado): State<EstadoAcceso>,
    mut peticion: Request,
    siguiente: Next,
) -> Response {
    let conexion = peticion
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    let ip = ip_del_cliente(peticion.headers(), conexion, estado.confiar_proxy);
    // El límite va primero: una petición rechazada no llega a consultar la base.
    if es_publica_limitada(&peticion) && !estado.limite_publico.consumir(&ip.to_string()) {
        return demasiadas_solicitudes();
    }
    let token = leer_cookie(peticion.headers(), nombre_cookie(estado.https)).map(str::to_owned);

    let mut sesion = match &token {
        Some(token) => match estado.identidad.resolver_sesion(token).await {
            Ok(sesion) => sesion,
            Err(error) => return ErrorHttp::from(error).into_response(),
        },
        None => None,
    };
    let empresa = match (empresa_pedida(&peticion), &sesion) {
        (EmpresaEnPeticion::Ausente, _) => EmpresaPedida::Ninguna,
        (EmpresaEnPeticion::Valida(empresa), Some(sesion)) => {
            match estado.empresas.resolver_actor(sesion, empresa).await {
                Ok(AccesoAEmpresa::Actor(actor)) => EmpresaPedida::Actor(actor),
                Ok(AccesoAEmpresa::EnPausa { .. }) => EmpresaPedida::EnPausa,
                Ok(AccesoAEmpresa::NoEncontrada) => EmpresaPedida::NoEncontrada,
                Err(error) => return ErrorHttp::from(error).into_response(),
            }
        }
        (EmpresaEnPeticion::Valida(_) | EmpresaEnPeticion::MalFormada, _) => EmpresaPedida::NoEncontrada,
    };
    // Quien trabaja en la empresa que pidió (`Actor`) no está en pausa en ella: solo se pregunta por los demás.
    let mut en_pausa_hasta = None;
    if let (Some(quien), Some(token), false) = (&sesion, &token, matches!(empresa, EmpresaPedida::Actor(_))) {
        match estado.empresas.fuera_por_pausa(quien).await {
            Ok(None) => {}
            Ok(hasta) => {
                if let Err(error) = estado.identidad.cerrar_sesion(token).await {
                    return ErrorHttp::from(error).into_response();
                }
                en_pausa_hasta = hasta;
                sesion = None;
            }
            Err(error) => return ErrorHttp::from(error).into_response(),
        }
    }
    let tienda = TiendaPedida::de_cabecera(
        peticion
            .headers()
            .get(CABECERA_TIENDA)
            .map(|v| v.to_str().unwrap_or("")),
    );
    peticion.extensions_mut().insert(ContextoDeAcceso {
        ip,
        https: estado.https,
        token_sesion: token.map(Secreto::nuevo),
        sesion,
        en_pausa_hasta,
        empresa,
        tienda,
    });
    siguiente.run(peticion).await
}

#[cfg(test)]
mod pruebas {
    use axum::body::Body;

    use super::*;

    fn peticion(metodo: Method, ruta: &str, empresa: Option<&str>) -> Request {
        let mut peticion = Request::builder().method(metodo).uri(ruta);
        if let Some(empresa) = empresa {
            peticion = peticion.header(CABECERA_EMPRESA, empresa);
        }
        peticion.body(Body::empty()).unwrap()
    }

    #[test]
    fn la_empresa_llega_en_la_cabecera_o_solo_en_eventos_en_la_consulta() {
        let valida = EmpresaEnPeticion::Valida(IdEmpresa::nuevo(7));
        for (ruta, cabecera, esperada) in [
            ("/api/v1/empresa", Some(" 7 "), valida),
            ("/api/v1/empresa", None, EmpresaEnPeticion::Ausente),
            ("/api/v1/empresa", Some("siete"), EmpresaEnPeticion::MalFormada),
            ("/api/v1/empresa", Some("0"), EmpresaEnPeticion::MalFormada),
            ("/api/v1/empresa", Some("-3"), EmpresaEnPeticion::MalFormada),
            ("/eventos?empresa=7", None, valida),
            ("/api/v1/eventos?x=1&empresa=7", None, valida),
            ("/api/v1/eventos?empresa=x", None, EmpresaEnPeticion::MalFormada),
            ("/api/v1/eventos", None, EmpresaEnPeticion::Ausente),
            // La cabecera manda sobre la consulta.
            ("/api/v1/eventos?empresa=8", Some("7"), valida),
            // Fuera de /eventos, la consulta no cuenta (la empresa no se pasa por la URL).
            ("/api/v1/empresa?empresa=7", None, EmpresaEnPeticion::Ausente),
        ] {
            assert_eq!(
                empresa_pedida(&peticion(Method::GET, ruta, cabecera)),
                esperada,
                "{ruta} {cabecera:?}"
            );
        }
    }

    #[test]
    fn solo_los_post_publicos_que_crean_cuentas_o_usan_codigos_tienen_limite() {
        for ruta in [
            "/api/v1/registro/invitacion",
            "/api/v1/registro/invitacion/consulta",
            "/api/v1/auth/enlace",
            "/auth/enlace/consulta",
        ] {
            assert!(es_publica_limitada(&peticion(Method::POST, ruta, None)), "{ruta}");
        }
        for (metodo, ruta) in [
            (Method::GET, "/api/v1/registro/invitacion"),
            (Method::POST, "/api/v1/auth/sesion"),
            (Method::POST, "/api/v1/invitaciones"),
        ] {
            assert!(
                !es_publica_limitada(&peticion(metodo.clone(), ruta, None)),
                "{metodo} {ruta}"
            );
        }
    }
}
