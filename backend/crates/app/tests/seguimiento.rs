//! El seguimiento de las novedades (GES-18) y de los pedidos en oficina (GES-19), con las oficinas de la ciudad del
//! cliente (ENV-08), con PostgreSQL real y el rol `notiasis_app` (RLS): la novedad llega de Dropi con el pedido y sale solo
//! mientras está en novedad; los pedidos salen en su turno; una gestión se registra mientras Dropi no lo saque de su
//! grupo y la anula quien la registró o un administrador, sin la nota en la auditoría; lo de antes de volver a entrar
//! al grupo no cuenta; la ficha trae el seguimiento y las oficinas; el WhatsApp usa las plantillas de su proceso con
//! la oficina elegida; y otra empresa no ve nada.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use pedidos::api::{Fuente, PedidoRecibido};
use serde_json::{Value, json};

struct Empresa {
    e: Entorno,
    admin: Persona,
    dalia: Persona,
    eva: Persona,
    /// Sin perfil: no sigue pedidos.
    pepe: Persona,
    fuente: Fuente,
}

async fn empresa() -> Empresa {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let perfil = e.perfil_confirmador(&admin).await;
    let dalia = e.invitar(&admin, "dalia", "confirmador", Some(perfil)).await;
    let eva = e.invitar(&admin, "eva", "confirmador", Some(perfil)).await;
    let pepe = e.invitar(&admin, "pepe", "confirmador", None).await;
    let fuente = e.fuente(admin.empresa.unwrap(), "Tienda Colombia").await;
    Empresa {
        e,
        admin,
        dalia,
        eva,
        pepe,
        fuente,
    }
}

impl Empresa {
    /// Registra el pedido como la sincronización y devuelve su ID.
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

    async fn post(&self, ruta: &str, cuerpo: Value, quien: &Persona) -> comun::Respuesta {
        self.pedir(Method::POST, ruta, Some(cuerpo), quien).await
    }

    async fn seguir(&self, pedido: i64, cuerpo: Value, quien: &Persona) -> comun::Respuesta {
        self.post(&format!("/api/v1/pedidos/{pedido}/seguimientos"), cuerpo, quien)
            .await
    }

    /// La lista de seguimiento de un proceso y los IDs de sus pedidos, en su orden.
    async fn lista(&self, proceso: &str, quien: &Persona) -> (Value, Vec<i64>) {
        let s = self
            .get(&format!("/api/v1/seguimiento?proceso={proceso}"), quien)
            .await;
        let ids = s["pedidos"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["pedido"]["id"].as_i64().unwrap())
            .collect();
        (s, ids)
    }

    /// El ID de una transportadora del catálogo de Colombia, que queda en la lista de la empresa.
    async fn transportadoras(&self, nombres: &[&str]) -> Vec<i64> {
        let catalogo = self
            .get("/api/v1/envios/transportadoras?pais=CO", &self.admin)
            .await;
        let ids: Vec<i64> = nombres
            .iter()
            .map(|nombre| {
                catalogo
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|t| t["nombre"] == *nombre)
                    .unwrap_or_else(|| panic!("sin {nombre}"))["id"]
                    .as_i64()
                    .unwrap()
            })
            .collect();
        let mias = self.get("/api/v1/envios/mis-transportadoras", &self.admin).await;
        let elegidas: Vec<Value> = ids.iter().map(|id| json!({ "id": id })).collect();
        let r = self
            .pedir(
                Method::PUT,
                "/api/v1/envios/mis-transportadoras",
                Some(json!({ "version": mias["version"], "transportadoras": elegidas })),
                &self.admin,
            )
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        ids
    }

    async fn oficina(&self, oficina: Value) -> i64 {
        let r = self.post("/api/v1/envios/oficinas", oficina, &self.admin).await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
        r.cuerpo["id"].as_i64().unwrap()
    }

    async fn plantilla(&self, plantilla: Value) -> comun::Respuesta {
        self.post("/api/v1/plantillas", plantilla, &self.admin).await
    }
}

