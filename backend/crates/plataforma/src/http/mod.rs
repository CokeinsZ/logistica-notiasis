//! Piezas HTTP compartidas: errores como *Problem Details* (RFC 9457), cabeceras de seguridad,
//! verificación de `Origin` contra CSRF, cuerpos, consultas y rutas que fallan con *Problem Details*, la
//! cookie de sesión, los extractores de acceso y las descargas de archivos.

pub mod acceso;
mod cabeceras;
pub mod cookies;
mod descarga;
mod json;
mod origen;
mod problema;

pub use acceso::{ConEmpresa, ConSesion, ConSuperadministrador, ContextoDeAcceso, EmpresaPedida};
pub use cabeceras::{cabeceras_de_seguridad, hsts};
pub use descarga::{TIPO_XLSX, descarga};
pub use json::{Consulta, CuerpoJson, Ruta};
pub use origen::{OrigenesPermitidos, verificar_origen};
pub use problema::{ErrorHttp, metodo_no_permitido, ruta_no_encontrada};
