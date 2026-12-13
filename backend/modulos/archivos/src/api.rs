//! Fachada del módulo para otros módulos: lo único que pueden usar de `archivos`.
//!
//! `gestion` muestra el comprobante de un anticipo con [`Enlaces::ver`]: el tipo, el nombre y un enlace de
//! descarga firmado que sirve por una hora. `app` borra los comprobantes de más de 3 meses ([`borrar_viejos`] y
//! [`borrar_del_disco`]) y los copia a la exportación de la empresa ([`guardados`] y [`leer`], EMP-19).

use std::path::Path;
use std::sync::Arc;

use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::UnidadDeTrabajo;

use crate::aplicacion::puertos::{Almacen, Firmas};
use crate::aplicacion::{VIGENCIA_DEL_ENLACE, enlace};
use crate::dominio::TipoArchivo;
use crate::infraestructura::disco::Disco;
use crate::infraestructura::postgres;

/// Un archivo de la empresa, listo para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivoVisible {
    pub id: i64,
    /// `image/jpeg`, `image/png`, `image/webp` o `application/pdf`.
    pub tipo: &'static str,
    pub nombre: Option<String>,
    pub tamano_bytes: u32,
    /// Relativo al sitio; vence en una hora.
    pub url: String,
}

/// Arma enlaces de descarga firmados (los entrega [`crate::ModuloArchivos::enlaces`]).
#[derive(Debug, Clone)]
pub struct Enlaces {
    pub(crate) firmas: Arc<dyn Firmas>,
}

impl Enlaces {
    /// El archivo con su enlace, o `None` si no existe en la empresa.
    pub async fn ver(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        archivo: i64,
        ahora: Timestamp,
    ) -> Result<Option<ArchivoVisible>, ErrorPersistencia> {
        Ok(postgres::obtener(c, empresa, archivo)
            .await?
            .map(|a| ArchivoVisible {
                id: a.id,
                tipo: a.tipo.mime(),
                nombre: a.nombre,
                tamano_bytes: a.tamano,
                url: enlace(
                    self.firmas.as_ref(),
                    empresa,
                    a.id,
                    ahora.as_second() + VIGENCIA_DEL_ENLACE,
                ),
            }))
    }
}

/// Retención de 3 meses · Borra de la base los archivos `ids` (los comprobantes de los pedidos que se borran) y los
/// que se subieron antes de `subidos_antes` (nadie los usó o eran de esos pedidos), menos los que siguen en uso
/// (`en_uso`, que sabe `gestion`). Devuelve sus rutas: el contenido se borra con [`borrar_del_disco`] después de
/// confirmar la transacción.
pub async fn borrar_viejos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
    subidos_antes: Timestamp,
    en_uso: &[i64],
) -> Result<Vec<String>, ErrorPersistencia> {
    postgres::borrar_viejos(c, empresa, ids, subidos_antes, en_uso).await
}

/// Cuántos de esos archivos tienen su contenido en `carpeta`. Antes de borrar, dice si el comando corre donde están
/// los comprobantes: en otro contenedor la carpeta existe (viene en la imagen), pero vacía.
pub async fn cuantos_en_disco(carpeta: &Path, rutas: &[String]) -> Result<usize, ErrorPersistencia> {
    let disco = Disco::en(carpeta.to_path_buf());
    let mut estan = 0;
    for ruta in rutas {
        if disco.tiene(ruta).await? {
            estan += 1;
        }
    }
    Ok(estan)
}

/// Borra del disco el contenido de esos archivos (`carpeta`: la de `NOTIASIS_DIRECTORIO_ARCHIVOS`). Los que ya no están no
/// son un error ni se cuentan. Devuelve cuántos se borraron y un mensaje por cada uno que no se pudo borrar.
pub async fn borrar_del_disco(carpeta: &Path, rutas: &[String]) -> (u32, Vec<String>) {
    let disco = Disco::en(carpeta.to_path_buf());
    let (mut borrados, mut errores) = (0, Vec::new());
    for ruta in rutas {
        match disco.quitar(ruta).await {
            Ok(true) => borrados += 1,
            Ok(false) => {}
            Err(error) => errores.push(error.to_string()),
        }
    }
    (borrados, errores)
}

/// EMP-19 · Un archivo de la empresa que sigue guardado, para copiarlo a la exportación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivoGuardado {
    pub id: i64,
    /// Dónde está en la carpeta de los archivos (no sale en la exportación).
    pub ruta: String,
    /// La de su tipo: `jpg`, `png`, `webp` o `pdf`.
    pub extension: &'static str,
}

/// EMP-19 · Los archivos de la empresa que no se han borrado, del más viejo al más nuevo.
pub async fn guardados(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<ArchivoGuardado>, ErrorPersistencia> {
    let filas: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, ruta, tipo_mime FROM archivos.archivo WHERE empresa_id = $1 AND borrado_en IS NULL ORDER BY id",
    )
    .bind(empresa.valor())
    .fetch_all(c.conexion())
    .await
    .map_err(plataforma::base_datos::a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(id, ruta, tipo)| ArchivoGuardado {
            id,
            ruta,
            extension: TipoArchivo::de_mime(&tipo).map_or("bin", TipoArchivo::extension),
        })
        .collect())
}

/// EMP-19 · El contenido de un archivo (`carpeta`: la de `NOTIASIS_DIRECTORIO_ARCHIVOS`), o `None` si ya no está.
pub async fn leer(carpeta: &Path, ruta: &str) -> Result<Option<Vec<u8>>, ErrorPersistencia> {
    Disco::en(carpeta.to_path_buf()).leer(ruta).await
}

/// EMP-19 · Lo de este módulo para la exportación de la empresa: un CSV por tabla, sin secretos. En la
/// transacción de quien exporta.
pub async fn exportar(
    c: &mut plataforma::base_datos::UnidadDeTrabajo,
    empresa: nucleo::IdEmpresa,
) -> Result<Vec<plataforma::exportacion::ArchivoExportado>, nucleo::ErrorPersistencia> {
    plataforma::exportacion::tablas(
        c,
        empresa,
        &[("comprobantes/comprobantes.csv", "archivos.archivo", &["ruta"])],
    )
    .await
}