/// Un pedido que Dropi dejó en `estado` en el momento `desde`, con la novedad de la transportadora.
fn en_estado(id_externo: i64, estado: &str, desde: Timestamp, novedad: Option<&str>) -> PedidoRecibido {
    PedidoRecibido {
        estado: estado.into(),
        estado_desde: Some(desde),
        actualizado_en: Some(desde),
        novedad: novedad.map(Into::into),
        guia: Some(format!("GU{id_externo}")),
        ..pedido_recibido(id_externo)
    }
}

fn campos(r: &comun::Respuesta) -> Vec<&str> {
    r.cuerpo["errores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["campo"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn las_novedades_y_las_oficinas_se_siguen_en_su_turno_mientras_dropi_no_las_cambie() {
    let a = empresa().await;
    let ahora = Timestamp::now();
    let vieja = a
        .pedido(en_estado(
            8001,
            "NOVEDAD",
            ahora - 72.hours(),
            Some("DIRECCIÓN ERRADA"),
        ))
        .await;
    let nueva = a
        .pedido(en_estado(8002, "NOVEDAD", ahora, Some("No contesta Cliente")))
        .await;
    let en_oficina = a
        .pedido(en_estado(8003, "RECLAME EN OFICINA", ahora - 24.hours(), None))
        .await;
    // Dropi deja el texto de una novedad ya solucionada: no se muestra.
    let pendiente = a
        .pedido(PedidoRecibido {
            novedad: Some("No hay quien reciba".into()),
            ..pedido_recibido(8004)
        })
        .await;

    // Las novedades, de la que lleva más tiempo a la más nueva, con el texto de la transportadora.
    let (s, ids) = a.lista("novedad", &a.dalia).await;
    assert_eq!(ids, [vieja, nueva]);
    assert_eq!(s["proceso"], "novedad");
    assert_eq!(s["coinciden"], 2);
    assert_eq!(s["atiende"], Value::Null);
    assert_eq!(
        s["novedades"],
        json!({ "por_seguir": 2, "seguidos_hoy": 0, "programados": 0, "cerrados": 0, "total": 2 })
    );
    assert_eq!(s["en_oficina"]["por_seguir"], 1);
    let primera = &s["pedidos"][0];
    assert_eq!(primera["pedido"]["novedad"], "DIRECCIÓN ERRADA");
    assert_eq!(primera["pedido"]["nombre_cliente"], "Laura Gómez");
    assert_eq!(primera["seguimiento"]["proceso"], "novedad");
    assert_eq!(primera["seguimiento"]["turno"], "por_seguir");
    assert_eq!(primera["seguimiento"]["color"], "dia_3");
    assert_eq!(primera["seguimiento"]["dias"], 3);
    assert_eq!(primera["seguimiento"]["estado"]["gestiones"], 0);
    assert_eq!(s["pedidos"][1]["seguimiento"]["color"], "dia_1");
    let hoy: Date = s["hoy"].as_str().unwrap().parse().unwrap();

    // En oficina: el aviso que sigue es el 1. Se busca también por la novedad.
    let (oficina, ids) = a.lista("oficina", &a.dalia).await;
    assert_eq!(ids, [en_oficina]);
    assert_eq!(oficina["pedidos"][0]["seguimiento"]["color"], "dia_2");
    assert_eq!(
        oficina["pedidos"][0]["seguimiento"]["estado"]["siguiente_aviso"],
        "aviso_1"
    );
    assert_eq!(oficina["pedidos"][0]["pedido"]["novedad"], Value::Null);
    let s = a.get("/api/v1/seguimiento?q=errada", &a.dalia).await;
    assert_eq!(s["coinciden"], 1);
    assert_eq!(s["pedidos"][0]["pedido"]["id"], vieja);
    let r = a
        .pedir(Method::GET, "/api/v1/seguimiento?proceso=otro", None, &a.dalia)
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );
    let r = a.pedir(Method::GET, "/api/v1/seguimiento", None, &a.pepe).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    // Dalia programa la vieja para mañana: sale después de lo que falta seguir hoy.
    let mañana = hoy.tomorrow().unwrap();
    let r = a
        .seguir(
            vieja,
            json!({ "proceso": "novedad", "resultado": "programado", "programada_para": mañana.to_string(),
                    "nota": "Pide que lo lleven el sábado" }),
            &a.dalia,
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["turno"], "programado");
    assert_eq!(r.cuerpo["gestion"]["usuario"], "Persona dalia");
    assert_eq!(r.cuerpo["gestion"]["proceso"], "novedad");
    assert_eq!(r.cuerpo["estado"]["programada_para"], mañana.to_string());
    assert_eq!(r.cuerpo["estado"]["hecha_hoy"], true);
    let programada = r.cuerpo["gestion"]["id"].as_i64().unwrap();

    // Lo que no va en una novedad no pasa, ni un programado sin día, ni una gestión de oficina.
    let r = a
        .seguir(
            vieja,
            json!({ "proceso": "novedad", "resultado": "aviso_1" }),
            &a.dalia,
        )
        .await;
    assert_eq!(campos(&r), ["resultado"], "{:?}", r.cuerpo);
    let r = a
        .seguir(
            vieja,
            json!({ "proceso": "novedad", "resultado": "programado" }),
            &a.dalia,
        )
        .await;
    assert_eq!(campos(&r), ["programada_para"], "{:?}", r.cuerpo);
    let r = a
        .seguir(
            vieja,
            json!({ "proceso": "novedad", "resultado": "otro" }),
            &a.dalia,
        )
        .await;
    assert_eq!(campos(&r), ["resultado"], "{:?}", r.cuerpo);
    let r = a
        .seguir(
            vieja,
            json!({ "proceso": "oficina", "resultado": "contactado" }),
            &a.dalia,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "pedido_sin_seguimiento")
    );
    let r = a
        .seguir(
            vieja,
            json!({ "proceso": "novedad", "resultado": "contactado" }),
            &a.pepe,
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    // Eva soluciona la nueva (queda cerrada: espera que Dropi la saque de novedad) y Dalia avisa la de oficina.
    let r = a
        .seguir(
            nueva,
            json!({ "proceso": "novedad", "resultado": "solucionado", "nota": "Dio otra dirección" }),
            &a.eva,
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["turno"], "cerrado");
    assert_eq!(r.cuerpo["estado"]["cerrado"], true);
    let r = a
        .seguir(
            en_oficina,
            json!({ "proceso": "oficina", "resultado": "aviso_1", "nota": "Le escribí por WhatsApp" }),
            &a.dalia,
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["turno"], "seguido_hoy");
    assert_eq!(r.cuerpo["estado"]["aviso"], 1);
    assert_eq!(r.cuerpo["estado"]["siguiente_aviso"], "aviso_2");
    let aviso = r.cuerpo["gestion"]["id"].as_i64().unwrap();

    let (s, ids) = a.lista("novedad", &a.dalia).await;
    assert_eq!(ids, [vieja, nueva], "programado antes que cerrado");
    assert_eq!(
        s["novedades"],
        json!({ "por_seguir": 0, "seguidos_hoy": 0, "programados": 1, "cerrados": 1, "total": 2 })
    );
    assert_eq!(s["en_oficina"]["seguidos_hoy"], 1);

    // La ficha trae el seguimiento y la gestión en la línea de tiempo; Mi día no las cuenta.
    let ficha = a.get(&format!("/api/v1/pedidos/{vieja}/gestion"), &a.dalia).await;
    assert_eq!(ficha["pedido"]["novedad"], "DIRECCIÓN ERRADA");
    assert_eq!(ficha["seguimiento"]["proceso"], "novedad");
    assert_eq!(ficha["seguimiento"]["turno"], "programado");
    assert_eq!(ficha["se_puede_seguir"], true);
    assert_eq!(ficha["se_puede_gestionar"], false);
    assert_eq!(ficha["linea_de_tiempo"][0]["tipo"], "seguimiento");
    assert_eq!(ficha["linea_de_tiempo"][0]["seguimiento"]["id"], programada);
    assert_eq!(
        ficha["linea_de_tiempo"][0]["seguimiento"]["nota"],
        "Pide que lo lleven el sábado"
    );
    let ficha = a
        .get(&format!("/api/v1/pedidos/{pendiente}/gestion"), &a.dalia)
        .await;
    assert_eq!(ficha["pedido"]["novedad"], Value::Null);
    assert_eq!(ficha["seguimiento"], Value::Null);
    assert_eq!(ficha["se_puede_seguir"], false);
    let dia = a.get("/api/v1/mi-dia", &a.dalia).await;
    assert_eq!(
        dia["hoy_resultados"],
        json!({ "confirmados": 0, "cancelados": 0, "gestionados": 0, "total": 0 })
    );

    // Una gestión la anula quien la registró o un administrador; la auditoría no lleva la nota.
    let r = a
        .pedir(
            Method::DELETE,
            &format!("/api/v1/gestiones/{aviso}"),
            None,
            &a.eva,
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "registro_ajeno"));
    let r = a
        .pedir(
            Method::DELETE,
            &format!("/api/v1/gestiones/{aviso}"),
            None,
            &a.pepe,
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    let r = a
        .pedir(
            Method::DELETE,
            &format!("/api/v1/gestiones/{aviso}"),
            None,
            &a.dalia,
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    let r = a
        .pedir(
            Method::DELETE,
            &format!("/api/v1/gestiones/{aviso}"),
            None,
            &a.dalia,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::NOT_FOUND, "gestion_no_encontrada")
    );
    let r = a
        .pedir(
            Method::DELETE,
            &format!("/api/v1/gestiones/{programada}"),
            None,
            &a.admin,
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    let (oficina, _) = a.lista("oficina", &a.dalia).await;
    assert_eq!(oficina["pedidos"][0]["seguimiento"]["turno"], "por_seguir");
    assert_eq!(oficina["pedidos"][0]["seguimiento"]["estado"]["aviso"], 0);
    let auditoria: Vec<(String, Value)> = sqlx::query_as(
        "SELECT accion, antes FROM auditoria.registro WHERE modulo = 'gestion' AND accion = 'gestion.anulada' \
         ORDER BY id",
    )
    .fetch_all(&a.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(auditoria.len(), 2);
    assert_eq!(auditoria[0].1["proceso"], "oficina");
    assert_eq!(auditoria[1].1["proceso"], "novedad");
    for (_, antes) in &auditoria {
        assert!(antes.get("nota").is_none(), "{antes}");
    }

    // Dropi saca la vieja de novedad: deja la lista, no se le registra nada y su texto ya no sale.
    a.pedido(en_estado(
        8001,
        "EN TRANSPORTE",
        Timestamp::now(),
        Some("DIRECCIÓN ERRADA"),
    ))
    .await;
    let (_, ids) = a.lista("novedad", &a.dalia).await;
    assert_eq!(ids, [nueva]);
    let r = a
        .seguir(
            vieja,
            json!({ "proceso": "novedad", "resultado": "contactado" }),
            &a.dalia,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "pedido_sin_seguimiento")
    );
    let ficha = a.get(&format!("/api/v1/pedidos/{vieja}/gestion"), &a.dalia).await;
    assert_eq!(ficha["pedido"]["novedad"], Value::Null);
    assert_eq!(ficha["seguimiento"], Value::Null);
    assert_eq!(ficha["se_puede_seguir"], false);

    // La nueva sale de novedad y vuelve a entrar: lo de antes no cuenta.
    a.pedido(en_estado(8002, "NOVEDAD SOLUCIONADA", Timestamp::now(), None))
        .await;
    a.pedido(en_estado(
        8002,
        "NOVEDAD",
        Timestamp::now(),
        Some("Cliente solicita nueva fecha de entrega"),
    ))
    .await;
    let (s, ids) = a.lista("novedad", &a.dalia).await;
    assert_eq!(ids, [nueva]);
    assert_eq!(s["pedidos"][0]["seguimiento"]["turno"], "por_seguir");
    assert_eq!(s["pedidos"][0]["seguimiento"]["estado"]["gestiones"], 0);
    assert_eq!(
        s["pedidos"][0]["pedido"]["novedad"],
        "Cliente solicita nueva fecha de entrega"
    );

    // Otra empresa no ve nada.
    let b = a.e.empresa_con_propietario("Empresa B", "dueno.b").await;
    let s = a.get("/api/v1/seguimiento", &b).await;
    assert_eq!(s["pedidos"], json!([]));
    assert_eq!(s["en_oficina"]["total"], 0);
    let r = a
        .seguir(
            en_oficina,
            json!({ "proceso": "oficina", "resultado": "aviso_1" }),
            &b,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::NOT_FOUND, "pedido_no_encontrado")
    );
    a.e.terminar().await;
}

