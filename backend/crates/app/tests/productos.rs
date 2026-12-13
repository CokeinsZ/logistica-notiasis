//! Productos por HTTP con PostgreSQL real y el rol de la aplicación: IDs de Dropi únicos por empresa,
//! precios por cantidad con vigencia (PRO-01 a PRO-03), proveedores (PRO-05) y quién puede qué.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona};
use jiff::ToSpan;
use jiff::civil::Date;
use nucleo::{Reloj, RelojSistema};
use serde_json::{Value, json};

fn lista(cuerpo: &Value) -> &Vec<Value> {
    cuerpo.as_array().unwrap()
}

/// Crea un producto y devuelve su cuerpo.
async fn crear_producto(e: &Entorno, quien: &Persona, producto: Value) -> Value {
    let r = e
        .pedir(Method::POST, "/api/v1/productos", Some(producto), Some(quien))
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    r.cuerpo
}

async fn crear_proveedor(e: &Entorno, quien: &Persona, nombre: &str) -> Value {
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/proveedores",
            Some(json!({ "nombre": nombre, "ciudad_bodega": "Bogotá" })),
            Some(quien),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    r.cuerpo
}

async fn nombres_de_productos(e: &Entorno, quien: &Persona, incluir_inactivos: bool) -> Vec<String> {
    let ruta = format!("/api/v1/productos?incluir_inactivos={incluir_inactivos}");
    let r = e.pedir(Method::GET, &ruta, None, Some(quien)).await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    lista(&r.cuerpo)
        .iter()
        .map(|p| p["nombre"].as_str().unwrap().to_owned())
        .collect()
}

async fn acciones_auditadas(e: &Entorno, quien: &Persona) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT accion FROM auditoria.registro WHERE modulo = 'productos' AND empresa_id = $1 ORDER BY id",
    )
    .bind(quien.empresa.unwrap())
    .fetch_all(&e.base.propietario)
    .await
    .unwrap()
}

/// El precio x1 del producto en una fecha, como lo consultará la alerta de precio.
async fn precio_x1_en(e: &Entorno, producto: i64, fecha: Date) -> Option<i64> {
    sqlx::query_scalar("SELECT productos.precio_en($1, 1, $2::date)")
        .bind(producto)
        .bind(fecha.to_string())
        .fetch_one(&e.base.propietario)
        .await
        .unwrap()
}

#[tokio::test]
async fn un_producto_guarda_sus_ids_y_precios_y_un_precio_nuevo_rige_desde_hoy() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let bodega = crear_proveedor(&e, &ana, "Bodega Central").await;
    let reloj = crear_producto(
        &e,
        &ana,
        json!({
            "nombre": "Reloj  Cayenne Pro", "ids_dropi": [67890, 12345, 67890],
            "especificaciones": "Talla única.\nColor negro.", "proveedor_id": bodega["id"],
            "precios": [{ "cantidad": 2, "precio": 99000 }, { "cantidad": 1, "precio": 59900 }]
        }),
    )
    .await;
    assert_eq!(reloj["nombre"], "Reloj Cayenne Pro");
    assert_eq!(reloj["ids_dropi"], json!([12345, 67890]));
    assert_eq!(
        reloj["precios"],
        json!([{ "cantidad": 1, "precio": 59900 }, { "cantidad": 2, "precio": 99000 }])
    );
    assert_eq!(reloj["proveedor"]["nombre"], "Bodega Central");
    assert_eq!(reloj["proveedor"]["ciudad_bodega"], "Bogotá");
    assert_eq!(
        (reloj["activo"].clone(), reloj["version"].clone()),
        (json!(true), json!(1))
    );

    // Los precios de hace diez días (así la base guarda el historial de verdad).
    let id = reloj["id"].as_i64().unwrap();
    sqlx::query(
        "UPDATE productos.precio SET vigencia = daterange(lower(vigencia) - 10, NULL) WHERE producto_id = $1",
    )
    .bind(id)
    .execute(&e.base.propietario)
    .await
    .unwrap();
    let hoy = RelojSistema.hoy();
    let hace_diez_dias = hoy.checked_sub(10.days()).unwrap();
    let ayer = hoy.yesterday().unwrap();

    // Sube el x1 y se quita el x2: el x1 viejo termina ayer, igual que el x2.
    let ruta = format!("/api/v1/productos/{id}");
    let cambio = json!({
        "version": 1, "nombre": "Reloj Cayenne Pro", "ids_dropi": [12345], "proveedor_id": bodega["id"],
        "precios": [{ "cantidad": 1, "precio": 64900 }]
    });
    let r = e
        .pedir(Method::PUT, &ruta, Some(cambio.clone()), Some(&ana))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["precios"], json!([{ "cantidad": 1, "precio": 64900 }]));
    assert_eq!(r.cuerpo["ids_dropi"], json!([12345]));
    assert_eq!(r.cuerpo["version"], 2);
    let r = e
        .pedir(Method::GET, &format!("{ruta}/precios"), None, Some(&ana))
        .await;
    assert_eq!(
        r.cuerpo,
        json!([
            { "cantidad": 1, "precio": 64900, "desde": hoy.to_string(), "hasta": null },
            { "cantidad": 1, "precio": 59900, "desde": hace_diez_dias.to_string(), "hasta": ayer.to_string() },
            { "cantidad": 2, "precio": 99000, "desde": hace_diez_dias.to_string(), "hasta": ayer.to_string() },
        ])
    );
    // La alerta de precio (fase 5) compara cada pedido con el precio de su fecha.
    assert_eq!(precio_x1_en(&e, id, ayer).await, Some(59900));
    assert_eq!(precio_x1_en(&e, id, hoy).await, Some(64900));
    assert_eq!(
        precio_x1_en(&e, id, hace_diez_dias.yesterday().unwrap()).await,
        None
    );

    // Con la versión que ya no es: 409 y nada cambia.
    let r = e.pedir(Method::PUT, &ruta, Some(cambio), Some(&ana)).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "registro_cambiado")
    );
    assert_eq!(
        acciones_auditadas(&e, &ana).await,
        ["proveedor.creado", "producto.creado", "producto.editado"]
    );
    e.terminar().await;
}

