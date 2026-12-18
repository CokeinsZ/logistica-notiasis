//! Los motivos de cancelación (CFG-04, GES-06, REP-07) con PostgreSQL real y el rol `notiasis_app` (RLS): el
//! administrador los crea y los ordena, con motivos activos cancelar pide uno, el motivo se ve en la ficha y en «Por
//! pasar a Dropi», uno ya usado no se borra, otra empresa no los ve ni los usa, y el desempeño los cuenta por
//! producto con los mismos cancelados que el equipo.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use pedidos::api::{Fuente, LineaRecibida, PedidoRecibido};
use serde_json::{Value, json};

struct Empresa {
    e: Entorno,
    admin: Persona,
    dalia: Persona,
    fuente: Fuente,
}

async fn empresa() -> Empresa {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let perfil = e.perfil_confirmador(&admin).await;
    let dalia = e.invitar(&admin, "dalia", "confirmador", Some(perfil)).await;
    let fuente = e.fuente(admin.empresa.unwrap(), "Tienda Colombia").await;
    Empresa {
        e,
        admin,
        dalia,
        fuente,
    }
}

impl Empresa {
    async fn pedido(&self, recibido: PedidoRecibido) -> i64 {
        let id_externo = recibido.id_externo;
        self.e.registrar(&self.fuente, &[recibido]).await;
        self.e.id_del_pedido(id_externo, &self.admin).await
    }

    async fn pedir(
        &self,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
        quien: &Persona,
    ) -> comun::Respuesta {
        self.e.pedir(metodo, ruta, cuerpo, Some(quien)).await
    }

    async fn get(&self, ruta: &str, quien: &Persona) -> Value {
        let r = self.pedir(Method::GET, ruta, None, quien).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
        r.cuerpo
    }

    async fn crear(&self, nombre: &str, orden: i16) -> Value {
        let r = self
            .pedir(
                Method::POST,
                "/api/v1/motivos",
                Some(json!({ "nombre": nombre, "orden": orden })),
                &self.admin,
            )
            .await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
        r.cuerpo
    }

    async fn cancelar(&self, pedido: i64, motivo: Option<i64>, quien: &Persona) -> comun::Respuesta {
        self.pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pedido}/gestiones"),
            Some(json!({ "resultado": "cancelado", "motivo_id": motivo })),
            quien,
        )
        .await
    }
}

fn nombres(lista: &Value) -> Vec<&str> {
    lista
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["nombre"].as_str().unwrap())
        .collect()
}

/// Un campo de un error 422.
fn campo(r: &comun::Respuesta) -> &str {
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.cuerpo);
    r.cuerpo["errores"][0]["campo"].as_str().unwrap()
}

