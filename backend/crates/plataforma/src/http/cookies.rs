//! Cookie de sesión: `__Host-notiasis_sesion` (`Secure`) cuando el sitio va por HTTPS; en desarrollo por
//! HTTP, `notiasis_sesion` sin `Secure`. Siempre `HttpOnly`, `SameSite=Strict` y `Path=/`.

use axum::http::{HeaderMap, HeaderValue, header};

pub const COOKIE_HTTPS: &str = "__Host-notiasis_sesion";
pub const COOKIE_HTTP: &str = "notiasis_sesion";

pub fn nombre_cookie(https: bool) -> &'static str {
    if https { COOKIE_HTTPS } else { COOKIE_HTTP }
}

/// Valor de una cookie de la petición.
pub fn leer_cookie<'a>(cabeceras: &'a HeaderMap, nombre: &str) -> Option<&'a str> {
    cabeceras
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|valor| valor.to_str().ok())
        .flat_map(|valor| valor.split(';'))
        .filter_map(|par| par.trim().split_once('='))
        .find(|(clave, _)| *clave == nombre)
        .map(|(_, valor)| valor)
}

/// `Set-Cookie` de una sesión. `max_edad` en segundos (con «Recordarme»); sin ella, la cookie
/// muere al cerrar el navegador (la sesión del servidor vence igual a las 12 h sin uso).
pub fn cookie_de_sesion(valor: &str, https: bool, max_edad: Option<u64>) -> Option<HeaderValue> {
    let mut cookie = format!(
        "{}={valor}; Path=/; HttpOnly; SameSite=Strict",
        nombre_cookie(https)
    );
    if https {
        cookie.push_str("; Secure");
    }
    if let Some(segundos) = max_edad {
        cookie.push_str(&format!("; Max-Age={segundos}"));
    }
    HeaderValue::from_str(&cookie).ok()
}

/// `Set-Cookie` que borra la cookie de sesión: los mismos atributos, vacía y con `Max-Age=0` (la
/// prueba `la_cookie_borrada_tiene_los_mismos_atributos` lo comprueba).
pub fn cookie_borrada(https: bool) -> HeaderValue {
    if https {
        HeaderValue::from_static(
            "__Host-notiasis_sesion=; Path=/; HttpOnly; SameSite=Strict; Secure; Max-Age=0",
        )
    } else {
        HeaderValue::from_static("notiasis_sesion=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0")
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_la_cookie_correcta_entre_varias() {
        let mut cabeceras = HeaderMap::new();
        cabeceras.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; notiasis_sesion=abc; notiasis_sesionx=no"),
        );
        assert_eq!(leer_cookie(&cabeceras, "notiasis_sesion"), Some("abc"));
        assert_eq!(leer_cookie(&cabeceras, "otra"), None);
    }

    #[test]
    fn la_cookie_segura_lleva_sus_atributos() {
        let cookie = cookie_de_sesion("t", true, Some(60)).unwrap();
        assert_eq!(
            cookie,
            "__Host-notiasis_sesion=t; Path=/; HttpOnly; SameSite=Strict; Secure; Max-Age=60"
        );
        assert_eq!(
            cookie_de_sesion("t", false, None).unwrap(),
            "notiasis_sesion=t; Path=/; HttpOnly; SameSite=Strict"
        );
    }

    #[test]
    fn la_cookie_borrada_tiene_los_mismos_atributos() {
        for https in [true, false] {
            assert_eq!(
                cookie_borrada(https),
                cookie_de_sesion("", https, Some(0)).unwrap(),
                "https: {https}"
            );
        }
    }
}
