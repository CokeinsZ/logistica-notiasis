//! Cambios en vivo (NOT-04) con `LISTEN`/`NOTIFY` reales: una conexión SSE solo recibe los eventos
//! de su empresa.

#![allow(clippy::unwrap_used)]

mod comun;

use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use comun::{Entorno, Persona};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

/// Lee del flujo hasta el próximo evento `cambio` y devuelve su tema (o `None` si no llega).
async fn proximo_cambio(cuerpo: &mut Body, espera: Duration) -> Option<String> {
    let mut texto = String::new();
    loop {
        let marco = tokio::time::timeout(espera, cuerpo.frame()).await.ok()??.ok()?;
        if let Ok(datos) = marco.into_data() {
            texto.push_str(&String::from_utf8_lossy(&datos));
        }
        while let Some(fin) = texto.find("\n\n") {
            let evento: String = texto.drain(..fin + 2).collect();
            if evento.contains("event: cambio") {
                return evento
                    .lines()
                    .find_map(|l| l.strip_prefix("data: "))
                    .map(str::to_owned);
            }
        }
    }
}

async fn editar_empresa(e: &Entorno, persona: &Persona, nombre: &str) {
    let r = e
        .pedir(
            Method::PUT,
            "/api/v1/empresa",
            Some(json!({ "nombre": nombre })),
            Some(persona),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
}

#[tokio::test]
async fn cada_conexion_solo_recibe_los_cambios_de_su_empresa() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Empresa A", "vivo.a").await;
    let b = e.empresa_con_propietario("Empresa B", "vivo.b").await;

    // La empresa va en la URL porque EventSource no envía cabeceras.
    let peticion = Request::get(format!("/api/v1/eventos?empresa={}", a.empresa.unwrap()))
        .header(header::COOKIE, &a.cookie)
        .body(Body::empty())
        .unwrap();
    let respuesta = e.app.clone().oneshot(peticion).await.unwrap();
    assert_eq!(respuesta.status(), StatusCode::OK);
    assert_eq!(respuesta.headers()[header::CONTENT_TYPE], "text/event-stream");
    let mut cuerpo = respuesta.into_body();

    // La escucha arranca en segundo plano: se espera a que llegue un cambio de A.
    let mut listo = false;
    for intento in 0..20 {
        editar_empresa(&e, &a, &format!("Empresa A {intento}")).await;
        if proximo_cambio(&mut cuerpo, Duration::from_millis(250))
            .await
            .is_some()
        {
            listo = true;
            break;
        }
    }
    assert!(listo, "la central de eventos no entregó nada");
    while proximo_cambio(&mut cuerpo, Duration::from_millis(200))
        .await
        .is_some()
    {}

    // Un cambio de B y luego uno de A: lo próximo que llega es el de A (el de B nunca).
    let mut ajustes = e
        .pedir(Method::GET, "/api/v1/configuracion", None, Some(&b))
        .await
        .cuerpo;
    ajustes["monto_anticipo"] = json!(9000);
    assert_eq!(
        e.pedir(Method::PUT, "/api/v1/configuracion", Some(ajustes), Some(&b))
            .await
            .estado,
        StatusCode::OK
    );
    editar_empresa(&e, &a, "Empresa A final").await;
    assert_eq!(
        proximo_cambio(&mut cuerpo, Duration::from_secs(5))
            .await
            .as_deref(),
        Some("empresa")
    );
    assert_eq!(
        proximo_cambio(&mut cuerpo, Duration::from_millis(500)).await,
        None,
        "no llegó nada de la empresa B"
    );

    // Sin ser miembro, la conexión no se abre.
    let ajena = Request::get(format!("/api/v1/eventos?empresa={}", b.empresa.unwrap()))
        .header(header::COOKIE, &a.cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        e.app.clone().oneshot(ajena).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );

    drop(cuerpo);
    e.terminar().await;
}
