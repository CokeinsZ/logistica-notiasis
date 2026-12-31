//! EMP-21 · Las pausas activas con PostgreSQL real, el rol `notiasis_app` (RLS) y la API completa: un administrador
//! las programa a quienes confirman; mientras una dura, esa persona no trabaja en la empresa (403 `pausa_activa`),
//! pero sí en sus otras empresas, y sabe cuándo termina; otra empresa no las ve ni las cancela. A quien no tiene otra
//! empresa se le cierra la sesión (401 `pausa_activa`) y no vuelve a entrar hasta que la pausa termine.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

/// La fecha y la hora de Bogotá dentro de `minutos` (la zona de las empresas nuevas).
fn en(minutos: i64) -> (String, String) {
    let momento = TimeZone::get("America/Bogota")
        .unwrap()
        .to_datetime(Timestamp::now() + SignedDuration::from_mins(minutos));
    (momento.date().to_string(), momento.strftime("%H:%M").to_string())
}

async fn programar(
    e: &Entorno,
    admin: &Persona,
    dentro_de: i64,
    minutos: i64,
    usuarios: &[i64],
) -> comun::Respuesta {
    // Si el minuto cambió justo entre la hora escrita y la del servidor, «ya pasó»: se pide con el nuevo.
    for _ in 0..2 {
        let (fecha, hora) = en(dentro_de);
        let r = e
            .pedir(
                Method::POST,
                "/api/v1/pausas",
                Some(json!({ "fecha": fecha, "hora": hora, "minutos": minutos, "usuarios": usuarios })),
                Some(admin),
            )
            .await;
        let ya_paso = r.cuerpo["errores"][0]["mensaje"] == "Esa hora ya pasó: elige una desde ahora.";
        if !ya_paso {
            return r;
        }
    }
    panic!("la hora no dejó de pasar")
}

fn mi_empresa(mias: &Value, empresa: i64) -> &Value {
    mias.as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == empresa)
        .unwrap()
}

#[tokio::test]
async fn una_pausa_activa_detiene_a_quien_confirma_solo_en_esa_empresa_mientras_dura() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let perfil = e.perfil_confirmador(&ana).await;
    let dalia = e.invitar(&ana, "dalia", "confirmador", Some(perfil)).await;
    let eva = e.invitar(&ana, "eva", "confirmador", Some(perfil)).await;
    let (uno, dos) = (ana.empresa.unwrap(), beto.empresa.unwrap());
    // Dalia también confirma en la Tienda Dos.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/invitaciones",
            Some(json!({ "tipo": "personal", "rol": "confirmador" })),
            Some(&beto),
        )
        .await;
    let codigo = r.cuerpo["codigo"].clone();
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/registro/invitacion",
            Some(json!({ "codigo": codigo })),
            Some(&Persona {
                empresa: None,
                ..dalia.clone()
            }),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let dalia_en_dos = Persona {
        empresa: Some(dos),
        ..dalia.clone()
    };

    // Una pausa desde ya: Dalia no trabaja en la Tienda Uno; Eva y la dueña, sí.
    let r = programar(&e, &ana, 0, 15, &[dalia.id]).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let pausa = r.cuerpo[0].clone();
    assert_eq!(pausa["usuario_id"], dalia.id);
    assert_eq!(pausa["nombre"], "Persona dalia");
    assert_eq!(pausa["minutos"], 15);
    assert_eq!(pausa["en_curso"], true);
    let r = e.pedir(Method::GET, "/api/v1/empresa", None, Some(&dalia)).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "pausa_activa"));
    let r = e
        .pedir(
            Method::GET,
            &format!("/api/v1/eventos?empresa={uno}"),
            None,
            Some(&dalia),
        )
        .await;
    assert_ne!(r.estado, StatusCode::OK);
    for quien in [&eva, &ana, &dalia_en_dos] {
        let r = e.pedir(Method::GET, "/api/v1/empresa", None, Some(quien)).await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    }
    // Sabe hasta cuándo, en el selector (que no pide empresa).
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/yo/empresas",
            None,
            Some(&Persona {
                empresa: None,
                ..dalia.clone()
            }),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(mi_empresa(&r.cuerpo, uno)["pausa"]["fin"], pausa["fin"]);
    assert_eq!(mi_empresa(&r.cuerpo, dos)["pausa"], Value::Null);

    // La lista es del administrador; otra empresa no la ve ni la cancela.
    let r = e.pedir(Method::GET, "/api/v1/pausas", None, Some(&ana)).await;
    assert_eq!(r.estado, StatusCode::OK);
    assert_eq!(r.cuerpo["zona"], "America/Bogota");
    assert_eq!(r.cuerpo["pausas"].as_array().unwrap().len(), 1);
    assert_eq!(r.cuerpo["pausas"][0]["id"], pausa["id"]);
    let r = e.pedir(Method::GET, "/api/v1/pausas", None, Some(&eva)).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    let r = e.pedir(Method::GET, "/api/v1/pausas", None, Some(&beto)).await;
    assert_eq!(r.cuerpo["pausas"], json!([]));
    let ruta = format!("/api/v1/pausas/{}", pausa["id"]);
    let r = e.pedir(Method::DELETE, &ruta, None, Some(&beto)).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::NOT_FOUND, "pausa_no_encontrada")
    );
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/pausas",
            Some(json!({ "fecha": "2026-12-01", "hora": "10:00", "minutos": 5, "usuarios": [dalia.id] })),
            Some(&beto),
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.cuerpo);

    // No se cruza con otra; a la dueña no se le programa.
    let r = programar(&e, &ana, 10, 15, &[dalia.id, eva.id]).await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.cuerpo);
    let mensaje = r.cuerpo["errores"][0]["mensaje"].as_str().unwrap();
    assert!(
        mensaje.starts_with("Persona dalia ya tiene una pausa que se cruza"),
        "{mensaje}"
    );
    let r = programar(&e, &ana, 60, 15, &[ana.id]).await;
    assert_eq!(r.codigo(), "datos_invalidos");

    // Terminarla ya le devuelve el trabajo; una para más tarde no la detiene, pero la ve venir.
    let r = e.pedir(Method::DELETE, &ruta, None, Some(&ana)).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let r = e.pedir(Method::GET, "/api/v1/empresa", None, Some(&dalia)).await;
    assert_eq!(r.estado, StatusCode::OK);
    let r = programar(&e, &ana, 30, 10, &[dalia.id, eva.id]).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo.as_array().unwrap().len(), 2);
    assert_eq!(r.cuerpo[0]["en_curso"], false);
    let inicio = r.cuerpo[0]["inicio"].clone();
    let r = e.pedir(Method::GET, "/api/v1/empresa", None, Some(&eva)).await;
    assert_eq!(r.estado, StatusCode::OK);
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/yo/empresas",
            None,
            Some(&Persona {
                empresa: None,
                ..eva.clone()
            }),
        )
        .await;
    assert_eq!(mi_empresa(&r.cuerpo, uno)["pausa"]["inicio"], inicio);

    // Queda en la auditoría.
    let r = e
        .pedir(Method::GET, "/api/v1/auditoria?limite=200", None, Some(&ana))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let acciones: Vec<&str> = r
        .cuerpo
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["accion"].as_str())
        .collect();
    for accion in ["pausa.programada", "pausa.terminada"] {
        assert!(acciones.contains(&accion), "{acciones:?}");
    }
    e.terminar().await;
}

