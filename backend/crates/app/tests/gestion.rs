//! Mi día y gestión (fase 5) con la aplicación completa: el recorrido de un pedido desde el aviso hasta que
//! Dropi refleja la marca y se atribuye, la marca tardía, la anulación, los avisos del worker, las notas, los
//! anticipos y lo que ve quien solo lee pedidos.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::{Timestamp, ToSpan};
use nucleo::IdEmpresa;
use pedidos::api::{Fuente, PedidoRecibido};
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
    let fuente = e.fuente(admin.empresa.unwrap(), "Cuenta A").await;
    Empresa {
        e,
        admin,
        dalia,
        eva,
        fuente,
    }
}

/// El mismo pedido con otro estado en Dropi.
fn con_estado(id_externo: i64, estado: &str) -> PedidoRecibido {
    PedidoRecibido {
        estado: estado.into(),
        ..pedido_recibido(id_externo)
    }
}

impl Empresa {
    async fn pedido(&self, id_externo: i64) -> i64 {
        self.e
            .registrar(&self.fuente, &[pedido_recibido(id_externo)])
            .await;
        self.e.id_del_pedido(id_externo, &self.admin).await
    }

    async fn dropi_lo_cambia(&self, id_externo: i64, estado: &str) {
        self.e
            .registrar(&self.fuente, &[con_estado(id_externo, estado)])
            .await;
    }

    async fn get(&self, ruta: &str, quien: &Persona) -> Value {
        let r = self.e.pedir(Method::GET, ruta, None, Some(quien)).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
        r.cuerpo
    }

    async fn gestionar(&self, pedido: i64, resultado: &str, quien: &Persona) -> comun::Respuesta {
        self.e
            .pedir(
                Method::POST,
                &format!("/api/v1/pedidos/{pedido}/gestiones"),
                Some(json!({ "resultado": resultado })),
                Some(quien),
            )
            .await
    }

    /// La salida de pendiente de la línea de tiempo (la más nueva).
    async fn salida(&self, pedido: i64) -> Value {
        let ficha = self
            .get(&format!("/api/v1/pedidos/{pedido}/gestion"), &self.admin)
            .await;
        ficha["linea_de_tiempo"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["tipo"] == "cambio" && s["cambio"]["grupo_anterior"] == "pendiente_confirmacion")
            .unwrap_or_else(|| panic!("sin salida: {ficha:?}"))["cambio"]["atribucion"]
            .clone()
    }
}