#[tokio::test]
async fn la_ficha_trae_las_oficinas_de_la_ciudad_y_el_whatsapp_las_plantillas_de_su_proceso() {
    let a = empresa().await;
    let ids = a.transportadoras(&["Coordinadora", "Interrapidísimo"]).await;
    let (coordinadora, inter) = (ids[0], ids[1]);
    // En Medellín (además de la de ejemplo de ENV-07): una de Interrapidísimo y una de Coordinadora (la del
    // pedido); una apagada y otra de Envigado.
    let de_inter = a
        .oficina(json!({ "departamento": "Antioquia", "ciudad": "Medellín",
                         "direccion": "Carrera 43A # 1-50, local 10", "transportadora_id": inter }))
        .await;
    let de_coordinadora = a
        .oficina(json!({ "departamento": "Antioquia", "ciudad": "Medellín",
                         "direccion": "RECLAMA EN OFICINA - Calle 30 # 65-20", "transportadora_id": coordinadora,
                         "nota": "Abre a las 8" }))
        .await;
    let apagada = a
        .oficina(
            json!({ "departamento": "Antioquia", "ciudad": "Medellín", "direccion": "Calle 1 # 1-1",
                         "activa": false }),
        )
        .await;
    let de_envigado = a
        .oficina(
            json!({ "departamento": "Antioquia", "ciudad": "Envigado", "direccion": "Calle 38 Sur # 43-10" }),
        )
        .await;
    let ahora = Timestamp::now();
    let en_oficina = a.pedido(en_estado(8101, "RECLAME EN OFICINA", ahora, None)).await;
    let en_novedad = a
        .pedido(en_estado(8102, "NOVEDAD", ahora, Some("Dirección incompleta")))
        .await;

    // ENV-08 · Las oficinas de la ciudad del cliente, primero las de su transportadora.
    let ficha = a
        .get(&format!("/api/v1/pedidos/{en_oficina}/gestion"), &a.dalia)
        .await;
    let oficinas: Vec<(i64, bool)> = ficha["oficinas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| (o["id"].as_i64().unwrap(), o["del_pedido"].as_bool().unwrap()))
        .collect();
    assert_eq!(oficinas[0], (de_coordinadora, true), "{oficinas:?}");
    assert!(oficinas.contains(&(de_inter, false)), "{oficinas:?}");
    assert!(
        oficinas[1..]
            .iter()
            .all(|&(id, del_pedido)| !del_pedido && id != de_envigado && id != apagada),
        "{oficinas:?}"
    );
    assert_eq!(ficha["oficinas"][0]["transportadora"], "Coordinadora");
    assert_eq!(ficha["oficinas"][0]["nota"], "Abre a las 8");
    assert_eq!(ficha["seguimiento"]["proceso"], "oficina");

    // Las plantillas son de un proceso: las variables de oficina y de novedad van solo en las suyas.
    let mut ids = Vec::new();
    for plantilla in [
        json!({ "nombre": "Aviso 1", "para_aviso": 1, "mensaje": "Hola {nombre}, ¿confirmas tu pedido {pedido}?" }),
        json!({ "nombre": "Oficina 1", "contexto": "oficina", "para_aviso": 1,
                "mensaje": "Hola {nombre}, tu pedido {pedido} te espera en: {oficina}" }),
        json!({ "nombre": "Oficina 2", "contexto": "oficina", "para_aviso": 2,
                "mensaje": "{nombre}, último aviso: tu pedido sigue en la oficina" }),
        json!({ "nombre": "Novedad", "contexto": "novedad",
                "mensaje": "Hola {nombre}, la transportadora dice: {novedad}. ¿Nos ayudas?" }),
    ] {
        let r = a.plantilla(plantilla).await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
        ids.push(r.cuerpo["id"].as_i64().unwrap());
    }
    let (oficina_1, novedad) = (ids[1], ids[3]);
    let r = a
        .plantilla(json!({ "nombre": "Mala", "mensaje": "Tu oficina: {oficina}" }))
        .await;
    assert_eq!(campos(&r), ["mensaje"], "{:?}", r.cuerpo);
    let r = a
        .plantilla(json!({ "nombre": "Mala", "contexto": "novedad", "para_aviso": 1, "mensaje": "Hola" }))
        .await;
    assert_eq!(campos(&r), ["para_aviso"], "{:?}", r.cuerpo);
    let r = a
        .plantilla(json!({ "nombre": "Mala", "contexto": "general", "mensaje": "Hola" }))
        .await;
    assert_eq!(campos(&r), ["contexto"], "{:?}", r.cuerpo);
    let lista = a.get("/api/v1/plantillas", &a.admin).await;
    let oficina = lista["variables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["clave"] == "oficina")
        .unwrap();
    assert_eq!(oficina["solo_en"], "oficina");
    let contextos: Vec<(&str, &str)> = lista["plantillas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["nombre"].as_str().unwrap(), p["contexto"].as_str().unwrap()))
        .collect();
    assert_eq!(
        contextos,
        [
            ("Aviso 1", "confirmacion"),
            ("Novedad", "novedad"),
            ("Oficina 1", "oficina"),
            ("Oficina 2", "oficina")
        ]
    );

    // El WhatsApp de oficina: solo sus plantillas, con la primera oficina o la elegida; nunca una de otra ciudad.
    let ruta = format!("/api/v1/pedidos/{en_oficina}/whatsapp?proceso=oficina");
    let w = a.get(&format!("{ruta}&aviso=1"), &a.dalia).await;
    let nombres: Vec<&str> = w["mensajes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["nombre"].as_str().unwrap())
        .collect();
    assert_eq!(nombres, ["Oficina 1", "Oficina 2"]);
    assert_eq!(w["sugerida"], oficina_1);
    assert_eq!(
        w["mensajes"][0]["texto"],
        "Hola Laura, tu pedido 8101 te espera en: RECLAMA EN OFICINA - Calle 30 # 65-20"
    );
    assert_eq!(w["oficina"], de_coordinadora);
    assert_eq!(w["oficinas"], ficha["oficinas"]);
    let dato_oficina = w["datos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["clave"] == "oficina")
        .unwrap();
    assert_eq!(dato_oficina["valor"], "RECLAMA EN OFICINA - Calle 30 # 65-20");
    assert!(
        !w["datos"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["clave"] == "novedad")
    );
    let w = a.get(&format!("{ruta}&oficina={de_inter}"), &a.dalia).await;
    assert_eq!(
        w["mensajes"][0]["texto"],
        "Hola Laura, tu pedido 8101 te espera en: Carrera 43A # 1-50, local 10"
    );
    assert_eq!(w["sugerida"], Value::Null, "sin aviso todavía");
    assert_eq!(w["oficina"], de_inter);
    let r = a
        .pedir(
            Method::GET,
            &format!("{ruta}&oficina={de_envigado}"),
            None,
            &a.dalia,
        )
        .await;
    assert_eq!(campos(&r), ["oficina"], "{:?}", r.cuerpo);
    let r = a.pedir(Method::GET, &ruta, None, &a.pepe).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    // Después del aviso 1 se sugiere el suyo (como en confirmación: el último que tiene).
    let r = a
        .seguir(
            en_oficina,
            json!({ "proceso": "oficina", "resultado": "aviso_1" }),
            &a.dalia,
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let w = a.get(&ruta, &a.dalia).await;
    assert_eq!(w["sugerida"], oficina_1);

    // El de novedad: la única plantilla de novedades se abre sola, con el texto de la transportadora.
    let w = a
        .get(
            &format!("/api/v1/pedidos/{en_novedad}/whatsapp?proceso=novedad"),
            &a.dalia,
        )
        .await;
    assert_eq!(w["sugerida"], novedad);
    assert_eq!(
        w["mensajes"][0]["texto"],
        "Hola Laura, la transportadora dice: Dirección incompleta. ¿Nos ayudas?"
    );
    // Sin proceso, las de confirmación.
    let w = a
        .get(&format!("/api/v1/pedidos/{en_novedad}/whatsapp"), &a.dalia)
        .await;
    assert_eq!(w["mensajes"].as_array().unwrap().len(), 1);
    assert_eq!(w["mensajes"][0]["nombre"], "Aviso 1");
    assert_eq!((&w["oficinas"], &w["oficina"]), (&json!([]), &Value::Null));
    a.e.terminar().await;
}
