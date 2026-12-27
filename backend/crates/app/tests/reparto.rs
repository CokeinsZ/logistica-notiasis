//! Quién trabaja cada pedido (fase 8) con PostgreSQL real y el rol `notiasis_app` (RLS): las carteras por país, la toma
//! que decide la base cuando dos personas abren el mismo pedido a la vez, el reparto, la asignación a mano y que lo
//! que sale de pendiente deja de estar asignado. Es un reparto del trabajo: la ficha sigue siendo de toda la empresa.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::tz::TimeZone;
use nucleo::IdEmpresa;
use pedidos::api::{Fuente, PedidoRecibido};
use serde_json::{Value, json};

struct Empresa {
    e: Entorno,
    admin: Persona,
    dalia: Persona,
    eva: Persona,
    colombia: Fuente,
    guatemala: Fuente,
}

async fn empresa() -> Empresa {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let perfil = e.perfil_confirmador(&admin).await;
    let dalia = e.invitar(&admin, "dalia", "confirmador", Some(perfil)).await;
    let eva = e.invitar(&admin, "eva", "confirmador", Some(perfil)).await;
    let id = admin.empresa.unwrap();
    let colombia = e.fuente(id, "Tienda Colombia").await;
    let mut c = e.como_sistema(id).await;
    let empresa = IdEmpresa::nuevo(id);
    let fuente = pedidos::api::crear_fuente(&mut c, empresa, "Tienda Guatemala", "GT")
        .await
        .unwrap();
    c.confirmar().await.unwrap();
    let guatemala = Fuente {
        empresa,
        id: fuente,
        moneda: "GTQ".into(),
        zona: TimeZone::get("America/Guatemala").unwrap(),
    };
    Empresa {
        e,
        admin,
        dalia,
        eva,
        colombia,
        guatemala,
    }
}

impl Empresa {
    async fn pedido(&self, fuente: &Fuente, id_externo: i64) -> i64 {
        self.e.registrar(fuente, &[pedido_recibido(id_externo)]).await;
        self.e.id_del_pedido(id_externo, &self.admin).await
    }

    async fn get(&self, ruta: &str, quien: &Persona) -> Value {
        let r = self.e.pedir(Method::GET, ruta, None, Some(quien)).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
        r.cuerpo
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

    /// Los pedidos de la ruta en el Mi día de una persona.
    async fn su_dia(&self, quien: &Persona) -> Vec<i64> {
        self.get("/api/v1/mi-dia", quien).await["tarjetas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["pedido"]["id"].as_i64().unwrap())
            .collect()
    }

    async fn tomar(&self, pedido: i64, quien: &Persona) -> comun::Respuesta {
        self.pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pedido}/toma"),
            None,
            quien,
        )
        .await
    }

