//! PED-11 · Los archivos de la exportación de pedidos: CSV (con BOM y `;`, como el «Descargar Excel» del sistema
//! anterior, que Excel abre bien en español) y XLSX.
//!
//! Ninguna celda se vuelve fórmula: en el CSV, el texto que empieza por `=`, `+`, `-`, `@`, tabulador o retorno
//! lleva un apóstrofo delante (recomendación de OWASP contra la inyección de fórmulas); en el XLSX todo el texto va
//! como texto (`inlineStr`), que Excel nunca evalúa.

use std::io::Write;

use flate2::Compression;
use flate2::Crc;
use flate2::write::DeflateEncoder;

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

/// Cuántos decimales tiene una moneda: el peso colombiano, el chileno y el guaraní no tienen (como en Dropi); las
/// demás, dos.
pub(crate) fn decimales(moneda: &str) -> u32 {
    match moneda {
        "COP" | "CLP" | "PYG" => 0,
        _ => 2,
    }
}

/// Un monto en la unidad menor, como lo lee una persona: `59900` (COP) o `123.45` (GTQ).
pub(crate) fn monto(valor: i64, moneda: &str) -> String {
    let d = decimales(moneda);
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

/// Texto válido en XML 1.0: sin los caracteres de control que no admite y con `&`, `<`, `>` y `"` escapados.
fn xml(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\t' | '\n' | '\r' => s.push(c),
            c if u32::from(c) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => s.push(c),
        }
    }
    s
}

/// La letra de una columna: 0 → A, 25 → Z, 26 → AA.
fn columna(mut i: usize) -> String {
    let mut letras = Vec::new();
    loop {
        letras.push(char::from(b'A' + u8::try_from(i % 26).unwrap_or(0)));
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    letras.iter().rev().collect()
}

fn hoja(encabezados: &[&str], filas: &[Vec<Celda>]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" \
         state=\"frozen\"/></sheetView></sheetViews><sheetData>",
    );
    let texto = |s: &mut String, referencia: &str, t: &str, estilo: &str| {
        s.push_str(&format!(
            "<c r=\"{referencia}\" t=\"inlineStr\"{estilo}><is><t xml:space=\"preserve\">{}</t></is></c>",
            xml(t)
        ));
    };
    s.push_str("<row r=\"1\">");
    for (i, e) in encabezados.iter().enumerate() {
        texto(&mut s, &format!("{}1", columna(i)), e, " s=\"1\"");
    }
    s.push_str("</row>");
    for (n, fila) in filas.iter().enumerate() {
        let r = n + 2;
        s.push_str(&format!("<row r=\"{r}\">"));
        for (i, celda) in fila.iter().enumerate() {
            let referencia = format!("{}{r}", columna(i));
            match celda {
                Celda::Texto(t) if t.is_empty() => {}
                Celda::Texto(t) => texto(&mut s, &referencia, t, ""),
                Celda::Numero(v) => s.push_str(&format!("<c r=\"{referencia}\"><v>{}</v></c>", xml(v))),
            }
        }
        s.push_str("</row>");
    }
    s.push_str("</sheetData></worksheet>");
    s
}

const TIPOS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
</Types>";

const RELACIONES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>";

const RELACIONES_DEL_LIBRO: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
</Relationships>";

/// Dos estilos: el normal y el de los encabezados (en negrita).
const ESTILOS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
<fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
<borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
<cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
<xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs>\
<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>\
</styleSheet>";

fn libro(nombre_hoja: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <sheets><sheet name=\"{}\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
        xml(nombre_hoja)
    )
}

/// Un ZIP con sus archivos comprimidos (DEFLATE): lo mínimo que piden las hojas de cálculo.
fn zip(archivos: &[(&str, Vec<u8>)]) -> Vec<u8> {
    // 1980-01-01 00:00 en el formato de MS-DOS: la fecha no importa y así el archivo no cambia con la hora.
    const HORA: u16 = 0;
    const FECHA: u16 = (1 << 5) | 1;
    let mut salida: Vec<u8> = Vec::new();
    let mut directorio: Vec<u8> = Vec::new();
    let u16le = |v: &mut Vec<u8>, n: u16| v.extend_from_slice(&n.to_le_bytes());
    let u32le = |v: &mut Vec<u8>, n: u32| v.extend_from_slice(&n.to_le_bytes());
    let largo = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    for (nombre, contenido) in archivos {
        let mut crc = Crc::new();
        crc.update(contenido);
        let mut compresor = DeflateEncoder::new(Vec::new(), Compression::default());
        // Escribir en memoria no falla.
        let comprimido = compresor
            .write_all(contenido)
            .and_then(|()| compresor.finish())
            .unwrap_or_default();
        let desplazamiento = largo(salida.len());
        let nombre_largo = u16::try_from(nombre.len()).unwrap_or(u16::MAX);
        // Encabezado local.
        u32le(&mut salida, 0x0403_4b50);
        for n in [20, 0, 8, HORA, FECHA] {
            u16le(&mut salida, n);
        }
        u32le(&mut salida, crc.sum());
        u32le(&mut salida, largo(comprimido.len()));
        u32le(&mut salida, largo(contenido.len()));
        u16le(&mut salida, nombre_largo);
        u16le(&mut salida, 0);
        salida.extend_from_slice(nombre.as_bytes());
        salida.extend_from_slice(&comprimido);
        // Su entrada en el directorio central.
        u32le(&mut directorio, 0x0201_4b50);
        for n in [20, 20, 0, 8, HORA, FECHA] {
            u16le(&mut directorio, n);
        }
        u32le(&mut directorio, crc.sum());
        u32le(&mut directorio, largo(comprimido.len()));
        u32le(&mut directorio, largo(contenido.len()));
        u16le(&mut directorio, nombre_largo);
        for n in [0, 0, 0, 0] {
            u16le(&mut directorio, n);
        }
        u32le(&mut directorio, 0);
        u32le(&mut directorio, desplazamiento);
        directorio.extend_from_slice(nombre.as_bytes());
    }
    let inicio_directorio = largo(salida.len());
    let entradas = u16::try_from(archivos.len()).unwrap_or(u16::MAX);
    salida.extend_from_slice(&directorio);
    // Fin del directorio central.
    u32le(&mut salida, 0x0605_4b50);
    for n in [0, 0, entradas, entradas] {
        u16le(&mut salida, n);
    }
    u32le(&mut salida, largo(directorio.len()));
    u32le(&mut salida, inicio_directorio);
    u16le(&mut salida, 0);
    salida
}

