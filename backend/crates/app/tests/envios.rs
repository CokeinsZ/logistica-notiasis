//! Envíos por HTTP con PostgreSQL real y el rol de la aplicación: la semilla de cada empresa nueva
//! (ENV-07), las transportadoras, recomendaciones (por ciudad y producto) y oficinas por empresa (ENV-01 a
//! ENV-04) y los catálogos compartidos que mantiene la superadministración (ENV-05, ENV-06).

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use pedidos::api::{LineaRecibida, PedidoRecibido};
use serde_json::{Value, json};

/// Cuántos ejemplos trae la semilla (`modulos/envios/semilla`).
fn ejemplos(archivo: &str) -> Vec<Value> {
    serde_json::from_str(archivo).unwrap()
}

fn lista(cuerpo: &Value) -> &Vec<Value> {
    cuerpo.as_array().unwrap()
}

async fn buscar_municipios(e: &Entorno, quien: &Persona, texto: &str) -> Value {
    let ruta = format!("/api/v1/envios/municipios?texto={texto}");
    e.pedir(Method::GET, &ruta, None, Some(quien)).await.cuerpo
}

async fn id_de_transportadora(e: &Entorno, quien: &Persona, nombre: &str) -> i64 {
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/envios/transportadoras?incluir_inactivas=true",
            None,
            Some(quien),
        )
        .await;
    lista(&r.cuerpo).iter().find(|t| t["nombre"] == nombre).unwrap()["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn una_empresa_nueva_trae_los_ejemplos_con_su_municipio() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let recomendaciones_semilla = ejemplos(include_str!(
        "../../../modulos/envios/semilla/recomendaciones.json"
    ));
    let oficinas_semilla = ejemplos(include_str!("../../../modulos/envios/semilla/oficinas.json"));

    let r = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&ana))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let recomendaciones = lista(&r.cuerpo);
    assert_eq!(recomendaciones.len(), recomendaciones_semilla.len());
    for semilla in &recomendaciones_semilla {
        let guardada = recomendaciones
            .iter()
            .find(|r| r["ciudad"] == semilla["ciudad"])
            .unwrap();
        assert_eq!(
            guardada["municipio"]["codigo"].as_str(),
            semilla["municipio"].as_str(),
            "{semilla}"
        );
        assert_eq!(guardada["transportadora"]["nombre"], semilla["transportadora"]);
        assert_eq!(
            guardada["alterna"]["nombre"].as_str(),
            semilla["alterna"].as_str()
        );
        assert_eq!(guardada["version"], 1);
        assert_eq!(guardada["transportadora"]["de_la_empresa"], true);
    }

    // Las transportadoras que usan los ejemplos quedan en la lista de la empresa.
    let mut usadas: Vec<&str> = recomendaciones_semilla
        .iter()
        .flat_map(|r| [r["transportadora"].as_str(), r["alterna"].as_str()])
        .chain(oficinas_semilla.iter().map(|o| o["transportadora"].as_str()))
        .flatten()
        .collect();
    usadas.sort_unstable();
    usadas.dedup();
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/envios/mis-transportadoras",
            None,
            Some(&ana),
        )
        .await;
    let mut de_la_empresa: Vec<&str> = lista(&r.cuerpo["transportadoras"])
        .iter()
        .map(|t| t["nombre"].as_str().unwrap())
        .collect();
    de_la_empresa.sort_unstable();
    assert_eq!(de_la_empresa, usadas);

    let r = e
        .pedir(Method::GET, "/api/v1/envios/oficinas", None, Some(&ana))
        .await;
    let oficinas = lista(&r.cuerpo);
    assert_eq!(oficinas.len(), oficinas_semilla.len());
    assert!(
        oficinas
            .iter()
            .all(|o| o["municipio"].is_object() && o["activa"] == true)
    );

    // El municipio de cada oficina es del departamento que escribió la empresa.
    let de_otro_departamento: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM envios.oficina o JOIN envios.municipio m ON m.id = o.municipio_id \
         WHERE envios.resolver_departamento('CO', o.departamento) IS DISTINCT FROM m.departamento_id",
    )
    .fetch_one(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(de_otro_departamento, 0);

    // Cada empresa recibe su propia copia.
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let r = e
        .pedir(Method::GET, "/api/v1/envios/oficinas", None, Some(&beto))
        .await;
    assert_eq!(lista(&r.cuerpo).len(), oficinas_semilla.len());
    e.terminar().await;
}

/// Crea una empresa por la superadministración, sin los ejemplos, y deja al propietario con sesión.
async fn empresa_sin_ejemplos(e: &Entorno, nombre: &str, usuario: &str) -> Persona {
    let operacion = e.superadministrador(&format!("operacion-{usuario}")).await;
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/plataforma/empresas",
            Some(json!({ "nombre": nombre, "con_ejemplos": false,
                         "propietario": { "usuario": usuario, "nombre": format!("Dueño de {nombre}") } })),
            Some(&operacion),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let empresa = r.cuerpo["empresa_id"].as_i64().unwrap();
    let cookie = e.activar(r.cuerpo["enlace"]["codigo"].as_str().unwrap()).await;
    let yo = e
        .pedir_con(Method::GET, "/api/v1/auth/sesion", None, Some(&cookie), None)
        .await;
    Persona {
        id: yo.cuerpo["id"].as_i64().unwrap(),
        cookie,
        empresa: Some(empresa),
    }
}

