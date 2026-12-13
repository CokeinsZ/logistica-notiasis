//! Reglas puras del módulo: sin SQL, sin HTTP, sin otros módulos.
//!
//! - [`token`]: el token de una cuenta, que nunca se muestra entero (ADR 0009).
//! - [`configuracion`]: cada cuánto corre cada estrategia y qué horas son «el día» (DRO-02).
//! - [`calendario`]: qué estrategias le tocan a una cuenta y qué días recorre cada una (ADR 0006).
//! - [`recorrido`]: cómo se pagina un día sin saltarse pedidos.
//! - [`limite`]: nunca más de 30 de las 50 peticiones por minuto de una cuenta, y el tope global.
//! - [`fallas`]: la pausa tras fallas seguidas (DRO-11).

pub(crate) mod calendario;
pub(crate) mod configuracion;
pub(crate) mod fallas;
pub(crate) mod limite;
pub(crate) mod recorrido;
pub(crate) mod token;

pub(crate) use calendario::Estrategia;
pub(crate) use configuracion::Configuracion;
pub(crate) use token::TokenDropi;
