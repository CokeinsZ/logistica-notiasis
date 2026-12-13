//! EMP-19 · Las piezas de la exportación de una empresa (la portabilidad, antes de cerrarla):
//!
//! - [`tabla`] y [`consulta`]: lo de una tabla de la empresa como un CSV igual al «Descargar Excel» de los pedidos
//!   (BOM, `;` entre columnas, comillas y ninguna celda que una hoja de cálculo tome por fórmula). Cada módulo
//!   exporta sus tablas por su API con ellas: ninguno lee las tablas de otro.
//! - [`EscritorZip`]: el ZIP que las junta, escrito por partes (cada archivo sale entero y el directorio al final),
//!   para mandarlo mientras se arma sin tenerlo entero en memoria.

use std::borrow::Cow;
use std::io::Write;

use flate2::Compression;
use flate2::Crc;
use flate2::write::DeflateEncoder;
use futures_util::TryStreamExt;
use nucleo::{ErrorPersistencia, IdEmpresa};
use sqlx::Row;

use crate::base_datos::{UnidadDeTrabajo, a_error_persistencia};

/// Un archivo de la exportación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivoExportado {
    /// Su ruta dentro del ZIP, p. ej. `pedidos/pedidos.csv`.
    pub nombre: String,
    pub contenido: Vec<u8>,
    /// Cuántas filas tiene (sin los encabezados).
    pub filas: u64,
}

/// El texto con un apóstrofo delante si una hoja de cálculo lo tomaría por fórmula (empieza por `=`, `+`, `-`, `@`,
/// tabulador o retorno: la recomendación de OWASP contra la inyección de fórmulas).
pub fn sin_formula(texto: &str) -> Cow<'_, str> {
    match texto.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => Cow::Owned(format!("'{texto}")),
        _ => Cow::Borrowed(texto),
    }
}

/// Un CSV que se escribe fila por fila: BOM (para que Excel reconozca las tildes), `;` entre columnas, cada valor
/// entre comillas y `\r\n` al final de cada línea. Una celda sin valor (`NULL`) va vacía y sin comillas, así se
/// distingue de un texto vacío (`""`).
#[derive(Debug)]
pub struct EscritorCsv {
    salida: Vec<u8>,
    filas: u64,
}

impl EscritorCsv {
    pub fn nuevo<S: AsRef<str>>(encabezados: &[S]) -> Self {
        let mut csv = Self {
            salida: "\u{feff}".as_bytes().to_vec(),
            filas: 0,
        };
        csv.linea(encabezados.iter().map(|e| Some(Cow::Borrowed(e.as_ref()))));
        csv
    }

    fn linea<'a>(&mut self, celdas: impl Iterator<Item = Option<Cow<'a, str>>>) {
        for (i, celda) in celdas.enumerate() {
            if i > 0 {
                self.salida.push(b';');
            }
            if let Some(texto) = celda {
                self.salida.push(b'"');
                self.salida
                    .extend_from_slice(texto.replace('"', "\"\"").as_bytes());
                self.salida.push(b'"');
            }
        }
        self.salida.extend_from_slice(b"\r\n");
    }

    /// Una fila. `texto[i]`: si la columna `i` es texto libre (lleva [`sin_formula`]); los números, fechas y
    /// demás van tal cual.
    pub fn fila(&mut self, celdas: &[Option<String>], texto: &[bool]) {
        self.linea(celdas.iter().enumerate().map(|(i, celda)| {
            celda.as_deref().map(|valor| {
                if texto.get(i).copied().unwrap_or(true) {
                    sin_formula(valor)
                } else {
                    Cow::Borrowed(valor)
                }
            })
        }));
        self.filas += 1;
    }

    pub fn terminar(self, nombre: impl Into<String>) -> ArchivoExportado {
        ArchivoExportado {
            nombre: nombre.into(),
            contenido: self.salida,
            filas: self.filas,
        }
    }
}

/// Un identificador de SQL entre comillas dobles.
fn identificador(nombre: &str) -> String {
    format!("\"{}\"", nombre.replace('"', "\"\""))
}

/// Las categorías de tipos de PostgreSQL (`pg_type.typcategory`) que nunca son texto libre: números, fechas,
/// lógicos, enumeraciones, direcciones de red e intervalos.
const NO_SON_TEXTO: [&str; 6] = ["N", "D", "B", "E", "I", "T"];

/// Escribe el CSV de una consulta cuyas columnas son todas `text`.
async fn escribir(
    c: &mut UnidadDeTrabajo,
    consulta: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
    encabezados: &[String],
    texto: &[bool],
    nombre: &str,
) -> Result<ArchivoExportado, ErrorPersistencia> {
    let mut csv = EscritorCsv::nuevo(encabezados);
    let mut filas = consulta.fetch(c.conexion());
    while let Some(fila) = filas.try_next().await.map_err(a_error_persistencia)? {
        let celdas = (0..encabezados.len())
            .map(|i| fila.try_get::<Option<String>, _>(i))
            .collect::<Result<Vec<_>, _>>()
            .map_err(a_error_persistencia)?;
        csv.fila(&celdas, texto);
    }
    Ok(csv.terminar(nombre))
}