#[tokio::test]
async fn una_empresa_sin_ejemplos_elige_sus_transportadoras_antes_de_recomendarlas() {
    let e = Entorno::nuevo().await;
    let ana = empresa_sin_ejemplos(&e, "Tienda Vacía", "ana").await;
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let tcc = id_de_transportadora(&e, &ana, "TCC").await;
    let envia = id_de_transportadora(&e, &ana, "Envía").await;
    const RUTA: &str = "/api/v1/envios/mis-transportadoras";

    for ruta in ["/api/v1/envios/recomendaciones", "/api/v1/envios/oficinas"] {
        let r = e.pedir(Method::GET, ruta, None, Some(&ana)).await;
        assert!(lista(&r.cuerpo).is_empty(), "{ruta}: {:?}", r.cuerpo);
    }
    let leida = e.pedir(Method::GET, RUTA, None, Some(&ana)).await.cuerpo;
    assert!(lista(&leida["transportadoras"]).is_empty());

    // Sin TCC en la lista, no se recomienda.
    let recomendar = json!({ "ciudad": "Bello", "transportadora_id": tcc });
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(recomendar.clone()),
            Some(&ana),
        )
        .await;
    assert_eq!(r.codigo(), "datos_invalidos", "{:?}", r.cuerpo);

    let elegir = |version: &Value| {
        json!({ "version": version, "transportadoras": [
            { "id": tcc, "nota": " No recoge  los sábados " }, { "id": envia } ] })
    };
    let r = e
        .pedir(Method::PUT, RUTA, Some(elegir(&leida["version"])), Some(&ana))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let guardada = r.cuerpo;
    assert_eq!(guardada["transportadoras"][0]["nombre"], "Envía");
    assert_eq!(guardada["transportadoras"][1]["nota"], "No recoge los sábados");
    assert_eq!(guardada["transportadoras"][1]["pais"], "CO");
    let r = e
        .pedir(Method::PUT, RUTA, Some(elegir(&leida["version"])), Some(&ana))
        .await;
    assert_eq!(r.codigo(), "registro_cambiado", "{:?}", r.cuerpo);

    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(recomendar),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);

    // Quitar TCC no cambia la recomendación: queda marcada fuera de la lista.
    let r = e
        .pedir(
            Method::PUT,
            RUTA,
            Some(json!({ "version": guardada["version"], "transportadoras": [{ "id": envia }] })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let r = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&ana))
        .await;
    assert_eq!(r.cuerpo[0]["transportadora"]["nombre"], "TCC");
    assert_eq!(r.cuerpo[0]["transportadora"]["de_la_empresa"], false);

    // La lista de cada empresa es suya (RLS y filtro por empresa).
    let r = e.pedir(Method::GET, RUTA, None, Some(&beto)).await;
    assert!(
        !lista(&r.cuerpo["transportadoras"]).is_empty()
            && lista(&r.cuerpo["transportadoras"])
                .iter()
                .all(|t| t["nota"].is_null())
    );
    let filas: i64 =
        sqlx::query_scalar("SELECT count(*) FROM envios.transportadora_de_empresa WHERE empresa_id = $1")
            .bind(ana.empresa.unwrap())
            .fetch_one(&e.base.propietario)
            .await
            .unwrap();
    assert_eq!(filas, 1);
    let acciones: Vec<String> = sqlx::query_scalar(
        "SELECT accion FROM auditoria.registro WHERE modulo = 'envios' AND empresa_id = $1 ORDER BY id",
    )
    .bind(ana.empresa.unwrap())
    .fetch_all(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(
        acciones,
        [
            "transportadoras_de_empresa.cambiadas",
            "recomendacion.creada",
            "transportadoras_de_empresa.cambiadas"
        ]
    );
    e.terminar().await;
}

