//! Casos de uso de `productos`. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//!
//! - `productos`: listar, crear, editar y desactivar productos con sus IDs de Dropi y precios
//!   (PRO-01 a PRO-03), y agregar de una vez los que llegan en los pedidos sin estar en el catálogo (PED-08).
//! - `proveedores`: los proveedores de la empresa (PRO-05).

pub(crate) mod errores;
mod productos;
mod proveedores;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;

use std::fmt;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::{ActorDeEmpresa, Permiso};
use notificaciones::api::{Evento, Eventos};
use nucleo::{Reloj, Transacciones};

pub(crate) use self::errores::ErrorProductos;
pub(crate) use self::productos::{Omitido, ProductoNuevo};
use self::puertos::{AlCatalogarProducto, ProductoCatalogado, RepositorioProductos};

pub(crate) const MODULO: &str = "productos";

/// Tema de los cambios en vivo: las pantallas abiertas de la empresa recargan sus productos.
const TEMA: &str = "productos";

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`:
/// PostgreSQL en producción, `()` en las pruebas con dobles en memoria.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioProductos<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
    /// Para la fecha de los precios (hoy en Bogotá).
    pub(crate) reloj: Arc<dyn Reloj>,
    /// Lo que hacen otros módulos al cambiar el catálogo (PED-08).
    pub(crate) al_catalogar: Arc<dyn AlCatalogarProducto<C>>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

impl<C: Send> CasosDeUso<C> {
    /// Crear y editar productos y proveedores pide `gestionar_productos` (el administrador lo tiene).
    fn exigir_gestion(actor: &ActorDeEmpresa) -> Result<(), ErrorProductos> {
        if actor.puede(Permiso::GestionarProductos) {
            Ok(())
        } else {
            Err(ErrorProductos::SinPermiso)
        }
    }

    async fn auditar(&self, c: &mut C, entrada: EntradaAuditoria) -> Result<(), ErrorProductos> {
        Ok(self.auditoria.registrar(c, entrada).await?)
    }

    /// Otros módulos se enteran del producto como quedó (los pedidos vuelven a relacionar sus líneas).
    async fn avisar_catalogo(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        producto: &puertos::Producto,
    ) -> Result<(), ErrorProductos> {
        let catalogado = ProductoCatalogado {
            empresa: actor.empresa,
            id: producto.id,
            nombre: producto.nombre.clone(),
            pais: producto.pais.clone(),
            ids_dropi: producto.ids_dropi.clone(),
        };
        Ok(self.al_catalogar.producto_catalogado(c, catalogado).await?)
    }

    /// Las pantallas abiertas de la empresa recargan sus productos.
    async fn avisar_cambio(&self, c: &mut C, actor: &ActorDeEmpresa) -> Result<(), ErrorProductos> {
        let evento = Evento {
            empresa: Some(actor.empresa.valor()),
            tema: TEMA,
        };
        Ok(self.eventos.publicar(c, evento).await?)
    }
}