#[tokio::test]
async fn el_recorrido_de_un_pedido_hasta_que_dropi_refleja_la_marca() {
    let a = empresa().await;
    let pedido = a.pedido(90_000_001).await;
    let plantilla = a
        .e
        .pedir(
            Method::POST,
            "/api/v1/plantillas",
            Some(json!({ "nombre": "Aviso 1", "para_aviso": 1, "mensaje": "Hola {nombre}, tu pedido {pedido} de {producto}" })),
            Some(&a.admin),
        )
        .await;
    assert_eq!(plantilla.estado, StatusCode::CREATED, "{:?}", plantilla.cuerpo);

    // Mi día de Dalia: el pedido en su ruta, con los datos del cliente y el valor.
    let dia = a.get("/api/v1/mi-dia", &a.dalia).await;
    assert_eq!(dia["ver"], a.dalia.id);
    let tarjeta = &dia["tarjetas"][0];
    assert_eq!(tarjeta["pedido"]["id"], pedido);
    assert_eq!(tarjeta["pedido"]["nombre_cliente"], "Laura Gómez");
    assert_eq!(tarjeta["pedido"]["total"], 99_000);
    assert_eq!(tarjeta["estado"]["siguiente_aviso"], "aviso_1");
    assert_eq!(tarjeta["color"], "dia_3");

    // El WhatsApp abre solo la plantilla del aviso 1.
    let w = a
        .get(&format!("/api/v1/pedidos/{pedido}/whatsapp?aviso=1"), &a.dalia)
        .await;
    assert_eq!(w["numero"], "573001112233");
    assert_eq!(w["sugerida"], plantilla.cuerpo["id"]);
    assert_eq!(
        w["mensajes"][0]["texto"],
        "Hola Laura, tu pedido 90000001 de Crema facial"
    );
    assert_eq!(w["mensajes"][0]["datos"], json!([]));

    // NOT-10 · Una plantilla con {datos}: el texto llega con {datos} y los datos marcados; cada dato con su línea.
    // La transportadora sale del catálogo, la tienda del pedido y {mi_nombre} de quien abre el WhatsApp.
    let con_datos =
        a.e.pedir(
            Method::POST,
            "/api/v1/plantillas",
            Some(json!({
                "nombre": "Confirmación con datos",
                "mensaje": "Hola {nombre}, soy {mi_nombre} de {tienda}:\n{datos}\n¿Confirmas?",
                "datos": ["valor", "detalle", "direccion"],
            })),
            Some(&a.admin),
        )
        .await;
    assert_eq!(con_datos.estado, StatusCode::CREATED, "{:?}", con_datos.cuerpo);
    assert_eq!(
        con_datos.cuerpo["datos"],
        json!(["detalle", "valor", "direccion"])
    );
    assert_eq!(
        con_datos.cuerpo["vista_previa"],
        "Hola Laura, soy Ana de Mi Tienda:\n*Productos:* 2 x Crema facial\n*Valor:* $99.000\n\
         *Dirección:* Calle 10 # 20-30\n¿Confirmas?"
    );
    let w = a
        .get(&format!("/api/v1/pedidos/{pedido}/whatsapp?aviso=1"), &a.dalia)
        .await;
    let mensaje = w["mensajes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["nombre"] == "Confirmación con datos")
        .unwrap();
    assert_eq!(
        mensaje["texto"],
        "Hola Laura, soy Persona de Tienda Notiasis:\n{datos}\n¿Confirmas?"
    );
    assert_eq!(mensaje["datos"], json!(["detalle", "valor", "direccion"]));
    let dato = |clave: &str| {
        w["datos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["clave"] == clave)
            .unwrap_or_else(|| panic!("sin {clave}: {w:?}"))
            .clone()
    };
    assert_eq!(dato("transportadora")["valor"], "Coordinadora");
    assert_eq!(dato("valor")["linea"], "*Valor:* $99.000");
    assert_eq!(dato("guia")["valor"], "", "sin guía todavía");
    assert_eq!(w["datos"].as_array().unwrap().len(), 15);
    // Un dato que no se puede marcar no pasa.
    let mala =
        a.e.pedir(
            Method::POST,
            "/api/v1/plantillas",
            Some(json!({ "nombre": "Mala", "mensaje": "{datos}", "datos": ["nombre"] })),
            Some(&a.admin),
        )
        .await;
    assert_eq!(
        (mala.estado, mala.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );

    let r = a.gestionar(pedido, "aviso_1", &a.dalia).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["estado"]["aviso"], 1);
    assert_eq!(r.cuerpo["gestion"]["usuario"], "Persona dalia");
    let r = a.gestionar(pedido, "confirmado", &a.dalia).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let marca = r.cuerpo["gestion"]["id"].clone();

    // Sale de la ruta y espera en «Por pasar a Dropi».
    let dia = a.get("/api/v1/mi-dia", &a.dalia).await;
    assert_eq!(dia["tarjetas"], json!([]));
    assert_eq!(dia["conteos"]["por_pasar_a_dropi"], 1);
    assert_eq!(dia["hoy_resultados"]["confirmados"], 1);
    let bandeja = a.get("/api/v1/por-pasar-a-dropi", &a.eva).await;
    assert_eq!(bandeja["pedidos"][0]["pedido"]["id_externo"], 90_000_001);
    assert_eq!(bandeja["pedidos"][0]["marca"]["usuario"], "Persona dalia");
    assert_eq!(bandeja["pedidos"][0]["demorado"], false);
    // Después de marcar ya no se avisa.
    assert_eq!(
        a.gestionar(pedido, "aviso_2", &a.eva).await.estado,
        StatusCode::CREATED
    );
    let bandeja = a.get("/api/v1/por-pasar-a-dropi", &a.eva).await;
    assert_eq!(
        bandeja["pedidos"],
        json!([]),
        "otra gestión después de la marca la quita"
    );
    let r = a.gestionar(pedido, "confirmado", &a.dalia).await;
    let marca_final = r.cuerpo["gestion"]["id"].clone();
    assert_ne!(marca, marca_final);

    // Dropi lo refleja: sale de la bandeja y la salida queda a nombre de Dalia.
    a.dropi_lo_cambia(90_000_001, "GUIA_GENERADA").await;
    assert_eq!(
        a.get("/api/v1/por-pasar-a-dropi", &a.dalia).await["pedidos"],
        json!([])
    );
    let atribucion = a.salida(pedido).await;
    assert_eq!(atribucion["resultado"], "confirmado");
    assert_eq!(atribucion["usuario_id"], a.dalia.id);
    assert_eq!(atribucion["gestion_id"], marca_final);
    let ficha = a
        .get(&format!("/api/v1/pedidos/{pedido}/gestion"), &a.dalia)
        .await;
    assert_eq!(ficha["se_puede_gestionar"], false);
    assert_eq!(ficha["se_puede_marcar_tarde"], false);
    assert_eq!(
        ficha["linea_de_tiempo"][0]["tipo"], "cambio",
        "lo más nuevo primero"
    );
    a.e.terminar().await;
}

#[tokio::test]
async fn una_marca_tardia_se_atribuye_y_al_anularla_queda_sin_marcar() {
    let a = empresa().await;
    let pedido = a.pedido(90_000_002).await;
    // Dropi lo canceló sin que nadie lo marcara.
    a.dropi_lo_cambia(90_000_002, "CANCELADO").await;
    let atribucion = a.salida(pedido).await;
    assert_eq!(
        (atribucion["resultado"].as_str(), &atribucion["usuario_id"]),
        (Some("cancelado"), &Value::Null)
    );
    let ficha = a.get(&format!("/api/v1/pedidos/{pedido}/gestion"), &a.eva).await;
    assert_eq!(ficha["se_puede_marcar_tarde"], true);

    let r = a.gestionar(pedido, "aviso_1", &a.eva).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "pedido_no_pendiente")
    );
    let r = a.gestionar(pedido, "cancelado", &a.eva).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["tardia"], true);
    let marca = r.cuerpo["gestion"]["id"].as_i64().unwrap();
    assert_eq!(a.salida(pedido).await["usuario_id"], a.eva.id);

    // Ya la tomó Eva: Dalia no puede.
    let r = a.gestionar(pedido, "cancelado", &a.dalia).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "pedido_no_pendiente")
    );

    // Anular: solo Eva (o un administrador); la salida vuelve a quedar sin marcar.
    let anular = |quien: &Persona| {
        let ruta = format!("/api/v1/gestiones/{marca}");
        let quien = quien.clone();
        let e = &a.e;
        async move { e.pedir(Method::DELETE, &ruta, None, Some(&quien)).await }
    };
    let r = anular(&a.dalia).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "registro_ajeno"));
    assert_eq!(anular(&a.eva).await.estado, StatusCode::NO_CONTENT);
    assert_eq!(a.salida(pedido).await["usuario_id"], Value::Null);
    let auditoria = a.get("/api/v1/auditoria", &a.admin).await;
    assert!(
        auditoria
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["accion"] == "gestion.anulada")
    );
    a.e.terminar().await;
}