/// Todas las columnas de `tabla` (menos las de `sin`: secretos y rutas internas) de las filas de la empresa, en el
/// orden de la tabla y ordenadas por su llave primaria. Cada valor sale como lo escribe PostgreSQL (`::text`): las
/// fechas con su zona, los montos en la unidad menor de su moneda. `tabla` es un nombre fijo del módulo dueño.
pub async fn tabla(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    nombre: &str,
    tabla: &'static str,
    sin: &[&str],
) -> Result<ArchivoExportado, ErrorPersistencia> {
    let columnas: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT a.attname::text, t.typcategory::text, t.typname::text FROM pg_attribute a JOIN pg_type t ON t.oid = a.atttypid \
         WHERE a.attrelid = $1::regclass AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum",
    )
    .bind(tabla)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let columnas: Vec<(String, String, String)> = columnas
        .into_iter()
        .filter(|(columna, _, _)| !sin.contains(&columna.as_str()))
        .collect();
    let llave: Vec<String> = sqlx::query_scalar(
        "SELECT a.attname::text FROM pg_index i \
         JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = ANY (i.indkey::int2[]) \
         WHERE i.indrelid = $1::regclass AND i.indisprimary \
         ORDER BY array_position(i.indkey::int2[], a.attnum)",
    )
    .bind(tabla)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let orden: Vec<String> = if llave.is_empty() {
        columnas
            .iter()
            .map(|(columna, _, _)| identificador(columna))
            .collect()
    } else {
        llave.iter().map(|columna| identificador(columna)).collect()
    };
    let lista: Vec<String> = columnas
        .iter()
        // Una IP sin la máscara (`inet` como texto sería `192.0.2.10/32`).
        .map(|(columna, _, tipo)| match tipo.as_str() {
            "inet" => format!("host({})", identificador(columna)),
            _ => format!("{}::text", identificador(columna)),
        })
        .collect();
    let sql = format!(
        "SELECT {} FROM {tabla} WHERE empresa_id = $1 ORDER BY {}",
        lista.join(", "),
        orden.join(", ")
    );
    let encabezados: Vec<String> = columnas.iter().map(|(columna, _, _)| columna.clone()).collect();
    let texto: Vec<bool> = columnas
        .iter()
        .map(|(_, categoria, _)| !NO_SON_TEXTO.contains(&categoria.as_str()))
        .collect();
    let consulta = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(empresa.valor());
    escribir(c, consulta, &encabezados, &texto, nombre).await
}

/// Una tabla para [`tablas`]: su nombre en el ZIP, la tabla y las columnas que no salen.
pub type TablaParaExportar = (&'static str, &'static str, &'static [&'static str]);

/// Varias tablas de la empresa con [`tabla`], en orden.
pub async fn tablas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    lista: &[TablaParaExportar],
) -> Result<Vec<ArchivoExportado>, ErrorPersistencia> {
    let mut archivos = Vec::with_capacity(lista.len());
    for (nombre, de, sin) in lista {
        archivos.push(tabla(c, empresa, nombre, de, sin).await?);
    }
    Ok(archivos)
}

/// Lo que devuelve una consulta fija del módulo dueño, con todas sus columnas como `text` (sus nombres son los
/// encabezados). `$1` es la empresa si se da (`None`: los catálogos de la plataforma). Todo se trata como texto
/// libre.
pub async fn consulta(
    c: &mut UnidadDeTrabajo,
    empresa: Option<IdEmpresa>,
    nombre: &str,
    sql: &'static str,
) -> Result<ArchivoExportado, ErrorPersistencia> {
    let consulta = sqlx::query(sql);
    let consulta = match empresa {
        Some(empresa) => consulta.bind(empresa.valor()),
        None => consulta,
    };
    // Los encabezados salen de la descripción de la consulta (sin traer filas).
    let descripcion = sqlx::Executor::describe(c.conexion(), sqlx::SqlSafeStr::into_sql_str(sql))
        .await
        .map_err(a_error_persistencia)?;
    let encabezados: Vec<String> = descripcion
        .columns()
        .iter()
        .map(|columna| sqlx::Column::name(columna).to_owned())
        .collect();
    let texto = vec![true; encabezados.len()];
    escribir(c, consulta, &encabezados, &texto, nombre).await
}

/// El ZIP no admite más (sin ZIP64).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("La exportación no cabe en un ZIP: más de 65.535 archivos o más de 4 GiB.")]
pub struct ZipDemasiadoGrande;