#[tokio::test]
async fn un_id_de_dropi_o_un_nombre_repetido_no_deja_nada_guardado() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let gorra = crear_producto(
        &e,
        &ana,
        json!({ "nombre": "Gorra Trucker", "ids_dropi": [111], "precios": [{ "cantidad": 1, "precio": 30000 }] }),
    )
    .await;

    // Otro producto con un ID de la gorra: 409 con el nombre del producto que lo tiene.
    let reloj = json!({
        "nombre": "Reloj", "ids_dropi": [222, 111], "precios": [{ "cantidad": 1, "precio": 59900 }]
    });
    let r = e
        .pedir(Method::POST, "/api/v1/productos", Some(reloj), Some(&ana))
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "id_dropi_repetido")
    );
    assert_eq!(r.cuerpo["errores"][0]["campo"], "ids_dropi");
    assert_eq!(
        r.cuerpo["errores"][0]["mensaje"],
        "Estos IDs de Dropi ya son de otro producto: 111 (Gorra Trucker)."
    );
    assert_eq!(nombres_de_productos(&e, &ana, true).await, ["Gorra Trucker"]);
    let ids_guardados: i64 = sqlx::query_scalar("SELECT count(*) FROM productos.id_externo")
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(ids_guardados, 1, "ni el producto ni su otro ID quedaron");

    // El mismo nombre escrito de otra forma: 409 en el campo nombre.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/productos",
            Some(json!({ "nombre": "GORRA  trucker", "ids_dropi": [], "precios": [] })),
            Some(&ana),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "producto_repetido")
    );
    assert_eq!(r.cuerpo["errores"][0]["campo"], "nombre");

    // Al editar, un ID ajeno tampoco deja a medias los precios ni el nombre.
    let reloj = crear_producto(
        &e,
        &ana,
        json!({ "nombre": "Reloj", "ids_dropi": [222], "precios": [{ "cantidad": 1, "precio": 59900 }] }),
    )
    .await;
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/productos/{}", reloj["id"]),
            Some(json!({
                "version": 1, "nombre": "Reloj nuevo", "ids_dropi": [222, 111],
                "precios": [{ "cantidad": 1, "precio": 1000 }]
            })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.codigo(), "id_dropi_repetido");
    let r = e.pedir(Method::GET, "/api/v1/productos", None, Some(&ana)).await;
    let guardado = lista(&r.cuerpo).iter().find(|p| p["id"] == reloj["id"]).unwrap();
    assert_eq!(guardado, &reloj, "sigue como estaba");

    // Datos inválidos: 422 con cada campo.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/productos",
            Some(json!({ "nombre": "x", "ids_dropi": [0], "precios": [{ "cantidad": 21, "precio": 1 }] })),
            Some(&ana),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );
    let campos: Vec<&str> = lista(&r.cuerpo["errores"])
        .iter()
        .map(|c| c["campo"].as_str().unwrap())
        .collect();
    assert_eq!(campos, ["nombre", "ids_dropi", "precios"]);
    assert_eq!(gorra["version"], 1);
    e.terminar().await;
}

#[tokio::test]
async fn otra_empresa_puede_vender_el_mismo_producto_pero_no_usar_los_proveedores_ajenos() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let beto = e.empresa_con_propietario("Tienda Dos", "beto").await;
    let producto = json!({ "nombre": "Gorra Trucker", "ids_dropi": [111], "precios": [] });
    crear_producto(&e, &ana, producto.clone()).await;
    crear_producto(&e, &beto, producto).await;

    let bodega_de_ana = crear_proveedor(&e, &ana, "Bodega Central").await;
    crear_proveedor(&e, &beto, "Bodega Central").await;
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/productos",
            Some(json!({ "nombre": "Reloj", "ids_dropi": [], "precios": [], "proveedor_id": bodega_de_ana["id"] })),
            Some(&beto),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );
    assert_eq!(r.cuerpo["errores"][0]["campo"], "proveedor_id");
    assert_eq!(nombres_de_productos(&e, &beto, true).await, ["Gorra Trucker"]);
    e.terminar().await;
}

