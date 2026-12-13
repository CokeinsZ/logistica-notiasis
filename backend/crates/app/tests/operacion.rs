//! OPS-03 · La operación con PostgreSQL real: el panel de la superadministración (respaldos, worker y cada
//! empresa con su actividad y su cuenta de Dropi), la salud pública para un monitor externo (sin detalles ni las
//! empresas) y las alertas del worker a los superadministradores, una por problema y por día.

#![allow(clippy::unwrap_used)]

mod comun;

use std::path::PathBuf;
use std::sync::Arc;

use app::enrutador;
use app::operacion::alertas::RevisarOperacion;
use axum::http::{Method, StatusCode};
use comun::{Entorno, pedido_recibido};
use jiff::{Timestamp, ToSpan};
use nucleo::RelojSistema;
use pedidos::api::PedidoRecibido;
use serde_json::Value;
use trabajos::{Manejador, TrabajoTomado};

/// El `estado.json` del servicio `respaldo`, con un respaldo y una prueba de hace un rato y sin copia externa.
fn estado_de_respaldos() -> PathBuf {
    let carpeta = std::env::temp_dir().join(format!("notiasis-pruebas-operacion-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).unwrap();
    let hace_un_rato = (Timestamp::now() - 20.minutes()).to_string();
    let ruta = carpeta.join("estado.json");
    std::fs::write(
        &ruta,
        format!(
            r#"{{"respaldo": {{"ok": true, "fin": "{hace_un_rato}", "ultimo_ok": "{hace_un_rato}", "error": null,
                              "archivo": "notiasis-hora.dump", "bytes": 4096, "filas": 300}},
                "prueba": {{"ok": true, "fin": "{hace_un_rato}", "ultimo_ok": "{hace_un_rato}", "error": null}}}}"#
        ),
    )
    .unwrap();
    ruta
}

fn tomado() -> TrabajoTomado {
    TrabajoTomado {
        id: 1,
        empresa: None,
        tipo: "operacion.revisar".into(),
        carga: serde_json::json!({}),
        intentos: 1,
    }
}