#[tokio::test]
async fn dos_marcas_tardias_a_la_vez_solo_una_toma_la_salida() {
    let a = empresa().await;
    let pedido = a.pedido(90_000_003).await;
    a.dropi_lo_cambia(90_000_003, "GUIA_GENERADA").await;
    let (r1, r2) = tokio::join!(
        a.gestionar(pedido, "confirmado", &a.dalia),
        a.gestionar(pedido, "confirmado", &a.eva)
    );
    let mut estados = [r1.estado, r2.estado];
    estados.sort();
    assert_eq!(
        estados,
        [StatusCode::CREATED, StatusCode::CONFLICT],
        "{:?} {:?}",
        r1.cuerpo,
        r2.cuerpo
    );
    let ganadora = if r1.estado == StatusCode::CREATED {
        &a.dalia
    } else {
        &a.eva
    };
    assert_eq!(a.salida(pedido).await["usuario_id"], ganadora.id);
    a.e.terminar().await;
}

#[tokio::test]
async fn el_worker_avisa_a_quien_marco_si_dropi_no_lo_refleja() {
    let a = empresa().await;
    let pedido = a.pedido(90_000_004).await;
    assert_eq!(
        a.gestionar(pedido, "confirmado", &a.dalia).await.estado,
        StatusCode::CREATED
    );
    let empresa = a.admin.empresa.unwrap();
    let avisar = |minutos: i64| {
        let e = &a.e;
        async move {
            let mut c = e.como_sistema(empresa).await;
            let ahora = Timestamp::now().checked_add(minutos.minutes()).unwrap();
            let personas = gestion::api::avisar(&mut c, IdEmpresa::nuevo(empresa), ahora)
                .await
                .unwrap();
            c.confirmar().await.unwrap();
            personas
        }
    };
    // Dentro de la espera (60 minutos por defecto), nada.
    assert_eq!(avisar(30).await, 0);
    assert_eq!(avisar(61).await, 1);
    assert_eq!(
        avisar(70).await,
        1,
        "se intenta de nuevo, pero la clave evita el duplicado"
    );
    let avisos = a.get("/api/v1/avisos", &a.dalia).await;
    let de_marca: Vec<&Value> = avisos
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["tipo"] == "marca_sin_reflejar")
        .collect();
    assert_eq!(de_marca.len(), 1, "{avisos:?}");
    assert_eq!(de_marca[0]["enlace"], "/app/por-pasar");
    assert_eq!(de_marca[0]["titulo"], "Dropi aún no refleja el pedido 90000004");
    assert!(
        a.get("/api/v1/avisos", &a.eva)
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Cuando Dropi lo refleja, ya no hay a quién avisar.
    a.dropi_lo_cambia(90_000_004, "GUIA_GENERADA").await;
    let mut c = a.e.como_sistema(empresa).await;
    let ahora = Timestamp::now().checked_add(2.hours()).unwrap();
    assert_eq!(
        gestion::api::avisar(&mut c, IdEmpresa::nuevo(empresa), ahora)
            .await
            .unwrap(),
        0
    );
    c.confirmar().await.unwrap();
    a.e.terminar().await;
}

