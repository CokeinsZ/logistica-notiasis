//! Tipos de dominio compartidos por todos los módulos.
//!
//! Aquí solo vive lo que de verdad comparten varios módulos y cambia poco: identificadores,
//! el alcance de una transacción (qué empresa), los errores con su categoría, la unidad de
//! trabajo abstracta, el reloj, los decimales de cada moneda y la limpieza del texto que escriben las personas. Nada de SQL ni
//! de HTTP: eso está en `plataforma`.

mod alcance;
mod errores;
mod identificadores;
pub mod moneda;
mod reloj;
mod telefono;
pub mod texto;
mod transacciones;

pub use alcance::Alcance;
pub use errores::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};
pub use identificadores::{IdEmpresa, IdUsuario};
pub use reloj::{Reloj, RelojFijo, RelojSistema, ZONA_HORARIA};
pub use telefono::{FormatoTelefono, Telefono};
pub use transacciones::{SinTransaccion, Transacciones};
