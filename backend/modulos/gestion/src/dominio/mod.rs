//! Reglas puras del módulo: sin SQL, sin HTTP, sin otros módulos. Las del sistema anterior (estado de
//! gestión, semáforo, ruta del día, atribución, alertas y selección de plantillas) con sus pruebas al lado.

pub(crate) mod alertas;
pub(crate) mod anticipo;
pub(crate) mod asignacion;
pub(crate) mod atribucion;
pub(crate) mod gestion;
pub(crate) mod mi_dia;
pub(crate) mod motivo;
pub(crate) mod nota;
pub(crate) mod pedido;
pub(crate) mod precio;
pub(crate) mod recomendada;
pub(crate) mod resultado;
pub(crate) mod seguimiento;
pub(crate) mod semaforo;
pub(crate) mod whatsapp;

pub(crate) use self::gestion::{DatosGestion, EstadoDeGestion, Gestion};
pub(crate) use self::pedido::{Busqueda, Linea, Pedido};
pub(crate) use self::resultado::Resultado;
pub(crate) use self::semaforo::Color;