/// Un ZIP escrito por partes: [`EscritorZip::archivo`] devuelve los bytes de cada archivo (su encabezado y su
/// contenido, comprimido con DEFLATE o guardado tal cual) y [`EscritorZip::terminar`], el directorio central que va
/// al final. Los nombres van en UTF-8. Sin ZIP64: hasta 65.535 archivos y 4 GiB.
#[derive(Debug)]
pub struct EscritorZip {
    escrito: u64,
    directorio: Vec<u8>,
    entradas: u32,
    hora: u16,
    fecha: u16,
}

/// Versión 2.0 (DEFLATE) y la marca de nombres en UTF-8.
const VERSION: u16 = 20;
const UTF8: u16 = 1 << 11;

impl EscritorZip {
    /// Con la fecha y la hora (locales) que llevarán sus archivos.
    pub fn nuevo(anio: i16, mes: i8, dia: i8, hora: i8, minuto: i8) -> Self {
        let n = |v: i64| u16::try_from(v).unwrap_or(0);
        let anio_dos = (i64::from(anio) - 1980).clamp(0, 127);
        Self {
            escrito: 0,
            directorio: Vec::new(),
            entradas: 0,
            hora: n((i64::from(hora) << 11) | (i64::from(minuto) << 5)),
            fecha: n((anio_dos << 9) | (i64::from(mes) << 5) | i64::from(dia)),
        }
    }

    /// Los bytes de un archivo: su encabezado y su contenido. `comprimir`: con DEFLATE (texto); sin comprimir, tal
    /// cual (imágenes y PDF, que ya vienen comprimidos).
    pub fn archivo(
        &mut self,
        nombre: &str,
        contenido: &[u8],
        comprimir: bool,
    ) -> Result<Vec<u8>, ZipDemasiadoGrande> {
        let a32 = |n: u64| u32::try_from(n).map_err(|_| ZipDemasiadoGrande);
        let mut crc = Crc::new();
        crc.update(contenido);
        let (metodo, datos): (u16, Cow<'_, [u8]>) = if comprimir {
            let mut compresor = DeflateEncoder::new(Vec::new(), Compression::default());
            // Escribir en memoria no falla.
            let comprimido = compresor
                .write_all(contenido)
                .and_then(|()| compresor.finish())
                .unwrap_or_default();
            (8, Cow::Owned(comprimido))
        } else {
            (0, Cow::Borrowed(contenido))
        };
        let desplazamiento = a32(self.escrito)?;
        let comprimido = a32(datos.len() as u64)?;
        let original = a32(contenido.len() as u64)?;
        let largo_nombre = u16::try_from(nombre.len()).map_err(|_| ZipDemasiadoGrande)?;
        self.entradas += 1;
        if self.entradas > u32::from(u16::MAX) {
            return Err(ZipDemasiadoGrande);
        }

        let mut salida = Vec::with_capacity(30 + nombre.len() + datos.len());
        salida.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        for n in [VERSION, UTF8, metodo, self.hora, self.fecha] {
            salida.extend_from_slice(&n.to_le_bytes());
        }
        for n in [crc.sum(), comprimido, original] {
            salida.extend_from_slice(&n.to_le_bytes());
        }
        salida.extend_from_slice(&largo_nombre.to_le_bytes());
        salida.extend_from_slice(&0_u16.to_le_bytes());
        salida.extend_from_slice(nombre.as_bytes());
        salida.extend_from_slice(&datos);

        let d = &mut self.directorio;
        d.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        for n in [VERSION, VERSION, UTF8, metodo, self.hora, self.fecha] {
            d.extend_from_slice(&n.to_le_bytes());
        }
        for n in [crc.sum(), comprimido, original] {
            d.extend_from_slice(&n.to_le_bytes());
        }
        d.extend_from_slice(&largo_nombre.to_le_bytes());
        // Sin campo extra ni comentario; disco 0; sin atributos.
        for n in [0_u16, 0, 0, 0] {
            d.extend_from_slice(&n.to_le_bytes());
        }
        d.extend_from_slice(&0_u32.to_le_bytes());
        d.extend_from_slice(&desplazamiento.to_le_bytes());
        d.extend_from_slice(nombre.as_bytes());

        self.escrito += salida.len() as u64;
        a32(self.escrito)?;
        Ok(salida)
    }

