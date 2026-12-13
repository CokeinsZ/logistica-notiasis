//! Enrutador HTTP: monta `/api/v1` una sola vez con las rutas de cada módulo y agrega las capas
//! transversales: id de solicitud, trazas (método y ruta, nunca la consulta, que puede traer
//! datos de clientes), tiempo máximo, red para pánicos, cabeceras de seguridad, `Origin` y el
//! acceso (sesión y actor de empresa, ADR 0012).

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::{from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use plataforma::http::{
    ErrorHttp, cabeceras_de_seguridad, hsts, metodo_no_permitido, ruta_no_encontrada, verificar_origen,
};
use tower_http::LatencyUnit;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::{DefaultOnFailure, DefaultOnResponse, MakeSpan, TraceLayer};
use tracing::Level;

use crate::acceso::resolver_acceso;
use crate::composicion::Composicion;
use crate::{exportacion, openapi, operacion, salud, web};

/// Tiempo máximo de una petición.
const TIEMPO_MAXIMO: Duration = Duration::from_secs(30);

/// Un pánico (un error de programación) responde `500` en *Problem Details* y queda en el log,
/// en lugar de cortar la conexión sin respuesta.
fn panico_a_problema(panico: Box<dyn std::any::Any + Send + 'static>) -> Response {
    let mensaje = panico
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panico.downcast_ref::<&str>().copied())
        .unwrap_or("sin mensaje");
    tracing::error!(panico = mensaje, "pánico atendiendo una petición");
    ErrorHttp::interno().into_response()
}

/// Traza de cada petición con su método, su ruta sin la consulta y su id de solicitud.
#[derive(Debug, Clone, Copy)]
struct SpanPeticion;

impl MakeSpan<Body> for SpanPeticion {
    fn make_span(&mut self, peticion: &Request<Body>) -> tracing::Span {
        let id = peticion
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("-");
        tracing::info_span!("http", metodo = %peticion.method(), ruta = %peticion.uri().path(), id = %id)
    }
}

pub fn construir(composicion: &Composicion) -> Router {
    // Las capas corren de afuera hacia adentro: primero `Origin` (rechazo barato), luego el acceso.
    let v1 = Router::new()
        .merge(composicion.envios.rutas())
        .merge(composicion.productos.rutas())
        .merge(composicion.pedidos.rutas())
        .merge(composicion.clientes.rutas())
        .merge(composicion.dropi.rutas())
        .merge(composicion.identidad.rutas())
        .merge(composicion.empresas.rutas())
        .merge(composicion.auditoria.rutas())
        .merge(composicion.configuracion.rutas())
        .merge(composicion.notificaciones.rutas())
        .merge(composicion.archivos.rutas())
        .merge(composicion.gestion.rutas())
        .merge(composicion.reportes.rutas())
        .merge(composicion.cortes.rutas())
        .route(
            "/plataforma/operacion",
            get(operacion::http::operacion_de_la_plataforma).with_state(composicion.operacion.clone()),
        )
        .route(
            "/empresa/exportacion",
            get(exportacion::exportar_empresa).with_state(composicion.exportaciones.clone()),
        )
        .route("/openapi.json", get(openapi::servir))
        .fallback(ruta_no_encontrada)
        .method_not_allowed_fallback(metodo_no_permitido)
        .layer(from_fn_with_state(composicion.acceso.clone(), resolver_acceso))
        .layer(from_fn_with_state(composicion.origenes.clone(), verificar_origen));

    // La salud va sin trazas: Docker la consulta cada 10 segundos y llenaría los logs.
    let salud = Router::new()
        .route("/api/salud/viva", get(salud::viva))
        .route(
            "/api/salud/lista",
            get(salud::lista).with_state(composicion.pool.clone()),
        )
        .route(
            "/api/salud/operacion",
            get(operacion::http::salud_de_la_operacion).with_state(composicion.operacion.clone()),
        );

    // Todo lo que empieza por /api y no existe responde Problem Details; lo demás es el frontend.
    let api = Router::new()
        .nest("/api/v1", v1)
        .route("/api", any(ruta_no_encontrada))
        .route("/api/{*resto}", any(ruta_no_encontrada))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            TIEMPO_MAXIMO,
        ))
        .layer(CatchPanicLayer::custom(panico_a_problema))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(SpanPeticion)
                .on_request(())
                .on_response(
                    DefaultOnResponse::new()
                        .level(Level::INFO)
                        .latency_unit(LatencyUnit::Millis),
                )
                .on_failure(DefaultOnFailure::new().level(Level::WARN)),
        );

    let app = Router::new().merge(salud).merge(api);
    let app = match &composicion.web {
        Some(directorio) => app.fallback_service(web::rutas(directorio)),
        None => app.fallback(ruta_no_encontrada),
    };
    let app = app.layer(from_fn(cabeceras_de_seguridad));
    let app = if composicion.https {
        app.layer(from_fn(hsts))
    } else {
        app
    };
    app.layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
}

