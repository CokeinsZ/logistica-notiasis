//! EMP-19 · La exportación de los datos de una empresa con PostgreSQL real y el rol `notiasis_app` (RLS): el propietario
//! descarga un ZIP con un CSV por tabla, los comprobantes tal como se subieron y un LEEME que explica cada archivo,
//! sin secretos ni nada de otra empresa y con las horas en la de la empresa; un administrador que no es el
//! propietario no puede; queda en la auditoría; no se arman más de dos a la vez. Desde la consola sale lo mismo, el
//! LEEME dice qué comprobantes ya no estaban en el disco y se deja de escribir si quien recibe se va.

#![allow(clippy::unwrap_used)]

mod comun;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use app::exportacion::{self, ErrorExportacion, ErrorZip, Solicitante};
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use comun::{Entorno, Persona, carpeta_de_archivos, leer_zip, pedido_recibido};
use http_body_util::BodyExt;
use nucleo::{IdEmpresa, Telefono};
use pedidos::api::PedidoRecibido;
use serde_json::{Value, json};
use tokio::runtime::Handle;
use tower::ServiceExt;

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1];
const RUTA: &str = "/api/v1/empresa/exportacion";

/// Un pedido de un cliente, creado a una hora (UTC).
fn pedido(id: i64, creado: &str, celular: &str, nombre: &str) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: creado.parse().unwrap(),
        nombre_cliente: nombre.into(),
        telefono: celular[2..].into(),
        celular: Telefono::guardado(celular),
        ..pedido_recibido(id)
    }
}

/// La Tienda Ñandú (la que exporta), con dos pedidos, un anticipo con su comprobante, una cuenta de Dropi y un
/// administrador que no es el propietario; y otra empresa con lo suyo.
struct Escenario {
    duena: Persona,
    admin: Persona,
    empresa: i64,
    comprobante: i64,
}

async fn escenario(e: &Entorno) -> Escenario {
    let duena = e.empresa_con_propietario("Tienda Ñandú", "duena.a").await;
    let empresa = duena.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta Ñandú").await;
    e.registrar(
        &fuente,
        &[
            pedido(
                9101,
                "2026-12-01T15:00:00Z",
                "573001112233",
                "=HYPERLINK(\"http://x\")",
            ),
            pedido(9102, "2026-12-02T15:00:00Z", "573004445555", "Laura Gómez"),
        ],
    )
    .await;
    sqlx::query(
        "INSERT INTO dropi.cuenta (empresa_id, fuente_id, pais, nombre, token_cifrado, token_final) \
         VALUES ($1, $2, 'CO', 'Principal', decode(repeat('ab', 40), 'hex'), 'wxyz')",
    )
    .bind(empresa)
    .bind(fuente.id)
    .execute(&e.base.propietario)
    .await
    .unwrap();
    let r = e.subir("pago.jpg", JPEG.to_vec(), &duena).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let comprobante = r.cuerpo["id"].as_i64().unwrap();
    let id = e.id_del_pedido(9101, &duena).await;
    let r = e
        .pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{id}/anticipos"),
            Some(json!({ "monto": 20000, "medio": "nequi", "comprobante_id": comprobante })),
            Some(&duena),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let admin = e.invitar(&duena, "admin.a", "administrador", None).await;

    let otro = e.empresa_con_propietario("Tienda Otra", "dueno.b").await;
    let fuente = e.fuente(otro.empresa.unwrap(), "Cuenta Otra").await;
    e.registrar(
        &fuente,
        &[pedido(
            9201,
            "2026-12-01T15:00:00Z",
            "573009998888",
            "Cliente De Otra",
        )],
    )
    .await;
    let r = e.subir("otro.jpg", JPEG.to_vec(), &otro).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);

    Escenario {
        duena,
        admin,
        empresa,
        comprobante,
    }
}

/// La primera línea de un CSV (sus encabezados).
fn encabezados(csv: &str) -> &str {
    csv.lines().next().unwrap_or_default()
}

