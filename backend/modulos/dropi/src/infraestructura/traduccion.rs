//! Traducción de los pedidos de Dropi a [`PedidoRecibido`] (capa anticorrupción): lo que significa cada campo
//! de Dropi queda aquí y en ningún otro lugar. Replica lo que hacía el script (`legado/`):
//!
//! - dirección: `dir` y `colonia`, unidas con « - »;
//! - transportadora: `distribution_company.name` o, si no viene, `shipping_company`;
//! - cliente: `name` y `surname`; tienda: `shop.name`; guía: `shipping_guide`;
//! - líneas: `orderdetails`, con `product_id` (o `product.id`), `product.name` y `quantity`;
//! - novedad (GES-18): `novedad_servientrega`, el texto de la última que reportó la transportadora (de cualquier
//!   transportadora, a pesar del nombre). Dropi la deja después de solucionada.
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
use pedidos::api::{LineaRecibida, PedidoRecibido};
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

/// Un monto en la unidad menor de la moneda: `23714.5` con 0 decimales es `23715`.
fn monto(valor: Option<&Value>, decimales: u8) -> Option<i64> {
    let numero = match valor? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    let escalado = (numero * 10_f64.powi(i32::from(decimales))).round();
    // Fuera de rango o no finito: no es un monto.
    (escalado.is_finite() && escalado.abs() < 1e15).then(|| (escalado as i64).max(0))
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

fn linea(detalle: &Value) -> Option<LineaRecibida> {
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
    Some(LineaRecibida {
        producto_id_externo: id,
        nombre,
        cantidad,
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
        .map(|detalles| detalles.iter().filter_map(linea).collect())
        .unwrap_or_default();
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
            }]
        );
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
                    cantidad: 3
                },
                LineaRecibida {
                    producto_id_externo: None,
                    nombre: "Sin cantidad".into(),
                    cantidad: 1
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