#[tokio::test]
async fn el_catalogo_de_transportadoras_es_del_pais_y_lo_cambia_la_superadministracion() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let soporte = e.superadministrador("soporte").await;

    let r = e
        .pedir(Method::GET, "/api/v1/envios/transportadoras", None, Some(&ana))
        .await;
    let nombres: Vec<&str> = lista(&r.cuerpo)
        .iter()
        .map(|t| t["nombre"].as_str().unwrap())
        .collect();
    assert_eq!(
        nombres,
        [
            "Coordinadora",
            "Derocha Express",
            "Envía",
            "Interrapidísimo",
            "TCC",
            "Veloces",
            "Wiilog"
        ],
        "ordenadas sin tildes ni mayúsculas"
    );
    assert_eq!(r.cuerpo[1]["alias"], json!(["derocha-express"]));

    // Desactivar Veloces con su enlace de rastreo y un alias.
    let veloces = id_de_transportadora(&e, &ana, "Veloces").await;
    let cambios = json!({
        "nombre": "Veloces", "activa": false, "alias": ["VELOCES SAS"],
        "url_rastreo": "https://veloces.ejemplo.co/rastreo?guia={guia}"
    });
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/plataforma/transportadoras/{veloces}"),
            Some(cambios.clone()),
            Some(&soporte),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["alias"], json!(["veloces sas"]));
    let r = e
        .pedir(Method::GET, "/api/v1/envios/transportadoras", None, Some(&ana))
        .await;
    assert_eq!(lista(&r.cuerpo).len(), 6);
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/envios/transportadoras?incluir_inactivas=true",
            None,
            Some(&ana),
        )
        .await;
    assert_eq!(lista(&r.cuerpo).len(), 7);

    // Una empresa no cambia el catálogo compartido (para ella la ruta no existe).
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/plataforma/transportadoras/{veloces}"),
            Some(cambios),
            Some(&ana),
        )
        .await;
    assert_eq!(
        r.estado,
        StatusCode::NOT_FOUND,
        "la superadministración no se anuncia"
    );

    // El nombre es único en el país sin importar tildes ni mayúsculas; en otro país no choca.
    let nueva = |pais: &str| json!({ "pais": pais, "nombre": "INTERRAPIDISIMO" });
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/plataforma/transportadoras",
            Some(nueva("CO")),
            Some(&soporte),
        )
        .await;
    assert_eq!(r.codigo(), "transportadora_repetida", "{:?}", r.cuerpo);
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/plataforma/transportadoras",
            Some(nueva("GT")),
            Some(&soporte),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/envios/transportadoras?pais=GT",
            None,
            Some(&ana),
        )
        .await;
    assert_eq!(lista(&r.cuerpo).len(), 1);
    let de_guatemala = r.cuerpo[0]["id"].clone();

    // Para elegir las de la empresa se ven las de todos los países, por país.
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/envios/transportadoras?todos_los_paises=true&pais=CO",
            None,
            Some(&ana),
        )
        .await;
    let paises: Vec<&str> = lista(&r.cuerpo)
        .iter()
        .map(|t| t["pais"].as_str().unwrap())
        .collect();
    assert!(paises.contains(&"CO") && paises.contains(&"GT"), "{paises:?}");
    assert!(paises.is_sorted(), "{paises:?}");

    // Una empresa con cuentas en los dos países la agrega a su lista.
    const MIS: &str = "/api/v1/envios/mis-transportadoras";
    let leida = e.pedir(Method::GET, MIS, None, Some(&ana)).await.cuerpo;
    let mut elegidas: Vec<Value> = lista(&leida["transportadoras"])
        .iter()
        .map(|t| json!({ "id": t["id"] }))
        .collect();
    elegidas.push(json!({ "id": de_guatemala, "nota": "Solo Ciudad de Guatemala" }));
    let r = e
        .pedir(
            Method::PUT,
            MIS,
            Some(json!({ "version": leida["version"], "transportadoras": elegidas })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let ultima = lista(&r.cuerpo["transportadoras"]).last().unwrap();
    assert_eq!(
        (ultima["pais"].as_str(), ultima["nota"].as_str()),
        (Some("GT"), Some("Solo Ciudad de Guatemala"))
    );
    e.terminar().await;
}

#[tokio::test]
async fn un_alias_repetido_no_deja_nada_a_medias() {
    let e = Entorno::nuevo().await;
    let soporte = e.superadministrador("soporte").await;
    let tcc = id_de_transportadora(&e, &soporte, "TCC").await;
    let ruta = format!("/api/v1/plataforma/transportadoras/{tcc}");

    // «Derocha-Express» ya es de Derocha Express y «envia» es el nombre de Envía.
    let cambios = json!({ "nombre": "TCC Express", "alias": ["tcc sa", "Derocha-Express", "ENVIA"] });
    let r = e.pedir(Method::PUT, &ruta, Some(cambios), Some(&soporte)).await;
    assert_eq!(r.codigo(), "alias_repetido", "{:?}", r.cuerpo);
    assert_eq!(r.estado, StatusCode::CONFLICT);
    let detalle = r.cuerpo["errores"][0]["mensaje"].as_str().unwrap();
    assert!(
        detalle.contains("Derocha-Express") && detalle.contains("ENVIA"),
        "{detalle}"
    );

    // Ni el nombre ni los alias cambiaron: la transacción no se confirmó.
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/plataforma/transportadoras",
            None,
            Some(&soporte),
        )
        .await;
    let tcc = lista(&r.cuerpo).iter().find(|t| t["id"] == tcc).unwrap();
    assert_eq!(
        (tcc["nombre"].as_str(), tcc["alias"].clone()),
        (Some("TCC"), json!([]))
    );
    e.terminar().await;
}

#[tokio::test]
async fn los_municipios_se_buscan_por_nombre_departamento_o_alias() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let buscar = |texto| buscar_municipios(&e, &ana, texto);

    let medellin = buscar("MEDELL").await;
    assert_eq!(medellin[0]["codigo"], "05001");
    assert_eq!(medellin[0]["departamento"], "Antioquia");
    let granadas = buscar("granada").await;
    assert!(
        lista(&granadas).len() >= 3,
        "Granada de Antioquia, Cundinamarca y Meta"
    );
    let en_meta = buscar("granada%20meta").await;
    assert_eq!(lista(&en_meta).len(), 1);
    assert_eq!(en_meta[0]["codigo"], "50313");
    let por_alias = buscar("mompox").await;
    assert_eq!(por_alias[0]["nombre"], "Santa Cruz de Mompox");
    assert!(lista(&buscar("m").await).is_empty(), "desde 2 letras");
    e.terminar().await;
}