#[tokio::test]
async fn notas_con_etiquetas_y_anticipos_en_la_linea_de_tiempo() {
    let a = empresa().await;
    let pedido = a.pedido(90_000_005).await;
    let etiqueta =
        a.e.pedir(
            Method::POST,
            "/api/v1/etiquetas",
            Some(json!({ "nombre": "No contesta" })),
            Some(&a.admin),
        )
        .await;
    assert_eq!(etiqueta.estado, StatusCode::CREATED, "{:?}", etiqueta.cuerpo);
    let etiqueta = etiqueta.cuerpo["id"].as_i64().unwrap();
    let r =
        a.e.pedir(
            Method::POST,
            "/api/v1/etiquetas",
            Some(json!({ "nombre": "Otra" })),
            Some(&a.dalia),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    let nota =
        a.e.pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pedido}/notas"),
            Some(json!({ "texto": "Llamar a las 3", "etiquetas": [etiqueta] })),
            Some(&a.dalia),
        )
        .await;
    assert_eq!(nota.estado, StatusCode::CREATED, "{:?}", nota.cuerpo);
    assert_eq!(nota.cuerpo["etiquetas"][0]["nombre"], "No contesta");
    assert_eq!(nota.cuerpo["usuario"], "Persona dalia");
    let r =
        a.e.pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pedido}/notas"),
            Some(json!({})),
            Some(&a.dalia),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );

    let anticipo =
        a.e.pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pedido}/anticipos"),
            Some(json!({ "monto": 30000, "medio": "nequi", "referencia": "M-123" })),
            Some(&a.dalia),
        )
        .await;
    assert_eq!(anticipo.estado, StatusCode::CREATED, "{:?}", anticipo.cuerpo);
    let r =
        a.e.pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pedido}/anticipos"),
            Some(json!({ "monto": 10000, "medio": "efectivo" })),
            Some(&a.eva),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::CONFLICT, "anticipo_vigente"));

    let ficha = a.get(&format!("/api/v1/pedidos/{pedido}/gestion"), &a.eva).await;
    assert_eq!(ficha["anticipo"]["monto"], 30_000);
    assert_eq!(ficha["anticipo"]["registrado_por"], "Persona dalia");
    let tipos: Vec<&str> = ficha["linea_de_tiempo"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["tipo"].as_str().unwrap())
        .collect();
    assert_eq!(
        tipos,
        ["anticipo_registrado", "nota", "cambio"],
        "el último: cuando llegó pendiente"
    );
    assert_eq!(
        ficha["linea_de_tiempo"][1]["nota"]["estado"],
        "PENDIENTE CONFIRMACION"
    );
    // El WhatsApp usa el anticipo registrado.
    let w = a.get(&format!("/api/v1/pedidos/{pedido}/whatsapp"), &a.eva).await;
    assert_eq!(w["sugerida"], Value::Null);

    // La etiqueta ya está en una nota: no se borra.
    let r =
        a.e.pedir(
            Method::DELETE,
            &format!("/api/v1/etiquetas/{etiqueta}"),
            None,
            Some(&a.admin),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::CONFLICT, "etiqueta_en_uso"));
    // Borrar notas pide `borrar_notas` (el perfil Confirmador no lo trae).
    let nota = nota.cuerpo["id"].as_i64().unwrap();
    let r =
        a.e.pedir(
            Method::DELETE,
            &format!("/api/v1/notas/{nota}"),
            None,
            Some(&a.dalia),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    let r =
        a.e.pedir(
            Method::DELETE,
            &format!("/api/v1/notas/{nota}"),
            None,
            Some(&a.admin),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let auditoria = a.get("/api/v1/auditoria", &a.admin).await;
    let acciones: Vec<&str> = auditoria
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["accion"].as_str().unwrap())
        .collect();
    for accion in ["nota.borrada", "anticipo.registrado", "etiqueta.creada"] {
        assert!(acciones.contains(&accion), "{accion}: {acciones:?}");
    }
    a.e.terminar().await;
}