    /// El directorio central y su fin: lo último del ZIP.
    pub fn terminar(self) -> Result<Vec<u8>, ZipDemasiadoGrande> {
        let a32 = |n: u64| u32::try_from(n).map_err(|_| ZipDemasiadoGrande);
        let entradas = u16::try_from(self.entradas).map_err(|_| ZipDemasiadoGrande)?;
        let inicio = a32(self.escrito)?;
        let largo = a32(self.directorio.len() as u64)?;
        a32(self.escrito + self.directorio.len() as u64 + 22)?;
        let mut salida = self.directorio;
        salida.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        for n in [0_u16, 0, entradas, entradas] {
            salida.extend_from_slice(&n.to_le_bytes());
        }
        salida.extend_from_slice(&largo.to_le_bytes());
        salida.extend_from_slice(&inicio.to_le_bytes());
        salida.extend_from_slice(&0_u16.to_le_bytes());
        Ok(salida)
    }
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

    /// Lee un ZIP por su directorio central, como un programa de archivos comprimidos.
    fn leer(b: &[u8]) -> Vec<(String, Vec<u8>)> {
        let fin = b.len() - 22;
        assert_eq!(le32(b, fin), 0x0605_4b50);
        let (entradas, inicio) = (le16(b, fin + 10), le32(b, fin + 16));
        let mut i = inicio;
        let mut archivos = Vec::new();
        for _ in 0..entradas {
            assert_eq!(le32(b, i), 0x0201_4b50);
            assert_eq!(le16(b, i + 8), usize::from(UTF8));
            let (metodo, crc, comprimido) = (le16(b, i + 10), le32(b, i + 16), le32(b, i + 20));
            let (largo_nombre, local) = (le16(b, i + 28), le32(b, i + 42));
            let nombre = String::from_utf8(b[i + 46..i + 46 + largo_nombre].to_vec()).unwrap();
            assert_eq!(le32(b, local), 0x0403_4b50);
            let datos = local + 30 + le16(b, local + 26);
            let crudo = &b[datos..datos + comprimido];
            let contenido = if metodo == 8 {
                let mut salida = Vec::new();
                DeflateDecoder::new(crudo).read_to_end(&mut salida).unwrap();
                salida
            } else {
                crudo.to_vec()
            };
            let mut suma = Crc::new();
            suma.update(&contenido);
            assert_eq!(usize::try_from(suma.sum()).unwrap(), crc, "{nombre}");
            archivos.push((nombre, contenido));
            i += 46 + largo_nombre;
        }
        archivos
    }

    #[test]
    fn el_zip_por_partes_se_lee_entero_con_sus_nombres_en_utf8() {
        let mut zip = EscritorZip::nuevo(2026, 12, 12, 18, 30);
        let csv = "\u{feff}\"nombre\"\r\n\"Peña\"\r\n".repeat(50);
        let imagen = [0xFF_u8, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        let mut todo = zip.archivo("pedidos/pedidos.csv", csv.as_bytes(), true).unwrap();
        todo.extend(zip.archivo("comprobantes/7.jpg", &imagen, false).unwrap());
        todo.extend(zip.archivo("LÉEME.txt", b"", true).unwrap());
        todo.extend(zip.terminar().unwrap());
        let archivos = leer(&todo);
        assert_eq!(
            archivos,
            [
                ("pedidos/pedidos.csv".to_owned(), csv.into_bytes()),
                ("comprobantes/7.jpg".to_owned(), imagen.to_vec()),
                ("LÉEME.txt".to_owned(), Vec::new()),
            ]
        );
        // 2026-12-12 18:30 en el formato de MS-DOS.
        assert_eq!(le16(&todo, 10), (18 << 11) | (30 << 5));
        assert_eq!(le16(&todo, 12), (46 << 9) | (12 << 5) | 12);
    }

    #[test]
    fn un_zip_vacio_es_valido() {
        let zip = EscritorZip::nuevo(2026, 1, 1, 0, 0);
        assert!(leer(&zip.terminar().unwrap()).is_empty());
    }

    #[test]
    fn el_csv_distingue_lo_vacio_de_lo_que_no_existe_y_no_deja_formulas() {
        let mut csv = EscritorCsv::nuevo(&["id", "nombre", "nota"]);
        csv.fila(
            &[Some("-5".into()), Some("=HYPERLINK(\"x\")".into()), None],
            &[false, true, true],
        );
        csv.fila(
            &[Some("6".into()), Some(String::new()), Some("@a".into())],
            &[false, true, true],
        );
        let archivo = csv.terminar("t.csv");
        assert_eq!(archivo.filas, 2);
        assert_eq!(
            String::from_utf8(archivo.contenido).unwrap(),
            "\u{feff}\"id\";\"nombre\";\"nota\"\r\n\"-5\";\"'=HYPERLINK(\"\"x\"\")\";\r\n\"6\";\"\";\"'@a\"\r\n"
        );
        assert_eq!(sin_formula("María"), "María");
        for peligroso in ["=1+1", "+1", "-1", "@SUM(A1)", "\tx", "\rx"] {
            assert!(sin_formula(peligroso).starts_with('\''), "{peligroso:?}");
        }
    }
}