#[tokio::test]
async fn una_recomendacion_se_crea_edita_y_borra_en_su_empresa() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let tcc = id_de_transportadora(&e, &ana, "TCC").await;
    let envia = id_de_transportadora(&e, &ana, "Envía").await;

    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(json!({ "ciudad": " Itagüí ", "transportadora_id": tcc, "alterna_id": envia, "nota": "Bodega en Medellín" })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let creada = r.cuerpo;
    assert_eq!(creada["ciudad"], "Itagüí");
    assert_eq!(creada["municipio"]["codigo"], "05360");
    assert_eq!(creada["alterna"]["nombre"], "Envía");
    let ruta = format!("/api/v1/envios/recomendaciones/{}", creada["id"]);

    // La misma ciudad escrita de otra forma.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(json!({ "ciudad": "ITAGUI", "transportadora_id": envia })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.codigo(), "ciudad_repetida", "{:?}", r.cuerpo);

    // Editar con la versión que se leyó; con una vieja, 409.
    let cambios =
        |version: i64| json!({ "version": version, "ciudad": "Itagüí", "transportadora_id": envia });
    let r = e.pedir(Method::PUT, &ruta, Some(cambios(1)), Some(&ana)).await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        (r.cuerpo["version"].as_i64(), r.cuerpo["alterna"].clone()),
        (Some(2), Value::Null)
    );
    let r = e.pedir(Method::PUT, &ruta, Some(cambios(1)), Some(&ana)).await;
    assert_eq!(r.codigo(), "registro_cambiado", "{:?}", r.cuerpo);

    // Otra empresa no la ve ni la toca (RLS y filtro por empresa).
    let r = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&beto))
        .await;
    assert!(!lista(&r.cuerpo).iter().any(|x| x["ciudad"] == "Itagüí"));
    let r = e.pedir(Method::PUT, &ruta, Some(cambios(2)), Some(&beto)).await;
    assert_eq!(r.codigo(), "recomendacion_no_encontrada");
    let r = e.pedir(Method::DELETE, &ruta, None, Some(&beto)).await;
    assert_eq!(r.estado, StatusCode::NOT_FOUND);

    let r = e.pedir(Method::DELETE, &ruta, None, Some(&ana)).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let acciones: Vec<String> = sqlx::query_scalar(
        "SELECT accion FROM auditoria.registro WHERE modulo = 'envios' AND empresa_id = $1 ORDER BY id",
    )
    .bind(ana.empresa.unwrap())
    .fetch_all(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(
        acciones,
        [
            "recomendacion.creada",
            "recomendacion.editada",
            "recomendacion.borrada"
        ]
    );
    e.terminar().await;
}

/// Un producto del catálogo de la empresa.
async fn crear_producto(e: &Entorno, quien: &Persona, nombre: &str, pais: &str, id_dropi: i64) -> Value {
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/productos",
            Some(json!({ "nombre": nombre, "pais": pais, "ids_dropi": [id_dropi],
                         "precios": [{ "cantidad": 1, "precio": 50000 }] })),
            Some(quien),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    r.cuerpo
}