#[tokio::test]
async fn quien_solo_ve_pedidos_no_ve_clientes_ni_valores_ni_gestiona() {
    let a = empresa().await;
    let pedido = a.pedido(90_000_006).await;
    let lector = a.e.invitar(&a.admin, "lector", "confirmador", None).await;
    let r =
        a.e.pedir(
            Method::PUT,
            &format!("/api/v1/miembros/{}/permisos", lector.id),
            Some(json!({ "permisos": ["ver_pedidos"] })),
            Some(&a.admin),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    a.e.pedir(
        Method::POST,
        &format!("/api/v1/pedidos/{pedido}/anticipos"),
        Some(json!({ "monto": 30000, "medio": "nequi" })),
        Some(&a.dalia),
    )
    .await;

    let ficha = a.get(&format!("/api/v1/pedidos/{pedido}/gestion"), &lector).await;
    assert_eq!(ficha["pedido"]["nombre_cliente"], Value::Null);
    assert_eq!(ficha["pedido"]["telefono"], Value::Null);
    assert_eq!(ficha["pedido"]["total"], Value::Null);
    assert_eq!(ficha["anticipo"]["monto"], Value::Null);
    assert_eq!(ficha["se_puede_gestionar"], false);
    for ruta in [
        "/api/v1/mi-dia",
        "/api/v1/por-pasar-a-dropi",
        &format!("/api/v1/pedidos/{pedido}/whatsapp"),
    ] {
        let r = a.e.pedir(Method::GET, ruta, None, Some(&lector)).await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::FORBIDDEN, "sin_permiso"),
            "{ruta}"
        );
    }
    let r = a.gestionar(pedido, "aviso_1", &lector).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    // «Ver a»: solo el administrador elige; sus personas son las confirmadoras.
    let r =
        a.e.pedir(
            Method::GET,
            &format!("/api/v1/mi-dia?ver={}", a.eva.id),
            None,
            Some(&a.dalia),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    let dia = a.get("/api/v1/mi-dia", &a.admin).await;
    assert_eq!(dia["ver"], Value::Null, "el administrador ve al equipo");
    let personas: Vec<&str> = dia["personas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["nombre"].as_str().unwrap())
        .collect();
    assert_eq!(personas, ["Persona dalia", "Persona eva"]);
    let r =
        a.e.pedir(Method::GET, "/api/v1/mi-dia?filtro=raro", None, Some(&a.admin))
            .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );
    a.e.terminar().await;
}

