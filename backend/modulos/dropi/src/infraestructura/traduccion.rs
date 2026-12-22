//! Traducción de los pedidos de Dropi a [`PedidoRecibido`] (capa anticorrupción): lo que significa cada campo
//! de Dropi queda aquí y en ningún otro lugar. Replica lo que hacía el script (`legado/`):
//!
//! - dirección: `dir` y `colonia`, unidas con « - »;
//! - transportadora: `distribution_company.name` o, si no viene, `shipping_company`;
//! - cliente: `name` y `surname`; tienda: `shop.name`; guía: `shipping_guide`;
//! - líneas: `orderdetails`, con `product_id` (o `product.id`), `product.name` y `quantity`;
//! - novedad (GES-18): `novedad_servientrega`, el texto de la última que reportó la transportadora (de cualquier
//!   transportadora, a pesar del nombre). Dropi la deja después de solucionada.
//! - novedades (NOV-01, fase 12): el estado «NOVEDAD SOLUCIONADA» (con o sin tilde, en cualquier país) soluciona la
//!   novedad; el pedido completo trae en `history` cada cambio de estado con su hora (`created_at`) y lo que reportó
//!   la transportadora (`novedad_servientrega`, si lo trae).
//! - dinero (DIN-01 a DIN-03, fase 11):
//!   - con recaudo: `rate_type` («CON RECAUDO» o «SIN RECAUDO»);
//!   - el costo de cada unidad: `orderdetails[].supplier_price`, el del día del pedido (solo en `GET /myorders/{id}`)
//!     o, si no viene, `orderdetails[].product.sale_price`, el precio de hoy del producto (el de las listas);
//!   - del pedido completo (`GET /myorders/{id}`, que trae `history`): lo que gana la tienda si se entrega,
//!     `dropshipper_amount_to_win` (puede ser negativo), y la comisión, `monetary_data.wb_comission_amount`.
//!
//! Las fechas llegan sin zona, en la hora del país de la cuenta, y los montos en la unidad mayor de su moneda
//! (a veces con decimales: `23714.5`): se guardan en la unidad menor, redondeados.
//!
//! Dropi manda los datos sin esquema: un campo puede faltar, venir `null` o como número en vez de texto. Se
//! acepta lo razonable; un pedido sin número, fecha o estado no se puede registrar ([`Malformado`]).

use std::str::FromStr;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use nucleo::{FormatoTelefono, Telefono};
use pedidos::api::{DineroRecibido, EntradaDeHistorial, LineaRecibida, PedidoRecibido};
use serde_json::Value;

/// Cómo leer los pedidos de una cuenta: los de su país (ADR 0014).
#[derive(Debug, Clone)]
pub(crate) struct Lectura {
    pub(crate) zona: TimeZone,
    /// Decimales de la moneda (COP: 0).
    pub(crate) decimales: u8,
    pub(crate) prefijo_telefono: String,
    pub(crate) digitos_celular: usize,
}

/// Un pedido que no se puede registrar. Solo dice qué falta: nunca datos del cliente.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("el pedido {id} de Dropi no se puede leer: {motivo}")]
pub(crate) struct Malformado {
    pub(crate) id: i64,
    pub(crate) motivo: &'static str,
}

/// El número de Dropi de un pedido.
pub(crate) fn id_de(pedido: &Value) -> Option<i64> {
    match pedido.get("id")? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|id| *id > 0)
}

/// Un texto: con los espacios de los lados quitados; `None` si no viene o está vacío. Los números se aceptan
/// como texto (Dropi a veces manda así el celular o la guía).
fn texto(valor: Option<&Value>) -> Option<String> {
    let texto = match valor? {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!texto.is_empty()).then_some(texto)
}

fn campo(pedido: &Value, nombre: &str) -> Option<String> {
    texto(pedido.get(nombre))
}

/// Un monto en la unidad menor de la moneda, con su signo: `23714.5` con 0 decimales es `23715`.
fn monto_con_signo(valor: Option<&Value>, decimales: u8) -> Option<i64> {
    let numero = match valor? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    let escalado = (numero * 10_f64.powi(i32::from(decimales))).round();
    // Fuera de rango o no finito: no es un monto.
    (escalado.is_finite() && escalado.abs() < 1e15).then_some(escalado as i64)
}

/// Un monto que no puede ser negativo (un total, un flete, un precio): lo negativo cuenta como 0.
fn monto(valor: Option<&Value>, decimales: u8) -> Option<i64> {
    monto_con_signo(valor, decimales).map(|m| m.max(0))
}