/// Los productos de cada transportadora por producto de una ciudad, con el nombre de la transportadora.
fn por_producto(recomendacion: &Value) -> Vec<(Vec<String>, String)> {
    lista(&recomendacion["por_producto"])
        .iter()
        .map(|p| {
            let productos = lista(&p["productos"])
                .iter()
                .map(|x| x["nombre"].as_str().unwrap().to_owned())
                .collect();
            (
                productos,
                p["transportadora"]["nombre"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test]
async fn en_una_ciudad_unos_productos_van_con_otra_transportadora() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let pepe = e.invitar(&ana, "pepe", "confirmador", None).await;
    let tcc = id_de_transportadora(&e, &ana, "TCC").await;
    let envia = id_de_transportadora(&e, &ana, "Envía").await;
    let coordinadora = id_de_transportadora(&e, &ana, "Coordinadora").await;
    let reloj = crear_producto(&e, &ana, "Reloj deportivo", "CO", 7001).await;
    let crema = crear_producto(&e, &ana, "Crema facial", "CO", 7002).await;
    let de_guatemala = crear_producto(&e, &ana, "Crema facial", "GT", 7003).await["id"].clone();
    let de_beto = crear_producto(&e, &beto, "Crema de Beto", "CO", 7004).await["id"].clone();
    let (reloj_id, crema_id) = (reloj["id"].clone(), crema["id"].clone());

    // Se eligen entre los activos de Colombia, por nombre; quien no edita envíos no los pide.
    let r = e
        .pedir(Method::GET, "/api/v1/envios/productos", None, Some(&ana))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        r.cuerpo,
        json!([
            { "id": crema_id, "nombre": "Crema facial", "activo": true },
            { "id": reloj_id, "nombre": "Reloj deportivo", "activo": true },
        ])
    );
    let r = e
        .pedir(Method::GET, "/api/v1/envios/productos", None, Some(&pepe))
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    // Uno de Guatemala, uno de otra empresa o el mismo dos veces: cada error en su lugar.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(json!({
                "ciudad": "Itagüí", "transportadora_id": tcc,
                "por_producto": [
                    { "productos": [de_guatemala], "transportadora_id": envia },
                    { "productos": [de_beto], "transportadora_id": envia },
                    { "productos": [crema_id], "transportadora_id": envia },
                    { "productos": [crema_id], "transportadora_id": coordinadora },
                ]
            })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.codigo(), "datos_invalidos", "{:?}", r.cuerpo);
    let campos: Vec<&str> = lista(&r.cuerpo["errores"])
        .iter()
        .map(|x| x["campo"].as_str().unwrap())
        .collect();
    assert_eq!(
        campos,
        ["por_producto.3.productos"],
        "primero lo que se ve sin la base"
    );
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(json!({
                "ciudad": "Itagüí", "transportadora_id": tcc,
                "por_producto": [
                    { "productos": [de_guatemala], "transportadora_id": envia },
                    { "productos": [de_beto], "transportadora_id": envia },
                ]
            })),
            Some(&ana),
        )
        .await;
    let errores: Vec<(&str, &str)> = lista(&r.cuerpo["errores"])
        .iter()
        .map(|x| (x["campo"].as_str().unwrap(), x["mensaje"].as_str().unwrap()))
        .collect();
    assert_eq!(
        errores,
        [
            (
                "por_producto.0.productos",
                "«Crema facial» es de otro país: elige productos de Colombia."
            ),
            (
                "por_producto.1.productos",
                "Uno de los productos ya no está en el catálogo: recarga y vuelve a elegir."
            ),
        ]
    );

    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(json!({
                "ciudad": "Itagüí", "transportadora_id": tcc,
                "por_producto": [
                    { "productos": [reloj_id], "transportadora_id": envia, "alterna_id": tcc,
                      "nota": "Sale de Bogotá" },
                    { "productos": [crema_id], "transportadora_id": coordinadora },
                ]
            })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let creada = r.cuerpo;
    assert_eq!(creada["transportadora"]["nombre"], "TCC");
    assert_eq!(
        por_producto(&creada),
        [
            (vec!["Crema facial".to_owned()], "Coordinadora".to_owned()),
            (vec!["Reloj deportivo".to_owned()], "Envía".to_owned()),
        ]
    );
    assert_eq!(creada["por_producto"][1]["alterna"]["nombre"], "TCC");
    assert_eq!(creada["por_producto"][1]["nota"], "Sale de Bogotá");
    // Cualquiera de la empresa la consulta igual; otra empresa no la ve.
    let r = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&pepe))
        .await;
    let vista = lista(&r.cuerpo).iter().find(|x| x["id"] == creada["id"]).unwrap();
    assert_eq!(vista, &creada);
    let r = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&beto))
        .await;
    assert!(lista(&r.cuerpo).iter().all(|x| x["ciudad"] != "Itagüí"));

    // Los dos con Envía: quedan juntos. Desactivado, el reloj sigue en la ciudad, pero ya no se elige.
    let ruta = format!("/api/v1/envios/recomendaciones/{}", creada["id"]);
    let r = e
        .pedir(
            Method::PUT,
            &ruta,
            Some(json!({
                "version": 1, "ciudad": "Itagüí", "transportadora_id": tcc,
                "por_producto": [{ "productos": [reloj_id, crema_id], "transportadora_id": envia }]
            })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        por_producto(&r.cuerpo),
        [(
            vec!["Crema facial".to_owned(), "Reloj deportivo".to_owned()],
            "Envía".to_owned()
        )]
    );
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/productos/{reloj_id}"),
            Some(
                json!({ "version": reloj["version"], "nombre": "Reloj deportivo", "ids_dropi": [7001],
                         "activo": false, "precios": [{ "cantidad": 1, "precio": 50000 }] }),
            ),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let r = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&ana))
        .await;
    let vista = lista(&r.cuerpo).iter().find(|x| x["id"] == creada["id"]).unwrap();
    assert_eq!(vista["por_producto"][0]["productos"][1]["activo"], false);
    let r = e
        .pedir(Method::GET, "/api/v1/envios/productos", None, Some(&ana))
        .await;
    assert_eq!(lista(&r.cuerpo).len(), 1);
    // Sin `por_producto`, todos vuelven a ir con la de la ciudad.
    let r = e
        .pedir(
            Method::PUT,
            &ruta,
            Some(json!({ "version": 2, "ciudad": "Itagüí", "transportadora_id": tcc })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["por_producto"], json!([]));

    // Al borrar la ciudad se van las de sus productos.
    let r = e
        .pedir(
            Method::PUT,
            &ruta,
            Some(json!({
                "version": 3, "ciudad": "Itagüí", "transportadora_id": tcc,
                "por_producto": [{ "productos": [crema_id], "transportadora_id": envia }]
            })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let r = e.pedir(Method::DELETE, &ruta, None, Some(&ana)).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let quedan: i64 = sqlx::query_scalar("SELECT count(*) FROM envios.recomendacion_producto")
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(quedan, 0);
    let editada: Value = sqlx::query_scalar(
        "SELECT despues FROM auditoria.registro \
         WHERE empresa_id = $1 AND accion = 'recomendacion.editada' ORDER BY id LIMIT 1",
    )
    .bind(ana.empresa.unwrap())
    .fetch_one(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(
        editada["por_producto"],
        json!([{ "productos": ["Crema facial", "Reloj deportivo"], "transportadora": "Envía",
                 "alterna": null, "nota": null }])
    );
    e.terminar().await;
}

#[tokio::test]
async fn sin_editar_envios_se_consultan_pero_no_se_cambian() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let pepe = e.invitar(&ana, "pepe", "confirmador", None).await;
    let tcc = id_de_transportadora(&e, &ana, "TCC").await;

    let r = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&pepe))
        .await;
    assert_eq!(r.estado, StatusCode::OK);
    let r = e
        .pedir(Method::GET, "/api/v1/envios/oficinas", None, Some(&pepe))
        .await;
    assert_eq!(r.estado, StatusCode::OK);
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(json!({ "ciudad": "Bello", "transportadora_id": tcc })),
            Some(&pepe),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    e.terminar().await;
}

#[tokio::test]
async fn una_oficina_desactivada_solo_la_ve_quien_edita() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let pepe = e.invitar(&ana, "pepe", "confirmador", None).await;
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/oficinas",
            Some(json!({ "departamento": "Antioquia", "ciudad": "Envigado", "direccion": "Calle 38 Sur # 43-10" })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["municipio"]["codigo"], "05266");
    let id = r.cuerpo["id"].clone();

    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/envios/oficinas/{id}"),
            Some(
                json!({ "version": 1, "departamento": "Antioquia", "ciudad": "Envigado",
                          "direccion": "Calle 38 Sur # 43-10", "activa": false }),
            ),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["activa"], false);
    assert!(ve_la_oficina(&e, &ana, &id).await);
    assert!(
        !ve_la_oficina(&e, &pepe, &id).await,
        "sin editar_envios no ve las desactivadas"
    );
    e.terminar().await;
}

