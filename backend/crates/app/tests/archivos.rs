//! Comprobantes de anticipo (GES-17) con la aplicación completa: subir, ver con el enlace firmado y que una
//! empresa no vea ni use los de otra.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode, header};
use comun::{Entorno, pedido_recibido};
use serde_json::json;

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1];

#[tokio::test]
async fn un_comprobante_se_sube_y_se_ve_con_su_enlace_firmado() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let b = e.empresa_con_propietario("Empresa B", "dueno.b").await;

    let r = e.subir("recibo%20de%20Laura.jpg", JPEG.to_vec(), &a).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["tipo"], "image/jpeg");
    assert_eq!(r.cuerpo["nombre"], "recibo de Laura.jpg");
    assert_eq!(r.cuerpo["tamano_bytes"], JPEG.len());
    let archivo = r.cuerpo["id"].as_i64().unwrap();
    let url = r.cuerpo["url"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!(
        "/api/v1/archivos/{}/{archivo}?vence=",
        a.empresa.unwrap()
    )));

    // El enlace sirve sin sesión (en un <img src>), con su tipo y sin ejecutar nada.
    let (estado, cabeceras, bytes) = e.abrir(&url).await;
    assert_eq!(estado, StatusCode::OK);
    assert_eq!(bytes, JPEG);
    assert_eq!(cabeceras[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(cabeceras[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(
        cabeceras[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert!(
        cabeceras[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("inline; filename=\"recibo_de_Laura.jpg\"")
    );

    // Cambiar la empresa, el archivo, el vencimiento o la firma: no existe.
    let empresa_b = b.empresa.unwrap();
    let otra_empresa = url.replacen(
        &format!("/archivos/{}/", a.empresa.unwrap()),
        &format!("/archivos/{empresa_b}/"),
        1,
    );
    let (base, firma) = url.split_once("&firma=").unwrap();
    let mas_tarde = {
        let (antes, vence) = base.split_once("vence=").unwrap();
        format!(
            "{antes}vence={}&firma={firma}",
            vence.parse::<i64>().unwrap() + 3600
        )
    };
    for falsa in [
        otra_empresa,
        url.replacen(&format!("/{archivo}?"), &format!("/{}?", archivo + 1), 1),
        mas_tarde,
        format!("{base}&firma=AAAA"),
        base.to_owned(),
    ] {
        let (estado, _, _) = e.abrir(&falsa).await;
        assert!(
            matches!(estado, StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST),
            "{falsa}: {estado}"
        );
    }
    let (estado, _, _) = e
        .abrir(&format!(
            "/api/v1/archivos/{}/{archivo}?vence=1&firma=x",
            a.empresa.unwrap()
        ))
        .await;
    assert_eq!(estado, StatusCode::NOT_FOUND);
    e.terminar().await;
}

#[tokio::test]
async fn solo_imagenes_o_pdf_de_hasta_10_mb_y_de_quien_gestiona() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let r = e.subir("x.jpg", b"<svg onload=alert(1)>".to_vec(), &a).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "tipo_de_archivo")
    );
    let r = e.subir("vacio.pdf", Vec::new(), &a).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "archivo_vacio")
    );
    let mut grande = b"%PDF-1.7\n".to_vec();
    grande.resize(10 * 1024 * 1024 + 1, b' ');
    let r = e.subir("grande.pdf", grande, &a).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::PAYLOAD_TOO_LARGE, "archivo_grande")
    );
    let r = e.subir("pago.pdf", b"%PDF-1.7\n%%EOF".to_vec(), &a).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["tipo"], "application/pdf");

    let lector = e.invitar(&a, "lector", "confirmador", None).await;
    let r = e.subir("x.jpg", JPEG.to_vec(), &lector).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    e.terminar().await;
}

#[tokio::test]
async fn el_anticipo_lleva_su_comprobante_y_no_uno_de_otra_empresa() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let b = e.empresa_con_propietario("Empresa B", "dueno.b").await;
    let fuente = e.fuente(a.empresa.unwrap(), "Cuenta A").await;
    e.registrar(&fuente, &[pedido_recibido(91_000_001)]).await;
    let pedido = e.id_del_pedido(91_000_001, &a).await;
    let de_b = e.subir("b.jpg", JPEG.to_vec(), &b).await.cuerpo["id"]
        .as_i64()
        .unwrap();
    let de_a = e.subir("a.jpg", JPEG.to_vec(), &a).await.cuerpo["id"]
        .as_i64()
        .unwrap();

    let anticipo = |comprobante: i64| {
        let ruta = format!("/api/v1/pedidos/{pedido}/anticipos");
        let a = a.clone();
        let e = &e;
        async move {
            e.pedir(
                Method::POST,
                &ruta,
                Some(json!({ "monto": 20000, "medio": "nequi", "comprobante_id": comprobante })),
                Some(&a),
            )
            .await
        }
    };
    let r = anticipo(de_b).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos"),
        "{:?}",
        r.cuerpo
    );
    let r = anticipo(de_a).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);

    // La ficha trae el comprobante con un enlace que sirve.
    let ficha = e
        .pedir(
            Method::GET,
            &format!("/api/v1/pedidos/{pedido}/gestion"),
            None,
            Some(&a),
        )
        .await
        .cuerpo;
    let comprobante = &ficha["anticipo"]["comprobante"];
    assert_eq!(comprobante["tipo"], "image/jpeg");
    assert_eq!(comprobante["nombre"], "a.jpg");
    let (estado, _, bytes) = e.abrir(comprobante["url"].as_str().unwrap()).await;
    assert_eq!((estado, bytes.as_slice()), (StatusCode::OK, JPEG));
    e.terminar().await;
}
