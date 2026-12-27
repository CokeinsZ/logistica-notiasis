//! PED-11 · Los archivos de la exportación de pedidos: CSV (con BOM y `;`, como el «Descargar Excel» del sistema
//! anterior, que Excel abre bien en español) y XLSX.
//!
//! Ninguna celda se vuelve fórmula: en el CSV, el texto que empieza por `=`, `+`, `-`, `@`, tabulador o retorno
//! lleva un apóstrofo delante (recomendación de OWASP contra la inyección de fórmulas); en el XLSX todo el texto va
//! como texto, que Excel nunca evalúa (`plataforma::libro`).

use plataforma::libro::{self, ErrorLibro};

/// Una celda: texto o un número ya escrito (`59900`, `123.45`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Celda {
    Texto(String),
    Numero(String),
}

impl Celda {
    pub(crate) fn texto(t: impl Into<String>) -> Self {
        Self::Texto(t.into())
    }
}

/// Un monto en la unidad menor, como lo lee una persona: `59900` (COP) o `123.45` (GTQ).
pub(crate) fn monto(valor: i64, moneda: &str) -> String {
    let d = nucleo::moneda::decimales(moneda);
    if d == 0 {
        return valor.to_string();
    }
    let escala = 10_i64.pow(d);
    let signo = if valor < 0 { "-" } else { "" };
    let v = valor.unsigned_abs();
    let escala = escala.unsigned_abs();
    format!("{signo}{}.{:0ancho$}", v / escala, v % escala, ancho = d as usize)
}

/// El texto con un apóstrofo delante si una hoja de cálculo lo tomaría por fórmula.
pub(crate) fn sin_formula(texto: &str) -> String {
    match texto.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{texto}"),
        _ => texto.to_owned(),
    }
}

/// CSV con BOM (para que Excel reconozca las tildes), `;` entre columnas, todo entre comillas y `\r\n` al final de
/// cada línea.
pub(crate) fn csv(encabezados: &[&str], filas: &[Vec<Celda>]) -> Vec<u8> {
    let comillas = |t: &str| format!("\"{}\"", t.replace('"', "\"\""));
    let mut salida = String::from('\u{feff}');
    salida.push_str(
        &encabezados
            .iter()
            .map(|e| comillas(e))
            .collect::<Vec<_>>()
            .join(";"),
    );
    salida.push_str("\r\n");
    for fila in filas {
        let celdas: Vec<String> = fila
            .iter()
            .map(|c| match c {
                Celda::Texto(t) => comillas(&sin_formula(t)),
                Celda::Numero(n) => comillas(n),
            })
            .collect();
        salida.push_str(&celdas.join(";"));
        salida.push_str("\r\n");
    }
    salida.into_bytes()
}

/// Un libro de Excel con una hoja (`plataforma::libro`): los encabezados en negrita y fijos, y los números como números.
pub(crate) fn xlsx(
    nombre_hoja: &str,
    encabezados: &[&str],
    filas: &[Vec<Celda>],
) -> Result<Vec<u8>, ErrorLibro> {
    let filas = filas
        .iter()
        .map(|fila| {
            fila.iter()
                .map(|c| match c {
                    Celda::Texto(t) => libro::Celda::Texto(t.clone()),
                    Celda::Numero(n) => n
                        .parse::<i64>()
                        .map(libro::Celda::Entero)
                        .or_else(|_| n.parse::<f64>().map(libro::Celda::Decimal))
                        .unwrap_or_else(|_| libro::Celda::Texto(n.clone())),
                })
                .collect()
        })
        .collect();
    libro::xlsx(&[libro::Hoja {
        nombre: nombre_hoja,
        encabezados: encabezados.to_vec(),
        filas,
    }])
}

#[cfg(test)]
mod pruebas {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn el_csv_lleva_bom_punto_y_coma_y_ninguna_formula() {
        let filas = vec![
            vec![
                Celda::texto("=HYPERLINK(\"x\")"),
                Celda::texto("+573001234567"),
                Celda::Numero("59900".into()),
            ],
            vec![
                Celda::texto("Calle 10 # 5-20; \"centro\""),
                Celda::texto(""),
                Celda::Numero("0".into()),
            ],
        ];
        let csv = String::from_utf8(csv(&["Pedido", "Teléfono", "Valor"], &filas)).unwrap();
        let lineas: Vec<&str> = csv.split("\r\n").collect();
        assert_eq!(lineas[0], "\u{feff}\"Pedido\";\"Teléfono\";\"Valor\"");
        assert_eq!(
            lineas[1],
            "\"'=HYPERLINK(\"\"x\"\")\";\"'+573001234567\";\"59900\""
        );
        assert_eq!(lineas[2], "\"Calle 10 # 5-20; \"\"centro\"\"\";\"\";\"0\"");
        assert_eq!(lineas[3], "");
        for peligroso in ["-1", "@SUM(A1)", "\tx", "\rx"] {
            assert!(sin_formula(peligroso).starts_with('\''));
        }
        assert_eq!(sin_formula("María"), "María");
    }

    #[test]
    fn los_montos_se_escriben_en_la_unidad_mayor() {
        assert_eq!(monto(59_900, "COP"), "59900");
        assert_eq!(monto(12_345, "GTQ"), "123.45");
        assert_eq!(monto(5, "USD"), "0.05");
        assert_eq!(monto(0, "PEN"), "0.00");
    }

    #[test]
    fn el_xlsx_lleva_el_texto_como_texto_y_los_numeros_como_numeros() {
        let filas = vec![vec![
            Celda::texto("=1+1"),
            Celda::texto("Ana & <Luis>"),
            Celda::Numero("59900".into()),
            Celda::Numero("123.45".into()),
            Celda::texto(""),
        ]];
        let archivo = xlsx(
            "Pedidos",
            &["Pedido", "Cliente", "Valor", "En quetzales", "Notas"],
            &filas,
        )
        .unwrap();
        assert_eq!(&archivo[..4], b"PK\x03\x04");
        let libro = plataforma::libro::leer(archivo);
        assert_eq!(libro[0].0, "Pedidos");
        assert_eq!(
            libro[0].1,
            [
                vec!["Pedido", "Cliente", "Valor", "En quetzales", "Notas"],
                vec!["=1+1", "Ana & <Luis>", "#59900", "#123.45", ""],
            ]
        );
    }
}
