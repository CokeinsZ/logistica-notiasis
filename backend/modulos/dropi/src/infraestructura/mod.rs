//! Adaptadores: implementan los puertos de `aplicacion` y hacen el trabajo del worker. SQLx y HTTP no salen de
//! esta carpeta.
//!
//! - [`cifrado`]: los tokens, con AES-256-GCM (ADR 0009).
//! - [`traduccion`]: de los pedidos de Dropi a los de la plataforma (capa anticorrupción).
//! - [`cliente`] y [`limitador`]: las peticiones a Dropi y sus topes (ADR 0006).
//! - [`postgres`]: las cuentas, sus ejecuciones y lo que piden las personas.
//! - [`sincronizador`]: una vuelta de una cuenta; [`manejadores`]: los trabajos del worker;
//!   [`planificador`]: qué cuentas tienen algo que hacer.

pub(crate) mod cifrado;
pub(crate) mod cliente;
pub(crate) mod limitador;
pub(crate) mod manejadores;
pub(crate) mod planificador;
pub(crate) mod postgres;
pub(crate) mod sincronizador;
pub(crate) mod traduccion;
