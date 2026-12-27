//! Infraestructura técnica compartida por los módulos y la raíz de composición.
//!
//! - [`configuracion`]: variables de entorno validadas al arrancar.
//! - [`base_datos`]: conexión, migraciones combinadas por módulo y unidad de trabajo, que fija
//!   la empresa de cada transacción para la seguridad por filas.
//! - [`http`]: errores como *Problem Details*, cabeceras de seguridad, `Origin`, cuerpos JSON y
//!   los extractores de acceso (sesión, actor de empresa, superadministrador).
//! - [`seguridad`]: contraseñas con Argon2id, tokens aleatorios y su huella.
//! - [`limitador`]: límite de intentos por clave (p. ej. por IP) en memoria.
//! - [`telemetria`]: logs estructurados.
//! - [`exportacion`]: los CSV y el ZIP de la exportación de una empresa (EMP-19).
//! - [`libro`]: los libros de Excel que se descargan (PED-11, ENV-11, LOG-09).

pub mod base_datos;
pub mod configuracion;
pub mod exportacion;
pub mod http;
pub mod libro;
pub mod limitador;
pub mod seguridad;
pub mod telemetria;
