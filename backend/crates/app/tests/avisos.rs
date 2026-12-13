//! Avisos internos (NOT-05) por HTTP, con PostgreSQL real y el rol de la aplicación.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{CLAVE, Entorno};
use notificaciones::api::{AvisoNuevo, Avisos, AvisosPg, TipoAviso};
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use serde_json::json;

#[tokio::test]
async fn quien_recibe_un_aviso_lo_marca_como_leido() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;

    // Pedro se registra con el enlace abierto: Ana (administradora) recibe un aviso.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/invitaciones",
            Some(json!({ "tipo": "abierta" })),
            Some(&ana),
        )
        .await;
    let codigo = r.cuerpo["codigo"].as_str().unwrap().to_owned();
    let pedro = json!({ "usuario": "pedro", "nombre": "Pedro", "contrasena": CLAVE });
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/registro/invitacion",
            Some(json!({ "codigo": codigo, "persona": pedro })),
            None,
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);

    let avisos = e.pedir(Method::GET, "/api/v1/avisos", None, Some(&ana)).await;
    let aviso = &avisos.cuerpo.as_array().unwrap()[0];
    assert_eq!(
        (aviso["tipo"].as_str(), aviso["leido"].as_bool()),
        (Some("miembro_pendiente"), Some(false))
    );
    let ruta = format!("/api/v1/avisos/{}/leido", aviso["id"]);

    // Pedro (sin el aviso) no lo puede marcar: para él no existe.
    let r = e.entrar("pedro", CLAVE).await;
    let cookie_pedro = r.cookie();
    let r = e
        .pedir_con(Method::POST, &ruta, None, Some(&cookie_pedro), None)
        .await;
    assert_eq!(r.codigo(), "aviso_no_encontrado", "{:?}", r.cuerpo);

    for _ in 0..2 {
        let r = e.pedir(Method::POST, &ruta, None, Some(&ana)).await;
        assert_eq!(
            r.estado,
            StatusCode::NO_CONTENT,
            "marcarlo otra vez tampoco falla"
        );
    }
    let avisos = e.pedir(Method::GET, "/api/v1/avisos", None, Some(&ana)).await;
    assert_eq!(avisos.cuerpo[0]["leido"], true);

    let r = e
        .pedir(Method::POST, "/api/v1/avisos/999999/leido", None, Some(&ana))
        .await;
    assert_eq!(r.estado, StatusCode::NOT_FOUND);
    let r = e
        .pedir(Method::POST, "/api/v1/avisos/abc/leido", None, Some(&ana))
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::BAD_REQUEST, "ruta_invalida"));

    e.terminar().await;
}

/// El worker avisa con el alcance de sistema de una empresa: sin poder leer los avisos de nadie, no repite un
/// aviso con la misma clave y no puede avisar en nombre de otra empresa.
#[tokio::test]
async fn el_sistema_de_una_empresa_avisa_a_su_gente_y_solo_a_ella() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let aviso = |empresa: i64, para: i64| AvisoNuevo {
        empresa: Some(IdEmpresa::nuevo(empresa)),
        destinatarios: vec![IdUsuario::nuevo(para)],
        tipo: TipoAviso::General,
        titulo: "La cuenta de Dropi se pausó".into(),
        detalle: None,
        enlace: Some("/app/dropi".into()),
        clave: Some("dropi.pausa:1:100".into()),
    };
    let uno = ana.empresa.unwrap();
    for _ in 0..2 {
        let mut c = e.como_sistema(uno).await;
        AvisosPg.avisar(&mut c, aviso(uno, ana.id)).await.unwrap();
        c.confirmar().await.unwrap();
    }
    let avisos = e.pedir(Method::GET, "/api/v1/avisos", None, Some(&ana)).await;
    assert_eq!(
        avisos.cuerpo.as_array().unwrap().len(),
        1,
        "con la misma clave, uno solo"
    );

    let mut c = e.como_sistema(uno).await;
    let otra = AvisosPg
        .avisar(&mut c, aviso(beto.empresa.unwrap(), beto.id))
        .await;
    assert_eq!(otra, Err(ErrorPersistencia::FueraDeAlcance));
    drop(c);
    let avisos = e.pedir(Method::GET, "/api/v1/avisos", None, Some(&beto)).await;
    assert_eq!(avisos.cuerpo, json!([]));

    e.terminar().await;
}