#[tokio::test]
async fn el_propietario_descarga_todo_en_un_zip_sin_secretos_ni_nada_de_otra_empresa() {
    let e = Entorno::nuevo().await;
    let s = escenario(&e).await;

    // Un administrador que no es el propietario, no.
    let r = e.pedir(Method::GET, RUTA, None, Some(&s.admin)).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::FORBIDDEN, "solo_propietario")
    );

    let (estado, cabeceras, cuerpo) = e.descargar(RUTA, &s.duena).await;
    assert_eq!(estado, StatusCode::OK);
    assert_eq!(cabeceras[header::CONTENT_TYPE], "application/zip");
    assert_eq!(cabeceras[header::CACHE_CONTROL], "no-store");
    let disposicion = cabeceras[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        disposicion.starts_with("attachment; filename=\"notiasis-tienda-nandu-20")
            && disposicion.ends_with(".zip\""),
        "{disposicion}"
    );

    // Todos los CSV, cada uno con su descripción en el LEEME, y el comprobante tal como se subió.
    let archivos: BTreeMap<String, Vec<u8>> = leer_zip(&cuerpo).into_iter().collect();
    for (nombre, _) in exportacion::DESCRIPCIONES {
        assert!(archivos.contains_key(*nombre), "falta {nombre}");
    }
    for nombre in archivos.keys().filter(|n| n.ends_with(".csv")) {
        assert!(
            exportacion::descripcion(nombre).is_some(),
            "{nombre} no tiene su descripción en el LEEME"
        );
    }
    assert_eq!(archivos[&format!("comprobantes/{}.jpg", s.comprobante)], JPEG);
    assert_eq!(
        archivos.len(),
        exportacion::DESCRIPCIONES.len() + 2,
        "{:?}",
        archivos.keys()
    );

    let texto = |nombre: &str| String::from_utf8(archivos[nombre].clone()).unwrap();
    let pedidos = texto("pedidos/pedidos.csv");
    assert!(pedidos.starts_with("\u{feff}\"id\";"), "{pedidos}");
    assert!(pedidos.contains("\"9101\"") && pedidos.contains("\"9102\""));
    // Ninguna celda que una hoja de cálculo tome por fórmula.
    assert!(pedidos.contains("\"'=HYPERLINK(\"\"http://x\"\")\""), "{pedidos}");
    // La hora de la empresa (Bogotá) con su diferencia con UTC.
    assert!(pedidos.contains("2026-12-01 10:00:00-05"), "{pedidos}");
    assert!(texto("empresa/empresa.csv").contains("\"Tienda Ñandú\""));
    assert!(texto("empresa/miembros.csv").contains("\"Persona admin.a\""));
    assert!(texto("dropi/cuentas.csv").contains("\"wxyz\""));
    assert!(texto("gestion/anticipos.csv").contains("\"20000\""));
    assert!(texto("envios/catalogo_de_municipios.csv").contains("Bogot"));
    // Las IP de la auditoría, sin la máscara.
    let auditoria = texto("auditoria/auditoria.csv");
    assert!(auditoria.contains("\"invitacion.creada\""), "{auditoria}");
    assert!(!auditoria.contains("/32\""), "{auditoria}");

    // Sin secretos ni nada de la otra empresa.
    for (nombre, contenido) in &archivos {
        let contenido = String::from_utf8_lossy(contenido);
        if nombre.ends_with(".csv") {
            for secreto in ["\"token_cifrado\"", "\"token_hash\"", "\"ruta\""] {
                assert!(
                    !encabezados(&contenido).contains(secreto),
                    "{nombre} tiene la columna {secreto}"
                );
            }
        }
        for ajeno in ["Tienda Otra", "Cuenta Otra", "Cliente De Otra", "9201"] {
            assert!(!contenido.contains(ajeno), "{nombre} tiene «{ajeno}»");
        }
    }

    let leeme = texto("LEEME.txt");
    assert!(
        leeme.starts_with("DATOS DE TIENDA ÑANDÚ EN LOGISTICA NOTIASIS\r\n"),
        "{leeme}"
    );
    assert!(
        leeme.contains("\r\npedidos/pedidos.csv (2 filas): Los pedidos"),
        "{leeme}"
    );
    assert!(leeme.contains("(hora de America/Bogota)"), "{leeme}");
    assert!(leeme.contains("van en la hora de America/Bogota"), "{leeme}");
    assert!(!leeme.contains("no estaban en el servidor"), "{leeme}");

    // En la auditoría: quién y desde dónde, solo con cuentas.
    let (usuario, despues): (Option<i64>, Value) = sqlx::query_as(
        "SELECT usuario_id, despues FROM auditoria.registro WHERE empresa_id = $1 AND accion = 'empresa.exportada'",
    )
    .bind(s.empresa)
    .fetch_one(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(usuario, Some(s.duena.id));
    assert_eq!(despues["comprobantes"], 1);
    assert_eq!(despues["archivos"], exportacion::DESCRIPCIONES.len());
    assert!(despues["filas"].as_u64().unwrap() > 2, "{despues}");
    e.terminar().await;
}

/// Pide la exportación sin leer la respuesta: mientras nadie la lea, su turno sigue ocupado.
async fn pedir_sin_leer(e: &Entorno, quien: &Persona) -> axum::response::Response {
    let peticion = Request::builder()
        .uri(RUTA)
        .header(header::COOKIE, &quien.cookie)
        .header("x-notiasis-empresa", quien.empresa.unwrap().to_string())
        .body(Body::empty())
        .unwrap();
    e.app.clone().oneshot(peticion).await.unwrap()
}

