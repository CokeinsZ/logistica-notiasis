//! Las marcas de los clientes (CLI-04) y las alertas de Mi día y de la ficha (GES-14) con PostgreSQL real y el rol
//! `notiasis_app` (RLS): quien gestiona marca al cliente, la marca sale siempre como alerta y las demás según los ajustes,
//! una marca la quita quien la puso o un administrador, queda en la auditoría sin el motivo y otra empresa no ve ni
//! marca a sus clientes.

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
    eva: Persona,
    fuente: Fuente,
}

async fn empresa() -> Empresa {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let perfil = e.perfil_confirmador(&admin).await;
    let dalia = e.invitar(&admin, "dalia", "confirmador", Some(perfil)).await;
    let eva = e.invitar(&admin, "eva", "confirmador", Some(perfil)).await;
    let fuente = e.fuente(admin.empresa.unwrap(), "Tienda Colombia").await;
    Empresa {
        e,
        admin,
        dalia,
        eva,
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

    async fn marcar(&self, cliente: i64, tipo: &str, motivo: &str, quien: &Persona) -> comun::Respuesta {
        self.pedir(
            Method::POST,
            &format!("/api/v1/clientes/{cliente}/marcas"),
            Some(json!({ "tipo": tipo, "motivo": motivo })),
            quien,
        )
        .await
    }

    /// Las alertas de la tarjeta de un pedido en el Mi día del equipo.
    async fn alertas(&self, pedido: i64) -> Value {
        let dia = self.get("/api/v1/mi-dia", &self.admin).await;
        dia["tarjetas"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["pedido"]["id"] == pedido)
            .unwrap()["alertas"]
            .clone()
    }
}

fn con_estado(id_externo: i64, estado: &str) -> PedidoRecibido {
    PedidoRecibido {
        estado: estado.into(),
        ..pedido_recibido(id_externo)
    }
}

#[tokio::test]
async fn quien_gestiona_marca_al_cliente_y_las_alertas_salen_segun_los_ajustes() {
    let a = empresa().await;
    // Laura: el 7001 trae 5 unidades a una dirección sin calle ni número; tiene otro pendiente, uno en camino y una
    // devolución.
    let uno = a
        .pedido(PedidoRecibido {
            direccion: "Barrio centro, frente al parque".into(),
            lineas: vec![LineaRecibida {
                producto_id_externo: Some(555),
                nombre: "Crema facial".into(),
                cantidad: 5,
                costo: None,
                costo_del_pedido: false,
            }],
            ..pedido_recibido(7001)
        })
        .await;
    let dos = a
        .pedido(PedidoRecibido {
            creado_en: "2026-12-02T15:00:00Z".parse().unwrap(),
            ..pedido_recibido(7002)
        })
        .await;
    let en_camino = a.pedido(con_estado(7003, "EN TRANSPORTE")).await;
    a.pedido(con_estado(7004, "DEVOLUCION")).await;

    let ficha = a.get(&format!("/api/v1/pedidos/{uno}/gestion"), &a.dalia).await;
    let cliente = ficha["pedido"]["cliente_id"].as_i64().unwrap();
    assert_eq!(
        ficha["alertas"],
        json!({ "direccion_incompleta": false, "otros_pedidos": [], "historial": null, "unidades": null, "marcas": [] }),
        "con los ajustes de omisión no sale ninguna"
    );

    // Dalia lo marca: una vez por tipo y con motivo.
    let r = a
        .marcar(cliente, "requiere_anticipo", "Devolvió un pedido", &a.dalia)
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["creada_por_nombre"], "Persona dalia");
    assert_eq!(r.cuerpo["se_puede_quitar"], true);
    let marca = r.cuerpo["id"].as_i64().unwrap();
    let r = a.marcar(cliente, "requiere_anticipo", "Otra vez", &a.eva).await;
    assert_eq!(r.estado, StatusCode::CONFLICT);
    assert_eq!(r.cuerpo["codigo"], "marca_repetida");
    let r = a.marcar(cliente, "vip", "", &a.eva).await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY);
    let campos: Vec<&str> = r.cuerpo["errores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["campo"].as_str().unwrap())
        .collect();
    assert_eq!(campos, ["tipo", "motivo"]);
    let r = a.marcar(cliente, "fraude", "Pidió con otro nombre", &a.eva).await;
    assert_eq!(r.estado, StatusCode::CREATED);
    let fraude = r.cuerpo["id"].as_i64().unwrap();

    // Las ven en el orden de los tipos; cada quien quita las suyas.
    let marcas = a
        .get(&format!("/api/v1/clientes/{cliente}/marcas"), &a.dalia)
        .await;
    let vistas: Vec<(&str, bool)> = marcas
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["tipo"].as_str().unwrap(),
                m["se_puede_quitar"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(vistas, [("requiere_anticipo", true), ("fraude", false)]);

    // La marca sale siempre en la tarjeta de cada pedido del cliente.
    let alertas = a.alertas(uno).await;
    assert_eq!(
        alertas["marcas"],
        json!([
            { "tipo": "requiere_anticipo", "motivo": "Devolvió un pedido" },
            { "tipo": "fraude", "motivo": "Pidió con otro nombre" }
        ])
    );
    assert_eq!(alertas["direccion_incompleta"], false);
    assert_eq!(a.alertas(dos).await["marcas"].as_array().unwrap().len(), 2);

    // El administrador enciende las demás alertas.
    let mut ajustes = a.get("/api/v1/configuracion", &a.admin).await;
    for clave in [
        "alerta_direccion",
        "alerta_otro_pedido",
        "alerta_historial_cliente",
        "alerta_cantidad",
    ] {
        ajustes[clave] = json!(true);
    }
    ajustes["cantidad_inusual"] = json!(4);
    let r = a
        .pedir(Method::PUT, "/api/v1/configuracion", Some(ajustes), &a.admin)
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);

    let alertas = a.alertas(uno).await;
    assert_eq!(alertas["direccion_incompleta"], true);
    assert_eq!(alertas["unidades"], 5);
    let otros: Vec<(i64, &str)> = alertas["otros_pedidos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["id"].as_i64().unwrap(), p["grupo"].as_str().unwrap()))
        .collect();
    assert_eq!(
        otros,
        [(dos, "pendiente_confirmacion"), (en_camino, "en_camino")],
        "del más nuevo al más viejo"
    );
    assert_eq!(
        alertas["historial"],
        json!({ "pedidos": 3, "devoluciones": 1, "cancelados": 0 })
    );
    let del_dos = a.alertas(dos).await;
    assert_eq!(del_dos["direccion_incompleta"], false);
    assert_eq!(del_dos["unidades"], Value::Null);
    let ficha = a.get(&format!("/api/v1/pedidos/{uno}/gestion"), &a.dalia).await;
    assert_eq!(ficha["alertas"], alertas);

    // Eva no quita la de Dalia; el administrador sí.
    let quitar = |marca: i64| format!("/api/v1/clientes/{cliente}/marcas/{marca}");
    let r = a.pedir(Method::DELETE, &quitar(marca), None, &a.eva).await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN);
    assert_eq!(r.cuerpo["codigo"], "marca_ajena");
    let r = a.pedir(Method::DELETE, &quitar(fraude), None, &a.eva).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let r = a.pedir(Method::DELETE, &quitar(marca), None, &a.admin).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let r = a.pedir(Method::DELETE, &quitar(marca), None, &a.admin).await;
    assert_eq!(r.estado, StatusCode::NOT_FOUND);
    assert_eq!(r.cuerpo["codigo"], "marca_no_encontrada");
    assert_eq!(a.alertas(uno).await["marcas"], json!([]));

    // Quitar no borra: queda quién y cuándo. La auditoría guarda el tipo, no el motivo.
    let quitadas: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM clientes.marca WHERE retirada_en IS NOT NULL AND retirada_por IS NOT NULL",
    )
    .fetch_one(&a.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(quitadas, 2);
    let auditoria: Vec<(String, String, Value)> = sqlx::query_as(
        "SELECT accion, entidad_id, coalesce(despues, antes) FROM auditoria.registro \
         WHERE modulo = 'clientes' ORDER BY id",
    )
    .fetch_all(&a.e.base.propietario)
    .await
    .unwrap();
    let acciones: Vec<&str> = auditoria.iter().map(|(accion, _, _)| accion.as_str()).collect();
    assert_eq!(
        acciones,
        [
            "cliente.marcado",
            "cliente.marcado",
            "cliente.marca_quitada",
            "cliente.marca_quitada"
        ]
    );
    for (_, entidad, datos) in &auditoria {
        assert_eq!(entidad, &cliente.to_string());
        assert!(datos.get("motivo").is_none(), "{datos}");
    }

    // Otra empresa no ve ni marca a los clientes de A.
    let b = a.e.empresa_con_propietario("Empresa B", "dueno.b").await;
    let r = a
        .pedir(
            Method::GET,
            &format!("/api/v1/clientes/{cliente}/marcas"),
            None,
            &b,
        )
        .await;
    assert_eq!(r.estado, StatusCode::NOT_FOUND);
    assert_eq!(r.cuerpo["codigo"], "cliente_no_encontrado");
    let r = a.marcar(cliente, "fraude", "Desde otra empresa", &b).await;
    assert_eq!(r.estado, StatusCode::NOT_FOUND);
    a.e.terminar().await;
}