/// La oficina está en la lista de la persona, pidiendo también las desactivadas.
async fn ve_la_oficina(e: &Entorno, quien: &Persona, id: &Value) -> bool {
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/envios/oficinas?incluir_inactivas=true",
            None,
            Some(quien),
        )
        .await;
    lista(&r.cuerpo).iter().any(|o| &o["id"] == id)
}

#[tokio::test]
async fn un_alias_de_ciudad_reconoce_lo_pendiente_de_todas_las_empresas() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let soporte = e.superadministrador("soporte").await;
    let tcc = id_de_transportadora(&e, &ana, "TCC").await;
    for quien in [&ana, &beto] {
        let r = e
            .pedir(
                Method::POST,
                "/api/v1/envios/recomendaciones",
                Some(json!({ "ciudad": "GRANADA (M)", "transportadora_id": tcc })),
                Some(quien),
            )
            .await;
        assert_eq!(r.cuerpo["municipio"], Value::Null, "hay varias Granada");
    }

    let r = e
        .pedir(
            Method::GET,
            "/api/v1/plataforma/municipios/sin-reconocer",
            None,
            Some(&soporte),
        )
        .await;
    let pendiente = lista(&r.cuerpo)
        .iter()
        .find(|c| c["ciudad"] == "granada (m)")
        .unwrap();
    assert_eq!(
        (pendiente["empresas"].as_i64(), pendiente["ejemplo"].as_str()),
        (Some(2), Some("GRANADA (M)"))
    );
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/envios/municipios?texto=granada%20meta",
            None,
            Some(&soporte),
        )
        .await;
    let granada_meta = r.cuerpo[0]["id"].clone();

    let alias = json!({ "pais": "CO", "ciudad": "Granada (M)", "municipio_id": granada_meta });
    let r = e
        .pedir(
            Method::PUT,
            "/api/v1/plataforma/municipios/alias",
            Some(alias),
            Some(&soporte),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["alias"]["ciudad"], "granada (m)");
    assert_eq!(r.cuerpo["reconocidas"], 2);
    for quien in [&ana, &beto] {
        let r = e
            .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(quien))
            .await;
        let granada = lista(&r.cuerpo)
            .iter()
            .find(|x| x["ciudad"] == "GRANADA (M)")
            .unwrap();
        assert_eq!(granada["municipio"]["codigo"], "50313");
    }
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/plataforma/municipios/sin-reconocer",
            None,
            Some(&soporte),
        )
        .await;
    assert!(!lista(&r.cuerpo).iter().any(|c| c["ciudad"] == "granada (m)"));

    // Desde ahora, una empresa que la escribe así la reconoce de una vez.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/oficinas",
            Some(json!({ "ciudad": "granada (m)", "direccion": "Calle 15 # 14-20" })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.cuerpo["municipio"]["codigo"], "50313", "{:?}", r.cuerpo);

    // Quitar el alias no cambia lo reconocido.
    let r = e
        .pedir(
            Method::DELETE,
            "/api/v1/plataforma/municipios/alias?pais=CO&ciudad=GRANADA%20(M)",
            None,
            Some(&soporte),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/plataforma/municipios/alias",
            None,
            Some(&soporte),
        )
        .await;
    // Queda el de la migración, que solo vale en el Meta (como lo escribe Dropi).
    let quedan: Vec<&Value> = lista(&r.cuerpo)
        .iter()
        .filter(|a| a["ciudad"] == "granada (m)")
        .collect();
    assert_eq!(quedan.len(), 1);
    assert_eq!(quedan[0]["departamento"], "meta");
    let r = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&beto))
        .await;
    let granada = lista(&r.cuerpo)
        .iter()
        .find(|x| x["ciudad"] == "GRANADA (M)")
        .unwrap();
    assert_eq!(granada["municipio"]["codigo"], "50313");
    e.terminar().await;
}

/// Lo que la ficha de un pedido dice de su transportadora recomendada: por cada línea, sus productos (o «ciudad») y la
/// transportadora.
fn recomendada(ficha: &Value) -> Vec<(String, String)> {
    lista(&ficha["recomendada"]["lineas"])
        .iter()
        .map(|l| {
            let productos = l["productos"].as_array().map_or_else(
                || "ciudad".to_owned(),
                |p| {
                    p.iter()
                        .map(|x| x.as_str().unwrap())
                        .collect::<Vec<_>>()
                        .join(", ")
                },
            );
            (productos, l["transportadora"].as_str().unwrap().to_owned())
        })
        .collect()
}

fn linea(producto: i64, nombre: &str) -> LineaRecibida {
    LineaRecibida {
        producto_id_externo: Some(producto),
        nombre: nombre.into(),
        cantidad: 1,
        costo: None,
        costo_del_pedido: false,
    }
}

