//! Puertos: lo que el módulo necesita del exterior. Los implementan `infraestructura` (PostgreSQL, el disco y
//! las firmas con HMAC) y los dobles de las pruebas.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::TipoArchivo;

/// Un archivo guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Archivo {
    pub(crate) id: i64,
    pub(crate) tipo: TipoArchivo,
    pub(crate) tamano: u32,
    pub(crate) nombre: Option<String>,
    /// `<empresa>/<aleatorio>`, relativa a la carpeta de los archivos.
    pub(crate) ruta: String,
    pub(crate) subido_por: IdUsuario,
    pub(crate) subido_en: Timestamp,
}

/// Lo que se anota de un archivo recién escrito en el disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NuevoArchivo {
    pub(crate) tipo: TipoArchivo,
    pub(crate) tamano: u32,
    pub(crate) sha256: [u8; 32],
    pub(crate) ruta: String,
    pub(crate) nombre: Option<String>,
    pub(crate) subido_por: IdUsuario,
}

#[async_trait]
pub(crate) trait RepositorioArchivos<C: Send>: Send + Sync + fmt::Debug {
    async fn guardar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        nuevo: &NuevoArchivo,
    ) -> Result<Archivo, ErrorPersistencia>;

    /// `None` si no existe en la empresa (o se borró).
    async fn obtener(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Archivo>, ErrorPersistencia>;
}

/// Donde va el contenido: una carpeta por empresa con nombres aleatorios.
#[async_trait]
pub(crate) trait Almacen: Send + Sync + fmt::Debug {
    /// Escribe el contenido con un nombre nuevo y devuelve su ruta (`<empresa>/<aleatorio>`).
    async fn escribir(&self, empresa: IdEmpresa, contenido: &[u8]) -> Result<String, ErrorPersistencia>;

    /// `None` si no está.
    async fn leer(&self, ruta: &str) -> Result<Option<Vec<u8>>, ErrorPersistencia>;

    async fn borrar(&self, ruta: &str) -> Result<(), ErrorPersistencia>;
}

/// Firma de los enlaces de descarga: la empresa, el archivo y hasta cuándo sirve (segundos Unix).
pub(crate) trait Firmas: Send + Sync + fmt::Debug {
    fn firmar(&self, empresa: IdEmpresa, archivo: i64, vence: i64) -> String;

    fn verificar(&self, empresa: IdEmpresa, archivo: i64, vence: i64, firma: &str) -> bool;
}