#[tokio::test]
async fn quien_confirma_ve_los_productos_pero_no_los_cambia_ni_ve_los_proveedores() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let r = e.pedir(Method::GET, "/api/v1/perfiles", None, Some(&ana)).await;
    let perfil_confirmador = lista(&r.cuerpo)
        .iter()
        .find(|p| p["nombre"] == "Confirmador")
        .unwrap()["id"]
        .as_i64();
    let luisa = e.invitar(&ana, "luisa", "confirmador", perfil_confirmador).await;
    let pepe = e.invitar(&ana, "pepe", "confirmador", None).await;
    let gorra = crear_producto(
        &e,
        &ana,
        json!({ "nombre": "Gorra", "ids_dropi": [], "precios": [{ "cantidad": 1, "precio": 30000 }] }),
    )
    .await;
    crear_producto(
        &e,
        &ana,
        json!({ "nombre": "Reloj viejo", "ids_dropi": [], "precios": [], "activo": false }),
    )
    .await;

    // Con `gestionar_pedidos` (perfil Confirmador): ve los activos y el historial de precios.
    assert_eq!(nombres_de_productos(&e, &luisa, true).await, ["Gorra"]);
    assert_eq!(
        nombres_de_productos(&e, &ana, true).await,
        ["Gorra", "Reloj viejo"]
    );
    let r = e
        .pedir(
            Method::GET,
            &format!("/api/v1/productos/{}/precios", gorra["id"]),
            None,
            Some(&luisa),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let prohibidas = [
        (
            Method::POST,
            "/api/v1/productos".to_owned(),
            Some(json!({ "nombre": "Otra", "ids_dropi": [], "precios": [] })),
        ),
        (
            Method::PUT,
            format!("/api/v1/productos/{}", gorra["id"]),
            Some(json!({ "version": 1, "nombre": "Gorra", "ids_dropi": [], "precios": [] })),
        ),
        (Method::GET, "/api/v1/proveedores".to_owned(), None),
        (
            Method::POST,
            "/api/v1/proveedores".to_owned(),
            Some(json!({ "nombre": "Bodega" })),
        ),
    ];
    for (metodo, ruta, cuerpo) in prohibidas {
        let r = e.pedir(metodo.clone(), &ruta, cuerpo, Some(&luisa)).await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::FORBIDDEN, "sin_permiso"),
            "{metodo} {ruta}"
        );
    }
    // Sin permisos, ni los ve.
    let r = e.pedir(Method::GET, "/api/v1/productos", None, Some(&pepe)).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    e.terminar().await;
}

#[tokio::test]
async fn los_proveedores_se_editan_y_se_desactivan_sin_perder_sus_productos() {
    let e = Entorno::nuevo().await;
    let ana = e.empresa_con_propietario("Tienda Uno", "ana").await;
    let bodega = crear_proveedor(&e, &ana, "Bodega Central").await;
    crear_producto(
        &e,
        &ana,
        json!({ "nombre": "Gorra", "ids_dropi": [], "precios": [], "proveedor_id": bodega["id"] }),
    )
    .await;

    let r = e
        .pedir(
            Method::POST,
            "/api/v1/proveedores",
            Some(json!({ "nombre": "BODEGA central" })),
            Some(&ana),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "proveedor_repetido")
    );

    let ruta = format!("/api/v1/proveedores/{}", bodega["id"]);
    let desactivar = json!({
        "version": 1, "nombre": "Bodega Central", "id_externo": "4521", "ciudad_bodega": "Bogotá",
        "contacto": "Laura, de la bodega", "notas": "Despacha de lunes a sábado.", "activo": false
    });
    let r = e
        .pedir(Method::PUT, &ruta, Some(desactivar.clone()), Some(&ana))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["activo"], false);
    assert_eq!(r.cuerpo["version"], 2);
    assert_eq!(r.cuerpo["productos"], 1);
    let r = e.pedir(Method::PUT, &ruta, Some(desactivar), Some(&ana)).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "registro_cambiado")
    );

    let r = e
        .pedir(Method::GET, "/api/v1/proveedores", None, Some(&ana))
        .await;
    assert!(lista(&r.cuerpo).is_empty());
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/proveedores?incluir_inactivos=true",
            None,
            Some(&ana),
        )
        .await;
    assert_eq!(lista(&r.cuerpo).len(), 1);
    assert_eq!(r.cuerpo[0]["id_externo"], "4521");

    // El producto lo conserva (desactivado) y avisa de dónde despacha.
    let r = e.pedir(Method::GET, "/api/v1/productos", None, Some(&ana)).await;
    assert_eq!(
        r.cuerpo[0]["proveedor"],
        json!({ "id": bodega["id"], "nombre": "Bodega Central", "id_externo": "4521", "ciudad_bodega": "Bogotá", "activo": false })
    );
    assert_eq!(
        acciones_auditadas(&e, &ana).await,
        ["proveedor.creado", "producto.creado", "proveedor.desactivado"]
    );
    e.terminar().await;
}