/// ENV-12 · La ficha de un pedido trae la transportadora que la empresa recomienda en su ciudad: la de la
/// ciudad o, si sus productos van con otra allí, la de ellos; y avisa si Dropi lo tiene con otra.
#[tokio::test]
async fn la_ficha_del_pedido_trae_la_transportadora_recomendada() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let perfil = e.perfil_confirmador(&ana).await;
    let dalia = e.invitar(&ana, "dalia", "confirmador", Some(perfil)).await;
    let fuente = e.fuente(ana.empresa.unwrap(), "Cuenta Uno").await;
    let crema = crear_producto(&e, &ana, "Crema facial", "CO", 555).await["id"].clone();
    crear_producto(&e, &ana, "Reloj deportivo", "CO", 556).await;
    let tcc = id_de_transportadora(&e, &ana, "TCC").await;
    let coordinadora = id_de_transportadora(&e, &ana, "Coordinadora").await;
    // En Medellín, TCC (de la semilla); en Dropi van con Coordinadora.
    e.registrar(
        &fuente,
        &[
            pedido_recibido(9101),
            PedidoRecibido {
                lineas: vec![linea(555, "Crema facial"), linea(556, "Reloj deportivo")],
                ..pedido_recibido(9102)
            },
            PedidoRecibido {
                transportadora: "TCC".into(),
                ..pedido_recibido(9103)
            },
            PedidoRecibido {
                departamento: "ANTIOQUIA".into(),
                ciudad: "YARUMAL".into(),
                ..pedido_recibido(9104)
            },
        ],
    )
    .await;
    let ficha = async |id_externo: i64| {
        let id = e.id_del_pedido(id_externo, &ana).await;
        let r = e
            .pedir(
                Method::GET,
                &format!("/api/v1/pedidos/{id}/gestion"),
                None,
                Some(&dalia),
            )
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        r.cuerpo
    };

    let f = ficha(9101).await;
    assert_eq!(f["recomendada"]["ciudad"], "Medellín");
    assert_eq!(recomendada(&f), [("ciudad".to_owned(), "TCC".to_owned())]);
    assert_eq!(
        f["recomendada"]["lineas"][0]["nota"],
        "Veloces solo si la bodega es de Cali o Bogotá"
    );
    assert_eq!(f["recomendada"]["otra_en_dropi"], true);
    assert_eq!(ficha(9103).await["recomendada"]["otra_en_dropi"], false);
    assert_eq!(ficha(9104).await["recomendada"], Value::Null, "nada en Yarumal");

    // La crema va con Coordinadora en Medellín: el pedido de cremas ya va bien; el de crema y reloj, con las dos.
    let recomendaciones = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&ana))
        .await
        .cuerpo;
    let medellin = lista(&recomendaciones)
        .iter()
        .find(|r| r["ciudad"] == "Medellín")
        .unwrap()
        .clone();
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/envios/recomendaciones/{}", medellin["id"]),
            Some(json!({
                "ciudad": "Medellín", "transportadora_id": tcc,
                "nota": medellin["nota"], "version": medellin["version"],
                "por_producto": [{ "productos": [crema], "transportadora_id": coordinadora, "alterna_id": tcc }]
            })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let f = ficha(9101).await;
    assert_eq!(
        recomendada(&f),
        [("Crema facial".to_owned(), "Coordinadora".to_owned())]
    );
    assert_eq!(f["recomendada"]["lineas"][0]["alterna"], "TCC");
    assert_eq!(f["recomendada"]["otra_en_dropi"], false);
    let f = ficha(9102).await;
    assert_eq!(
        recomendada(&f),
        [
            ("Crema facial".to_owned(), "Coordinadora".to_owned()),
            ("ciudad".to_owned(), "TCC".to_owned()),
        ]
    );
    assert_eq!(f["recomendada"]["otra_en_dropi"], false, "van con dos");
    assert_eq!(
        ficha(9103).await["recomendada"]["otra_en_dropi"],
        false,
        "TCC es la alterna"
    );

    // «Ninguna» para Medellín, solo la de la crema: sin ella no se guarda, y no tiene alterna.
    let ruta = format!("/api/v1/envios/recomendaciones/{}", medellin["id"]);
    let sin_la_de_la_ciudad = |version: &Value, cambio: Value| {
        let mut cuerpo = json!({
            "ciudad": "Medellín", "transportadora_id": null, "version": version,
            "por_producto": [{ "productos": [crema], "transportadora_id": coordinadora }]
        });
        cuerpo
            .as_object_mut()
            .unwrap()
            .extend(cambio.as_object().unwrap().clone());
        cuerpo
    };
    let version = r.cuerpo["version"].clone();
    for (cambio, campo) in [
        (json!({ "por_producto": [] }), "transportadora_id"),
        (json!({ "alterna_id": tcc }), "alterna_id"),
    ] {
        let r = e
            .pedir(
                Method::PUT,
                &ruta,
                Some(sin_la_de_la_ciudad(&version, cambio)),
                Some(&ana),
            )
            .await;
        assert_eq!(r.codigo(), "datos_invalidos", "{:?}", r.cuerpo);
        assert_eq!(r.cuerpo["errores"][0]["campo"], campo);
    }
    let r = e
        .pedir(
            Method::PUT,
            &ruta,
            Some(sin_la_de_la_ciudad(&version, json!({}))),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        (&r.cuerpo["transportadora"], &r.cuerpo["alterna"]),
        (&Value::Null, &Value::Null)
    );
    let f = ficha(9101).await;
    assert_eq!(
        recomendada(&f),
        [("Crema facial".to_owned(), "Coordinadora".to_owned())]
    );
    assert_eq!(f["recomendada"]["otra_en_dropi"], false);
    // El reloj queda sin recomendada: sale solo la de la crema, sin comparar con Dropi.
    let f = ficha(9102).await;
    assert_eq!(
        recomendada(&f),
        [("Crema facial".to_owned(), "Coordinadora".to_owned())]
    );
    assert_eq!(f["recomendada"]["otra_en_dropi"], false);
    assert_eq!(
        ficha(9103).await["recomendada"]["otra_en_dropi"],
        true,
        "en Dropi va con TCC"
    );
    e.terminar().await;
}

