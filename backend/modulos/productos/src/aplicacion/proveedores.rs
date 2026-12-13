//! PRO-05: los proveedores de la empresa, con su bodega y su contacto. Los gestiona quien tiene
//! `gestionar_productos`; quien confirma ve el proveedor dentro de cada producto. Se desactivan, no
//! se borran.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use serde_json::{Value, json};

use super::puertos::Proveedor;
use super::{CasosDeUso, ErrorProductos, MODULO};
use crate::dominio::DatosProveedor;

fn para_auditoria(p: &Proveedor) -> Value {
    json!({
        "nombre": p.nombre,
        "id_externo": p.id_externo,
        "ciudad_bodega": p.ciudad_bodega,
        "contacto": p.contacto,
        "notas": p.notas,
        "activo": p.activo,
    })
}

impl<C: Send> CasosDeUso<C> {
    /// Los proveedores de la empresa por nombre, con cuántos productos tiene cada uno.
    pub(crate) async fn proveedores(
        &self,
        actor: &ActorDeEmpresa,
        incluir_inactivos: bool,
    ) -> Result<Vec<Proveedor>, ErrorProductos> {
        Self::exigir_gestion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self
            .repositorio
            .proveedores(&mut c, actor.empresa, incluir_inactivos)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    pub(crate) async fn crear_proveedor(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosProveedor,
        ip: IpAddr,
    ) -> Result<Proveedor, ErrorProductos> {
        Self::exigir_gestion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let id = self
            .repositorio
            .crear_proveedor(&mut c, actor.empresa, &datos)
            .await?;
        let creado = self
            .repositorio
            .proveedor(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorProductos::ProveedorNoEncontrado)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "proveedor.creado", "proveedor", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(para_auditoria(&creado));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creado)
    }

    /// Editar (o desactivar) un proveedor. `version` es la que se leyó: si otra persona lo cambió, 409.
    pub(crate) async fn editar_proveedor(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        datos: DatosProveedor,
        ip: IpAddr,
    ) -> Result<Proveedor, ErrorProductos> {
        Self::exigir_gestion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .proveedor(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorProductos::ProveedorNoEncontrado)?;
        if !self
            .repositorio
            .editar_proveedor(&mut c, actor.empresa, id, version, &datos)
            .await?
        {
            return Err(ErrorProductos::Cambiado);
        }
        let despues = self
            .repositorio
            .proveedor(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorProductos::ProveedorNoEncontrado)?;
        let accion = if antes.activo && !despues.activo {
            "proveedor.desactivado"
        } else {
            "proveedor.editado"
        };
        let entrada = EntradaAuditoria::nueva(MODULO, accion, "proveedor", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&antes))
            .despues(para_auditoria(&despues));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }
}