#[tokio::test]
async fn al_empezar_la_pausa_se_cierra_la_sesion_y_no_se_vuelve_a_entrar_hasta_que_termine() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let perfil = e.perfil_confirmador(&ana).await;
    let dalia = e.invitar(&ana, "dalia", "confirmador", Some(perfil)).await;
    let ver = async |quien: &Persona, ruta: &str| e.pedir(Method::GET, ruta, None, Some(quien)).await;
    let entrar = async || {
        let r = e.entrar("dalia", comun::CLAVE).await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        Persona {
            cookie: r.cookie(),
            ..dalia.clone()
        }
    };

    // Una para más tarde no le cierra nada.
    let r = programar(&e, &ana, 30, 10, &[dalia.id]).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(ver(&dalia, "/api/v1/empresa").await.estado, StatusCode::OK);

    // Desde ya: la primera petición, aunque no pida empresa, le cierra la sesión y le dice hasta cuándo.
    let r = programar(&e, &ana, 0, 15, &[dalia.id]).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let (pausa, hasta) = (r.cuerpo[0]["id"].clone(), r.cuerpo[0]["hasta"].clone());
    let sin_empresa = Persona {
        empresa: None,
        ..dalia.clone()
    };
    let r = ver(&sin_empresa, "/api/v1/yo/empresas").await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::UNAUTHORIZED, "pausa_activa"));
    assert_eq!(
        r.cuerpo["title"],
        format!(
            "Estás en una pausa activa hasta las {}. Cuando termine, vuelve a entrar.",
            hasta.as_str().unwrap()
        )
    );
    let r = ver(&dalia, "/api/v1/empresa").await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNAUTHORIZED, "sesion_requerida"),
        "ya no hay sesión"
    );

    // Si entra durante la pausa, tampoco ve nada: ni la empresa, ni los cambios en vivo, ni sus avisos.
    for ruta in [
        "/api/v1/auth/sesion".to_owned(),
        "/api/v1/yo/empresas".to_owned(),
        "/api/v1/avisos".to_owned(),
        "/api/v1/pedidos".to_owned(),
        format!("/api/v1/eventos?empresa={}", dalia.empresa.unwrap()),
    ] {
        let r = ver(&entrar().await, &ruta).await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::UNAUTHORIZED, "pausa_activa"),
            "{ruta}"
        );
    }

    // Al terminar, la sesión de antes no revive: vuelve a entrar con su contraseña.
    let r = e
        .pedir(
            Method::DELETE,
            &format!("/api/v1/pausas/{pausa}"),
            None,
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    assert_eq!(
        ver(&dalia, "/api/v1/empresa").await.estado,
        StatusCode::UNAUTHORIZED
    );
    let de_nuevo = entrar().await;
    assert_eq!(ver(&de_nuevo, "/api/v1/empresa").await.estado, StatusCode::OK);
    e.terminar().await;
}