#[tokio::test]
async fn el_administrador_los_crea_y_cancelar_pide_uno() {
    let a = empresa().await;
    let sin_motivos = a.pedido(pedido_recibido(92_000_001)).await;
    // Sin motivos se cancela como antes.
    let r = a.cancelar(sin_motivos, None, &a.dalia).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["gestion"]["motivo"], Value::Null);

    // Solo el administrador los crea.
    let r = a
        .pedir(
            Method::POST,
            "/api/v1/motivos",
            Some(json!({ "nombre": "Ya no lo quiere" })),
            &a.dalia,
        )
        .await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN);
    let quiere = a.crear("  Ya no   lo quiere ", 1).await;
    assert_eq!(quiere["nombre"], "Ya no lo quiere");
    let contesta = a.crear("No contesta", 0).await;
    let viejo = a.crear("Datos errados", 2).await;
    // El nombre no se repite (sin importar mayúsculas ni tildes).
    let r = a
        .pedir(
            Method::POST,
            "/api/v1/motivos",
            Some(json!({ "nombre": "YA NO LO QUIERE" })),
            &a.admin,
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::CONFLICT, "motivo_repetido"));
    // Desactivar uno, con la versión que se leyó.
    let ruta_viejo = format!("/api/v1/motivos/{}", viejo["id"]);
    let r = a
        .pedir(
            Method::PUT,
            &ruta_viejo,
            Some(json!({ "version": viejo["version"], "nombre": "Datos errados", "activo": false, "orden": 2 })),
            &a.admin,
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let r = a
        .pedir(
            Method::PUT,
            &ruta_viejo,
            Some(json!({ "version": viejo["version"], "nombre": "Otro", "activo": false })),
            &a.admin,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "registro_cambiado")
    );

    // Quien confirma ve los activos, por orden; el administrador, todos.
    assert_eq!(
        nombres(&a.get("/api/v1/motivos", &a.dalia).await),
        ["No contesta", "Ya no lo quiere"]
    );
    assert_eq!(
        nombres(&a.get("/api/v1/motivos", &a.admin).await),
        ["No contesta", "Ya no lo quiere", "Datos errados"]
    );

    // Con motivos activos, cancelar pide uno de ellos; confirmar no lleva motivo.
    let pedido = a.pedido(pedido_recibido(92_000_002)).await;
    assert_eq!(campo(&a.cancelar(pedido, None, &a.dalia).await), "motivo_id");
    let r = a.cancelar(pedido, viejo["id"].as_i64(), &a.dalia).await;
    assert_eq!(campo(&r), "motivo_id", "uno desactivado ya no se elige");
    let r = a
        .pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pedido}/gestiones"),
            Some(json!({ "resultado": "confirmado", "motivo_id": quiere["id"] })),
            &a.dalia,
        )
        .await;
    assert_eq!(campo(&r), "motivo_id");
    let r = a.cancelar(pedido, quiere["id"].as_i64(), &a.dalia).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["gestion"]["motivo"], "Ya no lo quiere");
    assert_eq!(r.cuerpo["estado"]["marca"]["motivo_id"], quiere["id"]);
    let gestion = r.cuerpo["gestion"]["id"].as_i64().unwrap();

    // El motivo sale en la ficha y en «Por pasar a Dropi».
    let ficha = a
        .get(&format!("/api/v1/pedidos/{pedido}/gestion"), &a.dalia)
        .await;
    assert_eq!(
        ficha["linea_de_tiempo"][0]["gestion"]["motivo"],
        "Ya no lo quiere"
    );
    let bandeja = a.get("/api/v1/por-pasar-a-dropi", &a.dalia).await;
    let marcas: Vec<&Value> = bandeja["pedidos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["marca"]["motivo"])
        .collect();
    assert_eq!(marcas, [&Value::Null, &json!("Ya no lo quiere")]);

    // Renombrarlo cambia cómo se ve lo ya cancelado.
    let ruta = format!("/api/v1/motivos/{}", quiere["id"]);
    let r = a
        .pedir(
            Method::PUT,
            &ruta,
            Some(json!({ "version": quiere["version"], "nombre": "Ya no lo quiere más", "orden": 1 })),
            &a.admin,
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["gestiones"], 1);
    let ficha = a
        .get(&format!("/api/v1/pedidos/{pedido}/gestion"), &a.admin)
        .await;
    assert_eq!(
        ficha["linea_de_tiempo"][0]["gestion"]["motivo"],
        "Ya no lo quiere más"
    );

    // Ya usado: no se borra, ni aunque se anule el cancelado (se desactiva). Uno sin usar, sí.
    let r = a.pedir(Method::DELETE, &ruta, None, &a.admin).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::CONFLICT, "motivo_en_uso"));
    let r = a
        .pedir(
            Method::DELETE,
            &format!("/api/v1/gestiones/{gestion}"),
            None,
            &a.dalia,
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let r = a.pedir(Method::DELETE, &ruta, None, &a.admin).await;
    assert_eq!(r.codigo(), "motivo_en_uso");
    let r = a.pedir(Method::DELETE, &ruta_viejo, None, &a.admin).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let r = a
        .pedir(
            Method::DELETE,
            &format!("/api/v1/motivos/{}", contesta["id"]),
            None,
            &a.dalia,
        )
        .await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN);

    let anulada: Value = sqlx::query_scalar(
        "SELECT antes FROM auditoria.registro WHERE empresa_id = $1 AND accion = 'gestion.anulada'",
    )
    .bind(a.admin.empresa.unwrap())
    .fetch_one(&a.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(anulada["motivo"], "Ya no lo quiere más");
    let acciones: Vec<String> = sqlx::query_scalar(
        "SELECT accion FROM auditoria.registro WHERE empresa_id = $1 AND accion LIKE 'motivo.%' ORDER BY id",
    )
    .bind(a.admin.empresa.unwrap())
    .fetch_all(&a.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(
        acciones,
        [
            "motivo.creado",
            "motivo.creado",
            "motivo.creado",
            "motivo.editado",
            "motivo.editado",
            "motivo.borrado"
        ]
    );

    // Otra empresa no ve los motivos de esta ni puede usarlos.
    let b = a.e.empresa_con_propietario("Empresa B", "dueno.b").await;
    let fuente_b = a.e.fuente(b.empresa.unwrap(), "Tienda B").await;
    a.e.registrar(&fuente_b, &[pedido_recibido(92_000_009)]).await;
    let de_b = a.e.id_del_pedido(92_000_009, &b).await;
    assert_eq!(a.get("/api/v1/motivos", &b).await, json!([]));
    let r = a
        .pedir(
            Method::PUT,
            &format!("/api/v1/motivos/{}", contesta["id"]),
            Some(json!({ "version": 1, "nombre": "Mío" })),
            &b,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::NOT_FOUND, "motivo_no_encontrado")
    );
    let r = a.cancelar(de_b, contesta["id"].as_i64(), &b).await;
    assert_eq!(campo(&r), "motivo_id");
    a.e.terminar().await;
}

