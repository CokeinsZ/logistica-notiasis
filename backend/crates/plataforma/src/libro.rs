//! Los libros de Excel (XLSX) que se descargan (PED-11, ENV-11, LOG-09): una o varias hojas con los encabezados en
//! negrita, fijos al desplazarse y con filtros, y las columnas al ancho de lo que traen. Todo el texto va como texto,
//! que Excel nunca evalúa (sin inyección de fórmulas).

use rust_xlsxwriter::{ColNum, Format, RowNum, Workbook};

/// Una celda: texto, un número entero o uno con decimales.
#[derive(Debug, Clone, PartialEq)]
pub enum Celda {
    Texto(String),
    Entero(i64),
    Decimal(f64),
    /// Sin dato.
    Vacia,
}

impl Celda {
    pub fn texto(t: impl Into<String>) -> Self {
        Self::Texto(t.into())
    }
}

/// Una hoja del libro: su nombre, los encabezados y una fila por registro.
#[derive(Debug, Clone, PartialEq)]
pub struct Hoja<'a> {
    pub nombre: &'a str,
    pub encabezados: Vec<&'a str>,
    pub filas: Vec<Vec<Celda>>,
}

/// No se pudo armar el libro (un nombre de hoja que Excel no acepta, por ejemplo).
#[derive(Debug, thiserror::Error)]
#[error("No se pudo armar el libro de Excel: {0}")]
pub struct ErrorLibro(#[from] rust_xlsxwriter::XlsxError);

/// Excel no guarda más caracteres en una celda.
const MAXIMO_POR_CELDA: usize = 32_767;

/// El ancho máximo de una columna, en píxeles: lo más largo (las notas) se ve completo en la celda.
const ANCHO_MAXIMO: u32 = 360;

fn recortado(texto: &str) -> &str {
    match texto.char_indices().nth(MAXIMO_POR_CELDA) {
        Some((fin, _)) => &texto[..fin],
        None => texto,
    }
}

/// El libro con estas hojas, en este orden.
pub fn xlsx(hojas: &[Hoja<'_>]) -> Result<Vec<u8>, ErrorLibro> {
    let mut libro = Workbook::new();
    let negrita = Format::new().set_bold();
    let columna = |i: usize| ColNum::try_from(i).unwrap_or(ColNum::MAX);
    let fila = |i: usize| RowNum::try_from(i).unwrap_or(RowNum::MAX);
    for hoja in hojas {
        let h = libro.add_worksheet();
        h.set_name(hoja.nombre)?;
        for (i, encabezado) in hoja.encabezados.iter().enumerate() {
            h.write_string_with_format(0, columna(i), *encabezado, &negrita)?;
        }
        for (n, celdas) in hoja.filas.iter().enumerate() {
            for (i, celda) in celdas.iter().enumerate() {
                let (f, c) = (fila(n + 1), columna(i));
                match celda {
                    Celda::Texto(t) if t.is_empty() => {}
                    Celda::Texto(t) => {
                        h.write_string(f, c, recortado(t))?;
                    }
                    // Los montos y conteos caben de sobra en un f64 (hasta 2^53).
                    #[allow(clippy::cast_precision_loss)]
                    Celda::Entero(v) => {
                        h.write_number(f, c, *v as f64)?;
                    }
                    Celda::Decimal(v) => {
                        h.write_number(f, c, *v)?;
                    }
                    Celda::Vacia => {}
                }
            }
        }
        h.set_freeze_panes(1, 0)?;
        if let Some(ultima) = hoja.encabezados.len().checked_sub(1) {
            h.autofilter(0, 0, fila(hoja.filas.len()), columna(ultima))?;
        }
        h.set_autofit_max_width(ANCHO_MAXIMO);
        h.autofit();
    }
    Ok(libro.save_to_buffer()?)
}

/// Para las pruebas: cada hoja del libro, por su nombre y en su orden, con sus filas como texto (el encabezado primero;
/// un número como `#59900`).
#[cfg(any(test, feature = "pruebas"))]
#[allow(clippy::unwrap_used, clippy::missing_panics_doc)]
pub fn leer(bytes: Vec<u8>) -> Vec<(String, Vec<Vec<String>>)> {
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
                            Data::Float(n) => format!("#{n}"),
                            otro => format!("{otro:?}"),
                        })
                        .collect()
                })
                .collect();
            (nombre, filas)
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_libro_con_dos_hojas_numeros_y_el_texto_como_texto() {
        let hojas = [
            Hoja {
                nombre: "Transportadoras",
                encabezados: vec!["Ciudad", "Nota"],
                filas: vec![vec![
                    Celda::texto("Medellín"),
                    Celda::texto("=HYPERLINK(\"x\") & <b>"),
                ]],
            },
            Hoja {
                nombre: "Oficinas",
                encabezados: vec!["Dirección", "Usos", "Efectividad"],
                filas: vec![
                    vec![
                        Celda::texto("Calle 10 # 5-20"),
                        Celda::Entero(12),
                        Celda::Decimal(81.5),
                    ],
                    vec![Celda::texto(""), Celda::Entero(0), Celda::Vacia],
                ],
            },
        ];
        let libro = leer(xlsx(&hojas).unwrap());
        let texto = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            libro,
            [
                (
                    "Transportadoras".to_owned(),
                    vec![
                        texto(&["Ciudad", "Nota"]),
                        texto(&["Medellín", "=HYPERLINK(\"x\") & <b>"])
                    ]
                ),
                (
                    "Oficinas".to_owned(),
                    vec![
                        texto(&["Dirección", "Usos", "Efectividad"]),
                        texto(&["Calle 10 # 5-20", "#12", "#81.5"]),
                        texto(&["", "#0", ""]),
                    ]
                ),
            ]
        );
    }

    #[test]
    fn un_nombre_de_hoja_que_excel_no_acepta_es_un_error() {
        let hojas = [Hoja {
            nombre: "a/b",
            encabezados: vec!["x"],
            filas: Vec::new(),
        }];
        assert!(xlsx(&hojas).is_err());
    }
}