fn claves(cuerpo: &Value) -> Vec<(String, bool)> {
    cuerpo["problemas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["clave"].as_str().unwrap().to_owned(),
                p["grave"].as_bool().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn la_superadministracion_ve_la_operacion_y_el_worker_avisa_lo_grave() {
    let mut e = Entorno::nuevo().await;
    let soporte = e.superadministrador("soporte").await;
    let dueno = e.empresa_con_propietario("Tienda Notiasis", "dueno").await;
    let empresa = dueno.empresa.unwrap();
    e.empresa_con_propietario("Tienda quieta", "otra").await;
    let p = e.base.propietario.clone();

    // Sin el estado de los respaldos ni trabajos terminados: grave.
    let r = e.pedir(Method::GET, "/api/salud/operacion", None, None).await;
    assert_eq!(r.estado, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.cuerpo["estado"], "revisar");

    // Respaldos al día y el worker trabajando: bien, aunque una empresa tenga problemas con Dropi (eso es de ella).
    e.composicion.operacion.estado_respaldos = estado_de_respaldos();
    e.app = enrutador::construir(&e.composicion);
    sqlx::query(
        "INSERT INTO trabajos.trabajo (tipo, estado, intentos, terminado_en) \
         VALUES ('cortes.programados', 'completado', 1, now())",
    )
    .execute(&p)
    .await
    .unwrap();
    let fuente = e.fuente(empresa, "Cuenta principal").await;
    e.registrar(
        &fuente,
        &[PedidoRecibido {
            creado_en: Timestamp::now() - 1.hour(),
            ..pedido_recibido(1001)
        }],
    )
    .await;
    let cuenta: i64 = sqlx::query_scalar(
        "INSERT INTO dropi.cuenta (empresa_id, fuente_id, pais, nombre, token_cifrado, token_final, \
                                   token_rechazado_en, creado_en) \
         VALUES ($1, $2, 'CO', 'Principal', decode(repeat('00', 40), 'hex'), 'abcd', now(), now() - interval '1 day') \
         RETURNING id",
    )
    .bind(empresa)
    .bind(fuente.id)
    .fetch_one(&p)
    .await
    .unwrap();
    let r = e.pedir(Method::GET, "/api/salud/operacion", None, None).await;
    assert_eq!(
        (r.estado, r.cuerpo["estado"].as_str()),
        (StatusCode::OK, Some("bien"))
    );

    // El panel: la copia externa sin configurar solo se muestra; el token rechazado es grave.
    let r = e
        .pedir(Method::GET, "/api/v1/plataforma/operacion", None, Some(&soporte))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["bien"], false);
    assert_eq!(
        claves(&r.cuerpo),
        [(format!("dropi.{cuenta}"), true), ("remoto".to_owned(), false)]
    );
    assert_eq!(r.cuerpo["respaldos"]["leido"], true);
    assert_eq!(r.cuerpo["respaldos"]["respaldo"]["bytes"], 4096);
    assert!(r.cuerpo["respaldos"]["remoto"].is_null());
    assert_eq!(r.cuerpo["worker"]["pendientes"], 0);
    let empresas = r.cuerpo["empresas"].as_array().unwrap();
    assert_eq!(empresas.len(), 2);
    let tienda = empresas.iter().find(|x| x["id"] == empresa).unwrap();
    assert_eq!(tienda["nombre"], "Tienda Notiasis");
    assert_eq!(tienda["estado"], "activa");
    assert_eq!(tienda["miembros_activos"], 1);
    assert_eq!(tienda["pedidos_semana"], 1);
    assert_eq!(tienda["gestiones_semana"], 0);
    assert_eq!(tienda["cuentas"][0]["token_rechazado"], true);
    assert!(tienda["cuentas"][0]["ultima_vuelta"].is_null());

    // Solo la superadministración: sin sesión, 401; con una empresa, la ruta no existe.
    let r = e
        .pedir(Method::GET, "/api/v1/plataforma/operacion", None, None)
        .await;
    assert_eq!(r.estado, StatusCode::UNAUTHORIZED);
    let r = e
        .pedir(Method::GET, "/api/v1/plataforma/operacion", None, Some(&dueno))
        .await;
    assert_eq!(r.estado, StatusCode::NOT_FOUND);

    // El worker avisa lo grave a los superadministradores, una vez al día por problema.
    let revisar = RevisarOperacion {
        operacion: e.composicion.operacion.clone(),
        reloj: Arc::new(RelojSistema),
    };
    revisar.ejecutar(&tomado()).await.unwrap();
    revisar.ejecutar(&tomado()).await.unwrap();
    let avisos = e.pedir(Method::GET, "/api/v1/avisos", None, Some(&soporte)).await;
    let avisos = avisos.cuerpo.as_array().unwrap();
    assert_eq!(avisos.len(), 1, "{avisos:?}");
    assert_eq!(
        avisos[0]["titulo"],
        "«Tienda Notiasis»: Dropi rechazó el token de la cuenta «Principal»"
    );
    assert_eq!(avisos[0]["enlace"], "/app/plataforma?seccion=operacion");
    // La empresa no ve los avisos de la plataforma.
    let avisos_del_dueno = e.pedir(Method::GET, "/api/v1/avisos", None, Some(&dueno)).await;
    assert!(
        avisos_del_dueno
            .cuerpo
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["enlace"] != "/app/plataforma?seccion=operacion")
    );

    // Con la empresa inhabilitada, su cuenta de Dropi ya no es problema.
    let r = e
        .pedir(
            Method::PATCH,
            &format!("/api/v1/plataforma/empresas/{empresa}"),
            Some(serde_json::json!({ "accion": "suspender", "motivo": "Falta de pago" })),
            Some(&soporte),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    let r = e
        .pedir(Method::GET, "/api/v1/plataforma/operacion", None, Some(&soporte))
        .await;
    assert_eq!(r.cuerpo["bien"], true, "{:?}", r.cuerpo["problemas"]);
    e.terminar().await;
}
