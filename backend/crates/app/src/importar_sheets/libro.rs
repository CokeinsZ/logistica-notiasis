//! La copia `.xlsx` del Google Sheets: cada pestaña como filas de texto, como las leía el Apps Script
//! (`String(celda)`). El Apps Script escribía casi todo con formato de texto; si alguna celda quedó como fecha,
//! número u hora, aquí vuelve a ser el texto que habría escrito él (`2026-11-02`, `08:15`, `12345`).

use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

use calamine::{Data, Reader, Xlsx, open_workbook, open_workbook_from_rs};

/// Las columnas de cada pestaña (`ENC` en `legado/google-sheets.txt`). Si los encabezados no empiezan así, el
/// archivo no es una copia del Sheets y no se importa nada.
pub(crate) const COLUMNAS: [(&str, &[&str]); 10] = [
    (
        "Usuarios",
        &[
            "Usuario o correo",
            "Nombre",
            "Rol",
            "Estado",
            "Clave (cifrada)",
            "Sal",
            "Creado",
            "Último ingreso",
            "Permisos",
        ],
    ),
    ("Estados", &["Estado de Dropi", "Grupo", "Grupo sugerido"]),
    (
        "Gestiones",
        &[
            "ID",
            "Fecha",
            "Hora",
            "Pedido",
            "Persona",
            "Resultado",
            "Fecha programada",
            "Anticipo",
            "Nota",
            "Anulada",
        ],
    ),
    (
        "Bitácora",
        &[
            "ID",
            "Fecha",
            "Hora",
            "Pedido",
            "Persona",
            "Etiquetas",
            "Nota",
            "Estado en Dropi",
        ],
    ),
    (
        "Cambios",
        &[
            "Fecha",
            "Hora",
            "Pedido",
            "Resultado",
            "Estado nuevo",
            "Persona",
            "Creado",
            "Registrado",
        ],
    ),
    (
        "Cortes",
        &[
            "Fecha",
            "Hora programada",
            "Hora real",
            "Tipo",
            "Persona",
            "Pendientes",
        ],
    ),
    ("Pedidos Dropi", &["ID", "Creado", "Actualizado", "Estado Dropi"]),
    (
        "Productos",
        &[
            "Nombre exacto en Dropi",
            "IDs de Dropi (separados por coma)",
            "Precio x1",
            "Precio x2",
            "Precio x3",
            "Especificaciones",
            "Proveedor",
            "ID proveedor",
        ],
    ),
    ("Transportadoras", &["Ciudad", "Transportadora", "Nota"]),
    (
        "Oficinas",
        &["Departamento", "Ciudad", "Dirección", "Transportadora", "Nota"],
    ),
];

#[derive(Debug, Default)]
pub struct Libro {
    /// Las filas de cada pestaña conocida, sin el encabezado.
    hojas: HashMap<String, Vec<Vec<String>>>,
}

impl Libro {
    pub fn abrir(ruta: &Path) -> Result<Self, String> {
        let mut libro: Xlsx<_> =
            open_workbook(ruta).map_err(|e| format!("No se pudo abrir {}: {e}", ruta.display()))?;
        Self::leer(&mut libro)
    }

    pub fn desde_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let mut libro: Xlsx<_> =
            open_workbook_from_rs(Cursor::new(bytes)).map_err(|e| format!("No es un .xlsx válido: {e}"))?;
        Self::leer(&mut libro)
    }

    fn leer<R: std::io::Read + std::io::Seek>(libro: &mut Xlsx<R>) -> Result<Self, String> {
        let mut hojas = HashMap::new();
        for (nombre, columnas) in COLUMNAS {
            if !libro.sheet_names().iter().any(|n| n == nombre) {
                continue;
            }
            let rango = libro
                .worksheet_range(nombre)
                .map_err(|e| format!("No se pudo leer la pestaña «{nombre}»: {e}"))?;
            // El rango empieza en la primera celda con algo: se completa hasta la columna A.
            let (_, primera_columna) = rango.start().unwrap_or((0, 0));
            let mut filas = rango.rows().map(|fila| {
                let mut textos = vec![String::new(); primera_columna as usize];
                textos.extend(fila.iter().map(texto));
                textos
            });
            let encabezado = filas.next().unwrap_or_default();
            let coincide = columnas
                .iter()
                .enumerate()
                .all(|(i, columna)| encabezado.get(i).is_some_and(|e| e == columna));
            if !coincide {
                return Err(format!(
                    "La pestaña «{nombre}» no tiene las columnas del sistema anterior (se esperaba: {}).",
                    columnas.join(", ")
                ));
            }
            let filas: Vec<Vec<String>> = filas.filter(|f| f.iter().any(|c| !c.is_empty())).collect();
            hojas.insert(nombre.to_owned(), filas);
        }
        if hojas.is_empty() {
            return Err(
                "El archivo no tiene ninguna pestaña del sistema anterior (Usuarios, Gestiones, …).".into(),
            );
        }
        Ok(Self { hojas })
    }

    /// Las filas de una pestaña, sin el encabezado (`None` si el archivo no la trae).
    pub(crate) fn hoja(&self, nombre: &str) -> Option<&[Vec<String>]> {
        self.hojas.get(nombre).map(Vec::as_slice)
    }
}

/// La celda como texto. Las fechas de Excel son días desde el 30/12/1899 y la hora es la parte decimal.
fn texto(celda: &Data) -> String {
    match celda {
        Data::Empty | Data::Error(_) => String::new(),
        Data::String(s) => s.trim().to_owned(),
        Data::Int(n) => n.to_string(),
        Data::Float(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{n:.0}"),
        Data::Float(n) => n.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(d) => fecha_de_excel(d.as_f64()),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.replace('T', " "),
    }
}

fn fecha_de_excel(serie: f64) -> String {
    let dias = serie.floor();
    let minutos = ((serie - dias) * 1440.0).round() as i64;
    let hora = format!("{:02}:{:02}", minutos / 60 % 24, minutos % 60);
    if dias < 1.0 {
        return hora;
    }
    let fecha = jiff::civil::date(1899, 12, 30).checked_add(jiff::Span::new().days(dias as i64));
    match fecha {
        Ok(fecha) if minutos == 0 => fecha.to_string(),
        Ok(fecha) => format!("{fecha} {hora}"),
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_celdas_vuelven_al_texto_que_escribia_el_apps_script() {
        assert_eq!(texto(&Data::String(" 2026-11-02 ".into())), "2026-11-02");
        assert_eq!(texto(&Data::Float(123_456.0)), "123456");
        assert_eq!(texto(&Data::Float(1.5)), "1.5");
        assert_eq!(texto(&Data::Int(7)), "7");
        assert_eq!(texto(&Data::Empty), "");
        // 46328 es el 2 de noviembre de 2026; 0,34375 de día son las 08:15.
        assert_eq!(fecha_de_excel(46_328.0), "2026-11-02");
        assert_eq!(fecha_de_excel(0.343_75), "08:15");
        assert_eq!(fecha_de_excel(46_328.343_75), "2026-11-02 08:15");
        assert_eq!(
            texto(&Data::DateTimeIso("2026-11-02T08:15:00".into())),
            "2026-11-02 08:15:00"
        );
    }
}