#[cfg(test)]
mod pruebas {
    use axum::http::{Method, header};
    use http_body_util::BodyExt;
    use plataforma::configuracion::ConfiguracionApi;
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    use super::*;

    /// Enrutador real con un pool que nunca se conecta: prueba el cableado sin base de datos.
    fn enrutador(url_publica: &str) -> Router {
        enrutador_con_web(url_publica, "/no-existe")
    }

    fn enrutador_con_web(url_publica: &str, web: &str) -> Router {
        let configuracion = ConfiguracionApi::desde(|clave| match clave {
            "NOTIASIS_ENTORNO" => Some("desarrollo".into()),
            "DATABASE_URL" => Some("postgres://nadie@127.0.0.1:1/nada".into()),
            "NOTIASIS_URL_PUBLICA" => Some(url_publica.into()),
            "NOTIASIS_DIRECTORIO_WEB" => Some(web.into()),
            "NOTIASIS_CLAVE_CIFRADO" => Some("MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=".into()),
            _ => None,
        })
        .unwrap();
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(200))
            .connect_lazy("postgres://nadie@127.0.0.1:1/nada")
            .unwrap();
        construir(
            &Composicion::nueva(pool, &configuracion, notificaciones::CentralDeEventos::vacia()).unwrap(),
        )
    }

    async fn pedir(
        app: Router,
        peticion: Request<Body>,
    ) -> (StatusCode, axum::http::HeaderMap, serde_json::Value) {
        let (estado, cabeceras, bytes) = pedir_bytes(app, peticion).await;
        (
            estado,
            cabeceras,
            serde_json::from_str(&bytes).unwrap_or_default(),
        )
    }

    async fn pedir_bytes(
        app: Router,
        peticion: Request<Body>,
    ) -> (StatusCode, axum::http::HeaderMap, String) {
        let respuesta = app.oneshot(peticion).await.unwrap();
        let (partes, cuerpo) = respuesta.into_parts();
        let bytes = cuerpo.collect().await.unwrap().to_bytes();
        (
            partes.status,
            partes.headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    /// Un frontend compilado mínimo, como el de `pnpm build`, en un directorio temporal que se borra
    /// al terminar (aunque la prueba falle).
    struct FrontendDePrueba(std::path::PathBuf);

    impl FrontendDePrueba {
        fn crear() -> Self {
            let raiz = std::env::temp_dir().join(format!(
                "notiasis-web-{}-{}",
                std::process::id(),
                jiff::Timestamp::now().as_nanosecond()
            ));
            for (ruta, contenido) in [
                ("index.html", "inicio"),
                ("404.html", "pagina 404"),
                ("acceso/index.html", "entrar"),
                ("app/index.html", "la app"),
                ("app/equipo/index.html", "la app"),
                ("app/tema.js", "tema"),
                ("_astro/app.123.js", "codigo"),
            ] {
                let archivo = raiz.join(ruta);
                std::fs::create_dir_all(archivo.parent().unwrap()).unwrap();
                std::fs::write(archivo, contenido).unwrap();
            }
            Self(raiz)
        }
    }

    impl Drop for FrontendDePrueba {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn sirve_el_frontend_con_la_spa_la_404_y_sus_cabeceras() {
        let frontend = FrontendDePrueba::crear();
        let app = enrutador_con_web("https://logistica.ejemplo.co", frontend.0.to_str().unwrap());
        for (ruta, estado, cuerpo) in [
            ("/", StatusCode::OK, "inicio"),
            ("/acceso/", StatusCode::OK, "entrar"),
            ("/app", StatusCode::OK, "la app"),
            ("/app/", StatusCode::OK, "la app"),
            ("/app/equipo", StatusCode::OK, "la app"),
            ("/app/equipo/", StatusCode::OK, "la app"),
            ("/app/equipo/miembros", StatusCode::OK, "la app"),
            ("/app/tema.js", StatusCode::OK, "tema"),
            ("/_astro/app.123.js", StatusCode::OK, "codigo"),
            ("/no-existe", StatusCode::NOT_FOUND, "pagina 404"),
        ] {
            let (obtenido, cabeceras, texto) = pedir_bytes(app.clone(), get(ruta)).await;
            assert_eq!((obtenido, texto.as_str()), (estado, cuerpo), "{ruta}");
            let csp = cabeceras[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
            assert!(csp.starts_with("default-src 'self'"), "{ruta}: {csp}");
            assert_eq!(cabeceras[header::X_FRAME_OPTIONS], "DENY", "{ruta}");
            assert_eq!(
                cabeceras[header::STRICT_TRANSPORT_SECURITY],
                "max-age=31536000",
                "{ruta}"
            );
            let cache = if ruta.starts_with("/_astro/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            assert_eq!(cabeceras[header::CACHE_CONTROL], cache, "{ruta}");
            // ASVS 4.1.1: lo que es texto dice su codificación.
            let tipo = if ruta.ends_with(".js") {
                "text/javascript; charset=utf-8"
            } else {
                "text/html; charset=utf-8"
            };
            assert_eq!(cabeceras[header::CONTENT_TYPE], tipo, "{ruta}");
        }
        // /api sigue respondiendo Problem Details, con la política estricta de la API.
        for ruta in ["/api", "/api/no-existe", "/api/v1/no-existe"] {
            let (estado, cabeceras, cuerpo) = pedir(app.clone(), get(ruta)).await;
            assert_eq!(estado, StatusCode::NOT_FOUND, "{ruta}");
            assert_eq!(cuerpo["codigo"], "no_encontrado", "{ruta}");
            assert_eq!(
                cabeceras[header::CONTENT_SECURITY_POLICY],
                "default-src 'none'; frame-ancestors 'none'"
            );
            assert_eq!(cabeceras[header::CACHE_CONTROL], "no-store");
        }
    }

    fn get(ruta: &str) -> Request<Body> {
        Request::get(ruta).body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn la_salud_responde_con_id_de_solicitud_y_cabeceras_de_seguridad() {
        let (estado, cabeceras, cuerpo) =
            pedir(enrutador("https://logistica.ejemplo.co"), get("/api/salud/viva")).await;
        assert_eq!(estado, StatusCode::OK);
        assert_eq!(cuerpo["estado"], "viva");
        assert!(cabeceras.contains_key("x-request-id"));
        assert_eq!(cabeceras[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(cabeceras[header::CACHE_CONTROL], "no-store");
        assert_eq!(cabeceras[header::STRICT_TRANSPORT_SECURITY], "max-age=31536000");
    }

    #[tokio::test]
    async fn sin_https_no_envia_hsts() {
        let (_, cabeceras, _) = pedir(enrutador("http://localhost:8000"), get("/api/salud/viva")).await;
        assert!(!cabeceras.contains_key(header::STRICT_TRANSPORT_SECURITY));
    }

    #[tokio::test]
    async fn sin_base_de_datos_no_esta_lista() {
        let (estado, _, cuerpo) = pedir(enrutador("http://localhost:8000"), get("/api/salud/lista")).await;
        assert_eq!(estado, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(cuerpo["estado"], "sin_base_de_datos");
    }

    #[tokio::test]
    async fn las_rutas_inexistentes_responden_problem_details() {
        for ruta in ["/api/v1/no-existe", "/otra-cosa"] {
            let (estado, cabeceras, cuerpo) = pedir(enrutador("http://localhost:8000"), get(ruta)).await;
            assert_eq!(estado, StatusCode::NOT_FOUND, "{ruta}");
            assert_eq!(cabeceras[header::CONTENT_TYPE], "application/problem+json");
            assert_eq!(cuerpo["codigo"], "no_encontrado");
        }
    }

    #[tokio::test]
    async fn un_metodo_que_la_ruta_no_acepta_responde_problem_details_con_allow() {
        let peticion = Request::builder()
            .method(Method::PATCH)
            .uri("/api/v1/openapi.json")
            .body(Body::empty())
            .unwrap();
        let (estado, cabeceras, cuerpo) = pedir(enrutador("http://localhost:8000"), peticion).await;
        assert_eq!(estado, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(cabeceras[header::CONTENT_TYPE], "application/problem+json");
        assert_eq!(cuerpo["codigo"], "metodo_no_permitido");
        assert!(cabeceras[header::ALLOW].to_str().unwrap().contains("GET"));
    }

    #[tokio::test]
    async fn rechaza_modificaciones_desde_otro_origen() {
        let peticion = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/envios/transportadoras")
            .header(header::ORIGIN, "https://sitio-malicioso.example")
            .body(Body::empty())
            .unwrap();
        let (estado, _, cuerpo) = pedir(enrutador("http://localhost:8000"), peticion).await;
        assert_eq!(estado, StatusCode::FORBIDDEN);
        assert_eq!(cuerpo["codigo"], "origen_invalido");
    }

    #[tokio::test]
    async fn publica_la_especificacion_openapi_con_las_rutas_de_los_modulos() {
        let (estado, _, cuerpo) =
            pedir(enrutador("http://localhost:8000"), get("/api/v1/openapi.json")).await;
        assert_eq!(estado, StatusCode::OK);
        let rutas = cuerpo["paths"].as_object().unwrap();
        for ruta in [
            "/api/salud/viva",
            "/api/salud/lista",
            "/api/v1/envios/transportadoras",
        ] {
            assert!(
                rutas.contains_key(ruta),
                "falta {ruta} en {:?}",
                rutas.keys().collect::<Vec<_>>()
            );
        }
    }

    #[tokio::test]
    async fn si_la_base_no_responde_los_modulos_responden_503() {
        // Con una cookie de sesión, el acceso consulta la base (que no responde).
        let peticion = Request::get("/api/v1/envios/transportadoras")
            .header(header::COOKIE, format!("notiasis_sesion={}", "a".repeat(43)))
            .body(Body::empty())
            .unwrap();
        let (estado, _, cuerpo) = pedir(enrutador("http://localhost:8000"), peticion).await;
        assert_eq!(estado, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(cuerpo["codigo"], "no_disponible");
    }
}