#[tokio::test]
async fn el_desempeno_cuenta_los_cancelados_por_motivo_y_producto() {
    let a = empresa().await;
    let quiere = a.crear("Ya no lo quiere", 0).await;
    let contesta = a.crear("No contesta", 1).await;
    let serum = LineaRecibida {
        producto_id_externo: Some(777),
        nombre: "Serum".into(),
        cantidad: 1,
        costo: None,
        costo_del_pedido: false,
    };
    let con_dos = a
        .pedido(PedidoRecibido {
            lineas: vec![pedido_recibido(0).lineas[0].clone(), serum],
            ..pedido_recibido(92_100_001)
        })
        .await;
    let solo_crema = a.pedido(pedido_recibido(92_100_002)).await;
    let confirmado = a.pedido(pedido_recibido(92_100_003)).await;
    for (pedido, motivo) in [
        (con_dos, &quiere),
        (solo_crema, &contesta),
        (confirmado, &contesta),
    ] {
        let r = a.cancelar(pedido, motivo["id"].as_i64(), &a.dalia).await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    }
    // El mismo día se confirmó después: confirmado gana a cancelado.
    let r = a
        .pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{confirmado}/gestiones"),
            Some(json!({ "resultado": "confirmado" })),
            &a.admin,
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);

    let r = a
        .pedir(Method::GET, "/api/v1/desempeno/motivos", None, &a.dalia)
        .await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN, "pide ver_desempeno");
    let m = a.get("/api/v1/desempeno/motivos", &a.admin).await;
    assert_eq!(m["cancelados"], 2);
    // DIN-06 · Con `ver_valores` (el administrador), cada motivo con el valor de sus cancelados.
    assert_eq!(
        m["motivos"],
        json!([
            { "motivo": "No contesta", "pedidos": 1, "valores": [{ "moneda": "COP", "total": 99_000 }] },
            { "motivo": "Ya no lo quiere", "pedidos": 1, "valores": [{ "moneda": "COP", "total": 99_000 }] }
        ])
    );
    assert_eq!(m["valor_total"], json!([{ "moneda": "COP", "total": 198_000 }]));
    assert_eq!(
        m["productos"],
        json!([
            {
                "producto_id_externo": 555,
                "nombre": "Crema facial",
                "pedidos": 2,
                "motivos": [
                    { "motivo": "No contesta", "pedidos": 1, "valores": null },
                    { "motivo": "Ya no lo quiere", "pedidos": 1, "valores": null }
                ]
            },
            {
                "producto_id_externo": 777,
                "nombre": "Serum",
                "pedidos": 1,
                "motivos": [{ "motivo": "Ya no lo quiere", "pedidos": 1, "valores": null }]
            }
        ])
    );
    assert_eq!(m["otros_productos"], 0);

    // Son los cancelados del equipo en el desempeño.
    let d = a.get("/api/v1/desempeno", &a.admin).await;
    let del_desempeno: i64 = d["dias"]
        .as_array()
        .unwrap()
        .iter()
        .map(|dia| dia["equipo"]["cancelados"].as_i64().unwrap())
        .sum();
    assert_eq!(del_desempeno, 2);
    let r = a
        .pedir(
            Method::GET,
            "/api/v1/desempeno/motivos?desde=2026-12-09&hasta=2026-12-01",
            None,
            &a.admin,
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY);
    a.e.terminar().await;
}