/// Cada hoja de un libro de Excel, por su nombre y en su orden, con sus filas como texto (el encabezado primero).
fn hojas(bytes: Vec<u8>) -> Vec<(String, Vec<Vec<String>>)> {
    use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
    let mut libro: Xlsx<_> = open_workbook_from_rs(std::io::Cursor::new(bytes)).unwrap();
    libro
        .sheet_names()
        .into_iter()
        .map(|nombre| {
            let filas = libro
                .worksheet_range(&nombre)
                .unwrap()
                .rows()
                .map(|f| {
                    f.iter()
                        .map(|c| match c {
                            Data::Empty => String::new(),
                            Data::String(s) => s.clone(),
                            Data::Float(n) => n.to_string(),
                            otro => format!("{otro:?}"),
                        })
                        .collect()
                })
                .collect();
            (nombre, filas)
        })
        .collect()
}

/// ENV-11 · Las transportadoras por ciudad y producto y las oficinas se descargan en un Excel de dos hojas, con
/// `exportar`: solo las de la empresa, y las apagadas solo para quien edita envíos.
#[tokio::test]
async fn las_transportadoras_y_las_oficinas_se_descargan_en_excel() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let perfil = e.perfil_confirmador(&ana).await;
    let dalia = e.invitar(&ana, "dalia", "confirmador", Some(perfil)).await;
    let coordinadora = id_de_transportadora(&e, &ana, "Coordinadora").await;
    let tcc = id_de_transportadora(&e, &ana, "TCC").await;
    let crema = crear_producto(&e, &ana, "Crema facial", "CO", 7101).await["id"].clone();
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(
                json!({ "ciudad": "Itagüí", "transportadora_id": tcc, "nota": "Sale el mismo día",
                         "por_producto": [{ "productos": [crema], "transportadora_id": coordinadora }] }),
            ),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    for (direccion, activa) in [("Calle 50 # 40-10", true), ("Carrera 1 # 2-3", false)] {
        let r = e
            .pedir(
                Method::POST,
                "/api/v1/envios/oficinas",
                Some(
                    json!({ "departamento": "Antioquia", "ciudad": "Itagüí", "direccion": direccion,
                             "transportadora_id": tcc, "activa": activa }),
                ),
                Some(&ana),
            )
            .await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    }

    const RUTA: &str = "/api/v1/envios/descarga";
    let (estado, cabeceras, bytes) = e.descargar(RUTA, &ana).await;
    assert_eq!(estado, StatusCode::OK);
    assert_eq!(
        cabeceras["content-type"],
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    assert_eq!(
        cabeceras["content-disposition"],
        "attachment; filename=\"transportadoras-y-oficinas.xlsx\""
    );
    let libro = hojas(bytes);
    assert_eq!(libro[0].0, "Transportadoras");
    assert_eq!(libro[1].0, "Oficinas");
    let transportadoras = &libro[0].1;
    assert_eq!(
        transportadoras[0],
        [
            "Ciudad",
            "Departamento",
            "Producto",
            "Transportadora",
            "Alterna",
            "Nota"
        ]
    );
    // Con las de la semilla (ENV-07): Itagüí, con la crema aparte.
    let itagui: Vec<&Vec<String>> = transportadoras.iter().filter(|f| f[0] == "Itagüí").collect();
    assert_eq!(
        itagui,
        [
            &vec!["Itagüí", "Antioquia", "Los demás", "TCC", "", "Sale el mismo día"],
            &vec!["Itagüí", "Antioquia", "Crema facial", "Coordinadora", "", ""],
        ]
        .map(|f| f.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>())
        .iter()
        .collect::<Vec<_>>()
    );
    assert!(
        transportadoras
            .iter()
            .any(|f| f[0] == "Medellín" && f[2] == "Todos")
    );
    let oficinas = &libro[1].1;
    assert_eq!(oficinas[0].last().map(String::as_str), Some("Activa"));
    let de_itagui: Vec<(&str, &str)> = oficinas
        .iter()
        .filter(|f| f[1] == "Itagüí")
        .map(|f| (f[2].as_str(), f[6].as_str()))
        .collect();
    assert_eq!(de_itagui.len(), 2);
    assert!(de_itagui.contains(&("Carrera 1 # 2-3", "No")));

    // Quien descarga sin editar envíos no ve las apagadas; sin `exportar`, nada; otra empresa, lo suyo.
    let r = e.pedir(Method::GET, RUTA, None, Some(&dalia)).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::FORBIDDEN, "sin_permiso"),
        "el perfil Confirmador edita envíos, pero no descarga listas"
    );
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/perfiles",
            Some(
                json!({ "nombre": "Descargas", "descripcion": "Ve pedidos y descarga listas",
                         "permisos": ["ver_pedidos", "exportar"] }),
            ),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let pepe = e
        .invitar(&ana, "pepe", "confirmador", r.cuerpo["id"].as_i64())
        .await;
    let (estado, _, bytes) = e.descargar(RUTA, &pepe).await;
    assert_eq!(estado, StatusCode::OK);
    let oficinas = &hojas(bytes)[1].1;
    assert_eq!(oficinas[0].last().map(String::as_str), Some("Usos"));
    assert!(oficinas.iter().all(|f| f[2] != "Carrera 1 # 2-3"));
    let (estado, _, bytes) = e.descargar(RUTA, &beto).await;
    assert_eq!(estado, StatusCode::OK);
    let libro = hojas(bytes);
    assert!(libro[0].1.iter().all(|f| f[0] != "Itagüí"));
    assert!(libro[1].1.iter().all(|f| f[1] != "Itagüí"));
    e.terminar().await;
}
