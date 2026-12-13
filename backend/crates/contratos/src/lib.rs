//! Lo que los módulos comparten sin depender unos de otros (lenguaje publicado).
//!
//! - [`acceso`]: quién hace la petición. `app` arma la [`acceso::SesionActiva`] con la API de
//!   `identidad` y el [`acceso::ActorDeEmpresa`] con la de `empresas`; los demás módulos solo
//!   reciben estos tipos (plan §4.3) y deciden con ellos qué se permite.
//! - Eventos entre módulos: llegan en la fase 4 (`PedidoRegistrado`, `EstadoPedidoCambiado`…;
//!   lista completa en `docs/plan-de-desarrollo.md`, §4.4). Todos llevan la empresa.

pub mod acceso;

pub use nucleo::IdEmpresa;