    async fn asignacion(&self, pedido: i64) -> Option<(i64, String)> {
        sqlx::query_as("SELECT usuario_id, origen::text FROM gestion.asignacion WHERE pedido_id = $1")
            .bind(pedido)
            .fetch_optional(&self.e.base.propietario)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn las_carteras_separan_los_paises_y_la_toma_la_decide_la_base() {
    let a = empresa().await;
    let de_colombia = a.pedido(&a.colombia, 91_000_001).await;
    let de_guatemala = a.pedido(&a.guatemala, 91_000_002).await;

    let reparto = a.get("/api/v1/reparto", &a.admin).await;
    assert_eq!(reparto["paises"], json!(["CO", "GT"]));
    assert_eq!(reparto["libres"], 2);
    let nombres: Vec<&str> = reparto["personas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["nombre"].as_str().unwrap())
        .collect();
    assert_eq!(nombres.len(), 2, "quienes confirman, sin el administrador");
    let version = reparto["version"].clone();
    let r = a.pedir(Method::GET, "/api/v1/reparto", None, &a.dalia).await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN);

    // Eva atiende Guatemala; Dalia, sin cartera, lo que nadie tiene.
    let cartera = |version: &Value| json!({ "paises": ["GT"], "version": version });
    let r = a
        .pedir(
            Method::PUT,
            &format!("/api/v1/reparto/carteras/{}", a.eva.id),
            Some(cartera(&version)),
            &a.admin,
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    let r = a
        .pedir(
            Method::PUT,
            &format!("/api/v1/reparto/carteras/{}", a.dalia.id),
            Some(cartera(&version)),
            &a.admin,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "registro_cambiado")
    );
    let r = a
        .pedir(
            Method::PUT,
            &format!("/api/v1/reparto/carteras/{}", a.admin.id),
            Some(json!({ "paises": ["CO"], "version": a.get("/api/v1/reparto", &a.admin).await["version"] })),
            &a.admin,
        )
        .await;
    assert_eq!(
        r.estado,
        StatusCode::UNPROCESSABLE_ENTITY,
        "el administrador no confirma"
    );

    assert_eq!(a.su_dia(&a.dalia).await, [de_colombia]);
    assert_eq!(a.su_dia(&a.eva).await, [de_guatemala]);
    let eva = a.get("/api/v1/mi-dia", &a.eva).await;
    assert_eq!(eva["atiende"][0]["nombre"], "Tienda Guatemala");
    let equipo = a.get("/api/v1/mi-dia", &a.admin).await;
    assert_eq!(equipo["tarjetas"].as_array().unwrap().len(), 2);
    assert_eq!(equipo["atiende"], Value::Null);
    // La ficha sigue siendo de toda la empresa.
    a.get(&format!("/api/v1/pedidos/{de_guatemala}/gestion"), &a.dalia)
        .await;

    // Las dos abren el pedido de Colombia a la vez: solo una lo toma.
    let (r1, r2) = tokio::join!(a.tomar(de_colombia, &a.dalia), a.tomar(de_colombia, &a.eva));
    let (ganadora, otra, perdio) = if r1.estado == StatusCode::OK {
        (&a.dalia, &a.eva, r2)
    } else {
        (&a.eva, &a.dalia, r1)
    };
    assert_eq!(
        (perdio.estado, perdio.codigo()),
        (StatusCode::CONFLICT, "pedido_tomado"),
        "{:?}",
        perdio.cuerpo
    );
    assert_eq!(
        a.asignacion(de_colombia).await,
        Some((ganadora.id, "toma".into()))
    );
    let ficha = a
        .get(&format!("/api/v1/pedidos/{de_colombia}/gestion"), otra)
        .await;
    assert_eq!(ficha["asignacion"]["usuario_id"], ganadora.id);
    assert_eq!(ficha["asignacion"]["origen"], "toma");
    assert!(ficha["asignacion"]["vence_en"].is_string());

    // Al registrar una gestión, queda libre; soltar sin registrar, también.
    let r = a
        .pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{de_colombia}/gestiones"),
            Some(json!({ "resultado": "aviso_1" })),
            ganadora,
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(a.asignacion(de_colombia).await, None);
    assert_eq!(a.tomar(de_colombia, otra).await.estado, StatusCode::OK);
    let r = a
        .pedir(
            Method::DELETE,
            &format!("/api/v1/pedidos/{de_colombia}/toma"),
            None,
            otra,
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    assert_eq!(a.asignacion(de_colombia).await, None);
    a.e.terminar().await;
}

#[tokio::test]
async fn el_reparto_la_asignacion_a_mano_y_la_salida_de_pendiente() {
    let a = empresa().await;
    let mut pedidos = Vec::new();
    for n in 1..=3 {
        pedidos.push(a.pedido(&a.colombia, 92_000_000 + n).await);
    }
    let r = a.pedir(Method::POST, "/api/v1/reparto", None, &a.admin).await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo, json!({ "repartidos": 3, "sin_quien": 0 }));
    let mut de_dalia = a.su_dia(&a.dalia).await;
    let de_eva = a.su_dia(&a.eva).await;
    assert_eq!(
        de_dalia.len() + de_eva.len(),
        3,
        "cada pedido, a una sola persona"
    );
    assert!(de_dalia.len().abs_diff(de_eva.len()) <= 1);
    de_dalia.extend(&de_eva);
    de_dalia.sort_unstable();
    assert_eq!(de_dalia, pedidos);

    // A mano: el primero, a Eva. Dalia ya no lo puede tomar.
    let primero = pedidos[0];
    let r = a
        .pedir(
            Method::PUT,
            &format!("/api/v1/pedidos/{primero}/asignacion"),
            Some(json!({ "usuario_id": a.eva.id })),
            &a.admin,
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    let r = a.tomar(primero, &a.dalia).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::CONFLICT, "pedido_asignado"));
    assert_eq!(a.tomar(primero, &a.eva).await.cuerpo["origen"], "manual");
    let ficha = a
        .get(&format!("/api/v1/pedidos/{primero}/gestion"), &a.admin)
        .await;
    assert_eq!(ficha["asignables"].as_array().unwrap().len(), 2);

    // Quitar el reparto deja lo asignado a mano.
    let r = a.pedir(Method::DELETE, "/api/v1/reparto", None, &a.admin).await;
    assert_eq!(r.cuerpo["quitados"], 2, "{:?}", r.cuerpo);
    assert_eq!(a.asignacion(primero).await, Some((a.eva.id, "manual".into())));

    // Dropi lo saca de pendiente: ya no es de nadie.
    a.e.registrar(
        &a.colombia,
        &[PedidoRecibido {
            estado: "GUIA_GENERADA".into(),
            ..pedido_recibido(92_000_001)
        }],
    )
    .await;
    assert_eq!(a.asignacion(primero).await, None);
    let r = a
        .pedir(
            Method::PUT,
            &format!("/api/v1/pedidos/{primero}/asignacion"),
            Some(json!({ "usuario_id": a.eva.id })),
            &a.admin,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "pedido_no_pendiente")
    );
    a.e.terminar().await;
}