/// Un libro de Excel con una hoja: los encabezados en negrita (fijos al desplazarse) y una fila por registro.
pub(crate) fn xlsx(nombre_hoja: &str, encabezados: &[&str], filas: &[Vec<Celda>]) -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", TIPOS.as_bytes().to_vec()),
        ("_rels/.rels", RELACIONES.as_bytes().to_vec()),
        ("xl/workbook.xml", libro(nombre_hoja).into_bytes()),
        (
            "xl/_rels/workbook.xml.rels",
            RELACIONES_DEL_LIBRO.as_bytes().to_vec(),
        ),
        ("xl/styles.xml", ESTILOS.as_bytes().to_vec()),
        ("xl/worksheets/sheet1.xml", hoja(encabezados, filas).into_bytes()),
    ])
}

#[cfg(test)]
mod pruebas {
    #![allow(clippy::unwrap_used)]

    use std::io::Read;

    use flate2::read::DeflateDecoder;

    use super::*;

    fn le16(b: &[u8], i: usize) -> usize {
        usize::from(u16::from_le_bytes([b[i], b[i + 1]]))
    }

    fn le32(b: &[u8], i: usize) -> usize {
        usize::try_from(u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])).unwrap()
    }

    /// Lee los archivos de un ZIP por su directorio central (como lo hace una hoja de cálculo).
    fn leer_zip(b: &[u8]) -> Vec<(String, String)> {
        let fin = b.len() - 22;
        assert_eq!(le32(b, fin), 0x0605_4b50);
        let entradas = le16(b, fin + 10);
        let mut p = le32(b, fin + 16);
        let mut archivos = Vec::new();
        for _ in 0..entradas {
            assert_eq!(le32(b, p), 0x0201_4b50);
            let crc = le32(b, p + 16);
            let (comprimido, original) = (le32(b, p + 20), le32(b, p + 24));
            let nombre_largo = le16(b, p + 28);
            let local = le32(b, p + 42);
            let nombre = String::from_utf8(b[p + 46..p + 46 + nombre_largo].to_vec()).unwrap();
            let datos = local + 30 + le16(b, local + 26) + le16(b, local + 28);
            let mut contenido = String::new();
            DeflateDecoder::new(&b[datos..datos + comprimido])
                .read_to_string(&mut contenido)
                .unwrap();
            assert_eq!(contenido.len(), original);
            let mut suma = Crc::new();
            suma.update(contenido.as_bytes());
            assert_eq!(usize::try_from(suma.sum()).unwrap(), crc);
            archivos.push((nombre, contenido));
            p += 46 + nombre_largo;
        }
        archivos
    }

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
    fn las_columnas_tienen_su_letra() {
        assert_eq!(columna(0), "A");
        assert_eq!(columna(13), "N");
        assert_eq!(columna(25), "Z");
        assert_eq!(columna(26), "AA");
        assert_eq!(columna(27), "AB");
    }

    #[test]
    fn el_xlsx_es_un_zip_valido_con_el_texto_como_texto() {
        let filas = vec![vec![
            Celda::texto("=1+1"),
            Celda::texto("Ana & <Luis>\u{1}"),
            Celda::Numero("59900".into()),
            Celda::texto(""),
        ]];
        let archivo = xlsx("Pedidos", &["Pedido", "Cliente", "Valor", "Notas"], &filas);
        assert_eq!(&archivo[..4], b"PK\x03\x04");
        let archivos = leer_zip(&archivo);
        let nombres: Vec<&str> = archivos.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            nombres,
            [
                "[Content_Types].xml",
                "_rels/.rels",
                "xl/workbook.xml",
                "xl/_rels/workbook.xml.rels",
                "xl/styles.xml",
                "xl/worksheets/sheet1.xml"
            ]
        );
        let hoja = &archivos[5].1;
        assert!(
            hoja.contains("<c r=\"A1\" t=\"inlineStr\" s=\"1\"><is><t xml:space=\"preserve\">Pedido</t>")
        );
        // La fórmula queda como texto: nunca como <f>.
        assert!(hoja.contains("<c r=\"A2\" t=\"inlineStr\"><is><t xml:space=\"preserve\">=1+1</t></is></c>"));
        assert!(!hoja.contains("<f>"));
        assert!(hoja.contains("Ana &amp; &lt;Luis&gt;</t>"));
        assert!(hoja.contains("<c r=\"C2\"><v>59900</v></c>"));
        assert!(!hoja.contains("D2"));
        assert!(archivos[2].1.contains("<sheet name=\"Pedidos\""));
    }
}