#[tokio::test]
async fn una_plantilla_sale_solo_en_los_pedidos_de_sus_productos_del_catalogo() {
    let a = empresa().await;
    let producto = |nombre: &str, id_dropi: i64| {
        a.e.pedir(
            Method::POST,
            "/api/v1/productos",
            Some(json!({ "nombre": nombre, "ids_dropi": [id_dropi], "precios": [] })),
            Some(&a.admin),
        )
    };
    let crema = producto("Crema facial", 555).await;
    assert_eq!(crema.estado, StatusCode::CREATED, "{:?}", crema.cuerpo);
    let crema = crema.cuerpo["id"].as_i64().unwrap();
    let serum = producto("Sérum vitamina C", 777).await.cuerpo["id"]
        .as_i64()
        .unwrap();
    // El pedido lleva la crema (ID de Dropi 555).
    let pedido = a.pedido(90_000_801).await;

    let plantilla = |nombre: &str, productos: Value| {
        a.e.pedir(
            Method::POST,
            "/api/v1/plantillas",
            Some(json!({ "nombre": nombre, "para_aviso": 1, "mensaje": "Hola {nombre}", "productos": productos })),
            Some(&a.admin),
        )
    };
    let de_los_dos = plantilla("Crema o sérum", json!([serum, crema, serum])).await;
    assert_eq!(de_los_dos.estado, StatusCode::CREATED, "{:?}", de_los_dos.cuerpo);
    let mut ids = [crema, serum];
    ids.sort_unstable();
    assert_eq!(
        de_los_dos.cuerpo["productos"],
        json!(ids),
        "sin repetir y en orden"
    );
    let solo_serum = plantilla("Solo sérum", json!([serum])).await;
    assert_eq!(solo_serum.estado, StatusCode::CREATED);
    let general = plantilla("General", json!([])).await;
    assert_eq!(general.estado, StatusCode::CREATED);

    // Sirve la de varios productos (el pedido lleva uno) y la general; la del sérum no. Se abre sola la del producto.
    let w = a
        .get(&format!("/api/v1/pedidos/{pedido}/whatsapp?aviso=1"), &a.dalia)
        .await;
    let nombres: Vec<(&str, bool)> = w["mensajes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["nombre"].as_str().unwrap(), m["de_producto"].as_bool().unwrap()))
        .collect();
    assert_eq!(nombres, [("Crema o sérum", true), ("General", false)]);
    assert_eq!(w["sugerida"], de_los_dos.cuerpo["id"]);

    // Un producto que no es del catálogo de la empresa no pasa.
    let ajeno = plantilla("De otro catálogo", json!([crema, 99_999_999])).await;
    assert_eq!(
        ajeno.estado,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{:?}",
        ajeno.cuerpo
    );
    assert_eq!(ajeno.cuerpo["errores"][0]["campo"], "productos");

    // Editada para el sérum, ya no sale en el pedido de la crema.
    let editada =
        a.e.pedir(
            Method::PUT,
            &format!("/api/v1/plantillas/{}", de_los_dos.cuerpo["id"]),
            Some(json!({
                "version": de_los_dos.cuerpo["version"], "nombre": "Crema o sérum", "para_aviso": 1,
                "mensaje": "Hola {nombre}", "productos": [serum]
            })),
            Some(&a.admin),
        )
        .await;
    assert_eq!(editada.estado, StatusCode::OK, "{:?}", editada.cuerpo);
    assert_eq!(editada.cuerpo["productos"], json!([serum]));
    let w = a
        .get(&format!("/api/v1/pedidos/{pedido}/whatsapp?aviso=1"), &a.dalia)
        .await;
    assert_eq!(w["mensajes"].as_array().unwrap().len(), 1);
    assert_eq!(w["sugerida"], general.cuerpo["id"]);
    a.e.terminar().await;
}

/// NOT-11 · `{precio_1}`, `{precio_2}`… ponen cada precio por cantidad (combo) de hoy del producto del pedido donde se
/// escriban, y `{precios}` los lista todos con lo que se ahorra.
#[tokio::test]
async fn el_whatsapp_ofrece_los_precios_por_cantidad_de_hoy_del_producto() {
    let a = empresa().await;
    let crema =
        a.e.pedir(
            Method::POST,
            "/api/v1/productos",
            Some(json!({
                "nombre": "Crema facial", "ids_dropi": [555],
                "precios": [
                    { "cantidad": 3, "precio": 129_900 }, { "cantidad": 1, "precio": 59_900 },
                    { "cantidad": 2, "precio": 99_900 }
                ]
            })),
            Some(&a.admin),
        )
        .await;
    assert_eq!(crema.estado, StatusCode::CREATED, "{:?}", crema.cuerpo);
    // El pedido lleva la crema (ID de Dropi 555).
    let pedido = a.pedido(90_000_802).await;
    let plantilla =
        a.e.pedir(
            Method::POST,
            "/api/v1/plantillas",
            Some(json!({
                "nombre": "Combos de la crema", "para_aviso": 1, "productos": [crema.cuerpo["id"]],
                "mensaje": "Hola {nombre}: 1 por {precio_1}, 2 por {precio_2} o 3 por solo {precio_3}.\n\nTodos:\n{precios}"
            })),
            Some(&a.admin),
        )
        .await;
    assert_eq!(plantilla.estado, StatusCode::CREATED, "{:?}", plantilla.cuerpo);
    assert!(
        plantilla.cuerpo["vista_previa"].as_str().unwrap().starts_with(
            "Hola Laura: 1 por $59.000, 2 por $99.000 o 3 por solo $129.000.\n\nTodos:\n• 1 unidad: $59.000\n"
        ),
        "la vista previa usa los ejemplos, no los precios del producto: {:?}",
        plantilla.cuerpo
    );

    let w = a
        .get(&format!("/api/v1/pedidos/{pedido}/whatsapp?aviso=1"), &a.dalia)
        .await;
    assert_eq!(
        w["mensajes"][0]["texto"],
        "Hola Laura: 1 por $59.900, 2 por $99.900 o 3 por solo $129.900.\n\nTodos:\n• 1 unidad: $59.900\n\
         • 2 unidades: $99.900 (ahorras $19.900)\n• 3 unidades: $129.900 (ahorras $49.800)"
    );
    // Son su propio grupo, de `{precio_1}` a `{precio_20}` y la lista; ninguno es de los datos que se marcan.
    let plantillas = a.get("/api/v1/plantillas", &a.admin).await;
    let de_precios: Vec<&Value> = plantillas["variables"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["grupo"] == "precios")
        .collect();
    assert_eq!(de_precios.len(), 21);
    assert_eq!(de_precios[1]["clave"], "precio_2");
    assert_eq!(de_precios[20]["clave"], "precios");
    assert!(de_precios.iter().all(|v| v["etiqueta"].is_null()));
    assert!(
        w["datos"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| !d["clave"].as_str().unwrap().starts_with("precio"))
    );
    a.e.terminar().await;
}