#[tokio::test]
async fn no_se_arman_mas_de_dos_exportaciones_a_la_vez() {
    let e = Entorno::nuevo().await;
    let s = escenario(&e).await;

    let primera = pedir_sin_leer(&e, &s.duena).await;
    let segunda = pedir_sin_leer(&e, &s.duena).await;
    assert_eq!(
        (primera.status(), segunda.status()),
        (StatusCode::OK, StatusCode::OK)
    );
    let tercera = pedir_sin_leer(&e, &s.duena).await;
    assert_eq!(tercera.status(), StatusCode::TOO_MANY_REQUESTS);
    let cuerpo = tercera.into_body().collect().await.unwrap().to_bytes();
    let cuerpo: Value = serde_json::from_slice(&cuerpo).unwrap();
    assert_eq!(cuerpo["codigo"], "exportacion_en_curso");

    // Al cerrar las descargas, sus turnos se liberan.
    drop((primera, segunda));
    let mut estado = StatusCode::TOO_MANY_REQUESTS;
    for _ in 0..50 {
        estado = pedir_sin_leer(&e, &s.duena).await.status();
        if estado == StatusCode::OK {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(estado, StatusCode::OK);
    e.terminar().await;
}

/// El ZIP entero de una exportación preparada, como lo escribe el comando de la consola.
async fn escribir(preparada: exportacion::Exportacion) -> (Vec<u8>, Result<exportacion::Resumen, ErrorZip>) {
    let runtime = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut zip = Vec::new();
        let resumen =
            exportacion::escribir_zip(preparada, Path::new(&carpeta_de_archivos()), &runtime, |parte| {
                zip.extend(parte);
                true
            });
        (zip, resumen)
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn desde_la_consola_sale_lo_mismo_y_el_leeme_dice_que_comprobantes_faltan() {
    let e = Entorno::nuevo().await;
    let s = escenario(&e).await;
    let empresa = IdEmpresa::nuevo(s.empresa);
    // El comprobante ya no está en el disco.
    let ruta: String = sqlx::query_scalar("SELECT ruta FROM archivos.archivo WHERE id = $1")
        .bind(s.comprobante)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    std::fs::remove_file(Path::new(&carpeta_de_archivos()).join(ruta)).unwrap();

    let preparada = exportacion::preparar(&e.base.app, empresa, Solicitante::Consola)
        .await
        .unwrap();
    assert!(
        preparada.nombre_del_zip().starts_with("notiasis-tienda-nandu-"),
        "{}",
        preparada.nombre_del_zip()
    );
    let (zip, resumen) = escribir(preparada).await;
    let resumen = resumen.unwrap();
    assert_eq!(resumen.comprobantes, 0);
    assert_eq!(resumen.sin_contenido, [s.comprobante]);
    assert_eq!(resumen.csv, exportacion::DESCRIPCIONES.len());
    assert_eq!(resumen.bytes, zip.len() as u64);
    let archivos: BTreeMap<String, Vec<u8>> = leer_zip(&zip).into_iter().collect();
    assert_eq!(
        archivos.len(),
        exportacion::DESCRIPCIONES.len() + 1,
        "{:?}",
        archivos.keys()
    );
    let leeme = String::from_utf8(archivos["LEEME.txt"].clone()).unwrap();
    assert!(
        leeme.contains(&format!(
            "Estos no estaban en el servidor y no van en el ZIP: {}.",
            s.comprobante
        )),
        "{leeme}"
    );
    assert!(leeme.contains("(0 archivos)"), "{leeme}");
    // La consola queda en la auditoría, sin persona.
    let quienes: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT usuario_id FROM auditoria.registro WHERE empresa_id = $1 AND accion = 'empresa.exportada'",
    )
    .bind(s.empresa)
    .fetch_all(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(quienes, [None]);

    // Si quien recibe se va, se deja de escribir.
    let preparada = exportacion::preparar(&e.base.app, empresa, Solicitante::Consola)
        .await
        .unwrap();
    let runtime = Handle::current();
    let (partes, resultado) = tokio::task::spawn_blocking(move || {
        let mut partes = 0;
        let resultado =
            exportacion::escribir_zip(preparada, Path::new(&carpeta_de_archivos()), &runtime, |_| {
                partes += 1;
                partes < 3
            });
        (partes, resultado)
    })
    .await
    .unwrap();
    assert_eq!(partes, 3);
    assert!(matches!(resultado, Err(ErrorZip::Cortado)), "{resultado:?}");

    // Una empresa que no existe.
    let resultado = exportacion::preparar(&e.base.app, IdEmpresa::nuevo(999_999), Solicitante::Consola).await;
    assert!(
        matches!(resultado, Err(ErrorExportacion::NoExiste(999_999))),
        "{resultado:?}"
    );
    e.terminar().await;
}