/// `rate_type`: «CON RECAUDO» (el cliente paga al recibir) o «SIN RECAUDO».
fn con_recaudo(pedido: &Value) -> Option<bool> {
    let tipo = campo(pedido, "rate_type")?.to_uppercase();
    if tipo.starts_with("CON") {
        Some(true)
    } else if tipo.starts_with("SIN") {
        Some(false)
    } else {
        None
    }
}

/// DIN-03 · El pedido completo (`GET /myorders/{id}`) trae su historial y lo que gana la tienda; las listas, no.
fn es_completo(pedido: &Value) -> bool {
    pedido.get("history").is_some_and(Value::is_array) || pedido.get("dropshipper_amount_to_win").is_some()
}

/// Una fecha de Dropi: sin zona es la hora del país de la cuenta; con zona (por si algún día la manda), la
/// que diga.
fn instante(valor: Option<&Value>, zona: &TimeZone) -> Option<Timestamp> {
    let texto = texto(valor)?;
    if let Ok(t) = Timestamp::from_str(&texto) {
        return Some(t);
    }
    let local = DateTime::from_str(&texto).ok()?;
    zona.to_ambiguous_timestamp(local).compatible().ok()
}

fn linea(detalle: &Value, decimales: u8) -> Option<LineaRecibida> {
    let producto = detalle.get("product");
    let nombre = producto.and_then(|p| campo(p, "name"))?;
    let id = detalle
        .get("product_id")
        .and_then(Value::as_i64)
        .or_else(|| producto.and_then(|p| p.get("id")).and_then(Value::as_i64))
        .filter(|id| *id > 0);
    let cantidad = detalle
        .get("quantity")
        .and_then(|c| {
            c.as_u64()
                .or_else(|| c.as_f64().map(|f| f.max(0.0).round() as u64))
        })
        .and_then(|c| u32::try_from(c).ok())
        .unwrap_or(1);
    // El del día del pedido, si viene; si no, el precio de hoy del producto.
    let del_pedido = monto(detalle.get("supplier_price"), decimales);
    let costo = del_pedido.or_else(|| producto.and_then(|p| monto(p.get("sale_price"), decimales)));
    Some(LineaRecibida {
        producto_id_externo: id,
        nombre,
        cantidad,
        costo,
        costo_del_pedido: del_pedido.is_some(),
    })
}

/// Desde cuándo tiene el pedido su estado actual, según su historial (solo lo trae `GET /myorders/{id}`): la
/// última entrada con ese estado.
fn estado_desde(pedido: &Value, estado: &str, zona: &TimeZone) -> Option<Timestamp> {
    pedido
        .get("history")?
        .as_array()?
        .iter()
        .filter(|h| campo(h, "status").is_some_and(|s| s.eq_ignore_ascii_case(estado)))
        .filter_map(|h| instante(h.get("created_at"), zona))
        .max()
}

/// NOV-01 · Si un estado de Dropi soluciona la novedad: «NOVEDAD SOLUCIONADA» (o «SOLUCIONADA EN …»: cualquier estado
/// que diga «solucionada»).
fn soluciona_novedad(estado: &str) -> bool {
    estado.to_uppercase().contains("SOLUCIONAD")
}

/// NOV-01 · El historial de estados del pedido completo: cada entrada con estado y hora; las que no los traen se
/// ignoran.
fn historial(pedido: &Value, zona: &TimeZone) -> Option<Vec<EntradaDeHistorial>> {
    let entradas = pedido.get("history")?.as_array()?;
    Some(
        entradas
            .iter()
            .filter_map(|h| {
                let estado = campo(h, "status")?;
                let en = instante(h.get("created_at"), zona)?;
                Some(EntradaDeHistorial {
                    soluciona_novedad: soluciona_novedad(&estado),
                    estado,
                    en,
                    novedad: campo(h, "novedad_servientrega"),
                })
            })
            .collect(),
    )
}

/// Traduce un pedido de Dropi (de una lista o de `GET /myorders/{id}`).
pub(crate) fn traducir(pedido: &Value, lectura: &Lectura) -> Result<PedidoRecibido, Malformado> {
    let id = id_de(pedido).ok_or(Malformado {
        id: 0,
        motivo: "no trae número",
    })?;
    let malformado = |motivo| Malformado { id, motivo };
    let creado_en =
        instante(pedido.get("created_at"), &lectura.zona).ok_or(malformado("sin fecha de creación"))?;
    let estado = campo(pedido, "status").ok_or(malformado("sin estado"))?;
    let nombre_cliente = [campo(pedido, "name"), campo(pedido, "surname")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let telefono = campo(pedido, "phone").unwrap_or_default();
    let celular = Telefono::del_pais(
        &telefono,
        FormatoTelefono {
            prefijo: &lectura.prefijo_telefono,
            digitos: lectura.digitos_celular,
        },
    );
    let direccion = [campo(pedido, "dir"), campo(pedido, "colonia")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" - ");
    let transportadora = pedido
        .get("distribution_company")
        .and_then(|d| campo(d, "name"))
        .or_else(|| campo(pedido, "shipping_company"))
        .unwrap_or_default();
    let lineas = pedido
        .get("orderdetails")
        .and_then(Value::as_array)
        .map(|detalles| {
            detalles
                .iter()
                .filter_map(|d| linea(d, lectura.decimales))
                .collect()
        })
        .unwrap_or_default();
    let dinero = es_completo(pedido).then(|| DineroRecibido {
        ganancia: monto_con_signo(pedido.get("dropshipper_amount_to_win"), lectura.decimales),
        comision: pedido
            .get("monetary_data")
            .and_then(|m| monto(m.get("wb_comission_amount"), lectura.decimales)),
    });
    let soluciona = soluciona_novedad(&estado);
    Ok(PedidoRecibido {
        id_externo: id,
        actualizado_en: instante(pedido.get("updated_at"), &lectura.zona),
        estado_desde: estado_desde(pedido, &estado, &lectura.zona),
        creado_en,
        estado,
        nombre_cliente,
        telefono,
        celular,
        departamento: campo(pedido, "state").unwrap_or_default(),
        ciudad: campo(pedido, "city").unwrap_or_default(),
        direccion,
        transportadora,
        guia: campo(pedido, "shipping_guide"),
        total: monto(pedido.get("total_order"), lectura.decimales).unwrap_or(0),
        flete: monto(pedido.get("shipping_amount"), lectura.decimales).unwrap_or(0),
        tienda: pedido.get("shop").and_then(|s| campo(s, "name")),
        notas: campo(pedido, "notes"),
        novedad: campo(pedido, "novedad_servientrega"),
        con_recaudo: con_recaudo(pedido),
        dinero,
        soluciona_novedad: soluciona,
        historial: historial(pedido, &lectura.zona),
        lineas,
    })
}

#[cfg(test)]
mod pruebas {
    use serde_json::json;

    use super::*;

    fn colombia() -> Lectura {
        Lectura {
            zona: TimeZone::get("America/Bogota").unwrap(),
            decimales: 0,
            prefijo_telefono: "57".into(),
            digitos_celular: 10,
        }
    }

    fn ejemplo(nombre: &str) -> Value {
        let ruta = format!(
            "{}/../../../docs/diseno/ejemplos-dropi/{nombre}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(ruta).unwrap()).unwrap()
    }

    fn bogota(texto: &str) -> Timestamp {
        colombia()
            .zona
            .to_timestamp(DateTime::from_str(texto).unwrap())
            .unwrap()
    }

    #[test]
    fn traduce_un_pedido_real_como_el_script() {
        let pagina = ejemplo("basico.json");
        let original = &pagina["objects"][0];
        let p = traducir(original, &colombia()).unwrap();
        assert_eq!(p.id_externo, 98_874_201);
        assert_eq!(p.creado_en, bogota("2026-11-29T23:09:28"));
        assert_eq!(p.creado_en.to_string(), "2026-11-30T04:09:28Z", "Bogotá es UTC-5");
        assert_eq!(p.actualizado_en, Some(bogota("2026-12-01T15:53:09")));
        assert_eq!(p.estado, "PENDIENTE");
        assert_eq!(p.estado_desde, None, "las listas no traen historial");
        assert_eq!(p.nombre_cliente, "DATO-1b38a2 DATO-d5cf9b");
        assert_eq!(p.telefono, "3127822839");
        assert_eq!(p.celular.as_ref().map(Telefono::como_texto), Some("573127822839"));
        assert_eq!(
            (p.departamento.as_str(), p.ciudad.as_str()),
            ("BOLIVAR", "CARTAGENA")
        );
        assert_eq!(p.direccion, "DATO-8cd3c7", "sin colonia, solo la dirección");
        assert_eq!(p.transportadora, "INTERRAPIDISIMO");
        assert_eq!(p.guia, None);
        assert_eq!(
            (p.total, p.flete),
            (109_900, 23_715),
            "el flete 23714.5 se redondea"
        );
        assert_eq!(p.tienda.as_deref(), Some("DATO-8ccb17"));
        assert_eq!(p.notas, None);
        assert_eq!(
            p.lineas,
            [LineaRecibida {
                producto_id_externo: Some(2_240_718),
                nombre: "REGESKR  PIMIENTA DE CAYENA 3000 Mg".into(),
                cantidad: 2,
                costo: Some(22_000),
                costo_del_pedido: false,
            }],
            "de una lista, el precio de hoy del producto"
        );
        assert_eq!(p.con_recaudo, Some(true));
        assert_eq!(p.dinero, None, "las listas no traen lo que gana la tienda");
    }

    #[test]
    fn el_pedido_completo_trae_lo_que_gana_la_tienda_y_el_costo_de_su_dia() {
        let detalle = ejemplo("por_id.json");
        let p = traducir(&detalle["objects"], &colombia()).unwrap();
        assert_eq!(
            p.dinero,
            Some(DineroRecibido {
                ganancia: Some(42_186),
                comision: None,
            }),
            "42185.5 se redondea"
        );
        assert_eq!(p.lineas[0].costo, Some(22_000));
        assert!(
            p.lineas[0].costo_del_pedido,
            "supplier_price es el del día del pedido"
        );
        assert_eq!(p.con_recaudo, Some(true));
        // La estimada (total − costo × cantidad − flete) da lo mismo que la exacta cuando no hay comisión.
        let costo: i64 = p
            .lineas
            .iter()
            .map(|l| l.costo.unwrap() * i64::from(l.cantidad))
            .sum();
        assert_eq!(
            p.total - costo - p.flete,
            42_185,
            "con el flete ya redondeado: 23714.5 → 23715"
        );

        // Una ganancia negativa se conserva; una comisión, no.
        let raro = json!({
            "id": 8, "created_at": "2026-12-03T08:00:00", "status": "ENTREGADO", "history": [],
            "rate_type": "SIN RECAUDO", "dropshipper_amount_to_win": "-1500.4",
            "monetary_data": {"wb_comission_amount": 1200},
            "orderdetails": [{"product": {"id": 9, "name": "Crema", "sale_price": 9000}, "quantity": 1}]
        });
        let p = traducir(&raro, &colombia()).unwrap();
        assert_eq!(
            p.dinero,
            Some(DineroRecibido {
                ganancia: Some(-1_500),
                comision: Some(1_200),
            })
        );
        assert_eq!(p.con_recaudo, Some(false));
        assert_eq!(
            (p.lineas[0].costo, p.lineas[0].costo_del_pedido),
            (Some(9_000), false),
            "sin supplier_price, el precio de hoy"
        );
    }

    #[test]
    fn el_historial_del_pedido_completo_trae_cada_novedad_y_su_solucion() {
        let detalle = ejemplo("por_id.json");
        let p = traducir(&detalle["objects"], &colombia()).unwrap();
        let historial = p.historial.expect("el pedido completo trae su historial");
        assert_eq!(
            historial
                .iter()
                .map(|e| (e.estado.as_str(), e.en, e.novedad.is_some()))
                .collect::<Vec<_>>(),
            [
                ("PENDIENTE CONFIRMACION", bogota("2026-11-29T23:09:28"), false),
                ("PENDIENTE", bogota("2026-12-01T15:53:09"), false),
            ]
        );
        assert!(!p.soluciona_novedad);

        let con_novedad = json!({
            "id": 8, "created_at": "2026-12-03T08:00:00", "status": "Novedad Solucionada",
            "novedad_servientrega": "No hay quien reciba",
            "history": [
                {"status": "NOVEDAD", "created_at": "2026-12-05T10:00:00", "novedad_servientrega": " No hay quien reciba "},
                {"status": "NOVEDAD SOLUCIONADA", "created_at": "2026-12-05T16:30:00", "novedad_servientrega": null},
                {"status": "EN REPARTO"},
                {"created_at": "2026-12-06T08:00:00"}
            ]
        });
        let p = traducir(&con_novedad, &colombia()).unwrap();
        assert!(p.soluciona_novedad, "con otras mayúsculas también");
        assert_eq!(
            p.historial.unwrap(),
            [
                EntradaDeHistorial {
                    estado: "NOVEDAD".into(),
                    en: bogota("2026-12-05T10:00:00"),
                    novedad: Some("No hay quien reciba".into()),
                    soluciona_novedad: false,
                },
                EntradaDeHistorial {
                    estado: "NOVEDAD SOLUCIONADA".into(),
                    en: bogota("2026-12-05T16:30:00"),
                    novedad: None,
                    soluciona_novedad: true,
                },
            ],
            "las entradas sin estado o sin hora se ignoran"
        );
        let de_lista = json!({"id": 9, "created_at": "2026-12-03T08:00:00", "status": "NOVEDAD"});
        assert_eq!(traducir(&de_lista, &colombia()).unwrap().historial, None);
    }

    #[test]
    fn del_detalle_sale_desde_cuando_tiene_su_estado() {
        let detalle = ejemplo("por_id.json");
        let p = traducir(&detalle["objects"], &colombia()).unwrap();
        assert_eq!(p.estado, "PENDIENTE");
        assert_eq!(p.estado_desde, Some(bogota("2026-12-01T15:53:09")));
        assert_eq!(p.actualizado_en, None, "el detalle no trae updated_at");
    }

    #[test]
    fn la_novedad_de_la_transportadora_llega_con_el_pedido() {
        let pagina = ejemplo("cambios_00.json");
        let en_novedad = pagina["objects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["id"] == 96_366_795)
            .unwrap();
        let p = traducir(en_novedad, &colombia()).unwrap();
        assert_eq!(p.estado, "NOVEDAD");
        assert_eq!(p.novedad.as_deref(), Some("DIRECCIÓN ERRADA"));
        let sin_novedad = traducir(&ejemplo("basico.json")["objects"][0], &colombia()).unwrap();
        assert_eq!(sin_novedad.novedad, None);
    }

    #[test]
    fn todas_las_paginas_de_ejemplo_se_traducen() {
        for nombre in ["pagina_100.json", "cambios_00.json"] {
            let pagina = ejemplo(nombre);
            let pedidos = pagina["objects"].as_array().unwrap();
            assert_eq!(pedidos.len(), 100);
            for original in pedidos {
                let p = traducir(original, &colombia()).unwrap();
                assert!(!p.lineas.is_empty(), "{nombre}: {}", p.id_externo);
                assert!(!p.transportadora.is_empty());
                assert!(p.creado_en < Timestamp::from_str("2026-12-02T00:00:00Z").unwrap());
            }
        }
    }

    #[test]
    fn acepta_campos_raros_y_rechaza_lo_que_no_se_puede_registrar() {
        let raro = json!({
            "id": "77", "created_at": "2026-12-03T08:00:00", "status": " ENTREGADO ",
            "name": "  Ana ", "surname": null, "phone": 3001234567_i64,
            "dir": "Calle 1", "colonia": "Centro", "shipping_company": "ENVIA",
            "distribution_company": null, "shipping_guide": 123456,
            "total_order": "99000.4", "shipping_amount": -5,
            "orderdetails": [
                {"product_id": null, "product": {"id": 9, "name": "Crema"}, "quantity": 3},
                {"product": {"name": "Sin cantidad"}},
                {"product": null, "quantity": 1}
            ]
        });
        let p = traducir(&raro, &colombia()).unwrap();
        assert_eq!(p.id_externo, 77);
        assert_eq!(p.estado, "ENTREGADO");
        assert_eq!(p.nombre_cliente, "Ana");
        assert_eq!(p.celular.as_ref().map(Telefono::como_texto), Some("573001234567"));
        assert_eq!(p.direccion, "Calle 1 - Centro");
        assert_eq!(p.transportadora, "ENVIA");
        assert_eq!(p.guia.as_deref(), Some("123456"));
        assert_eq!((p.total, p.flete), (99_000, 0));
        assert_eq!(p.creado_en, bogota("2026-12-03T08:00:00"));
        assert_eq!(
            p.lineas,
            [
                LineaRecibida {
                    producto_id_externo: Some(9),
                    nombre: "Crema".into(),
                    cantidad: 3,
                    costo: None,
                    costo_del_pedido: false,
                },
                LineaRecibida {
                    producto_id_externo: None,
                    nombre: "Sin cantidad".into(),
                    cantidad: 1,
                    costo: None,
                    costo_del_pedido: false,
                },
            ]
        );

        let sin_fecha = json!({"id": 5, "status": "PENDIENTE"});
        assert_eq!(
            traducir(&sin_fecha, &colombia()),
            Err(Malformado {
                id: 5,
                motivo: "sin fecha de creación"
            })
        );
        let sin_estado = json!({"id": 5, "created_at": "2026-12-03T08:00:00"});
        assert_eq!(
            traducir(&sin_estado, &colombia()).unwrap_err().motivo,
            "sin estado"
        );
        assert_eq!(id_de(&json!({"id": 0})), None);
        assert_eq!(id_de(&json!({"id": "x"})), None);
        assert_eq!(
            traducir(
                &json!({"id": 5, "created_at": "2026-12-03T08:00:00", "status": "X", "phone": "12"}),
                &colombia()
            )
            .unwrap()
            .celular,
            None,
            "un celular que no es de Colombia no reconoce cliente"
        );
    }
}
