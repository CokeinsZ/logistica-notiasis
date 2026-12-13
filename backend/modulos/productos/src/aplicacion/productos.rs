//! PRO-01 a PRO-03: los productos de la empresa con sus IDs de Dropi y sus precios por cantidad. Los
//! consulta quien gestiona pedidos (para confirmar) o productos; los cambia quien tiene
//! `gestionar_productos`. Un precio nuevo rige desde hoy: el anterior queda en el historial.

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Permiso};
use nucleo::ErrorDeCampo;
use serde_json::{Value, json};

use super::puertos::{PrecioConVigencia, Producto};
use super::{CasosDeUso, ErrorProductos, MODULO};
use crate::dominio::DatosProducto;

fn para_auditoria(p: &Producto) -> Value {
    json!({
        "nombre": p.nombre,
        "pais": p.pais,
        "ids_dropi": p.ids_dropi,
        "proveedor": p.proveedor.as_ref().map(|x| &x.nombre),
        "activo": p.activo,
        "precios": p.precios.iter().map(|x| json!({ "cantidad": x.cantidad, "precio": x.precio })).collect::<Vec<_>>(),
        "especificaciones": p.especificaciones,
    })
}

/// Ver productos: para confirmar pedidos o para gestionarlos.
fn exigir_consulta(actor: &ActorDeEmpresa) -> Result<(), ErrorProductos> {
    if actor.puede(Permiso::GestionarPedidos) || actor.puede(Permiso::GestionarProductos) {
        Ok(())
    } else {
        Err(ErrorProductos::SinPermiso)
    }
}

impl<C: Send> CasosDeUso<C> {
    /// PRO-01 · Los productos de la empresa por nombre, con sus precios de hoy. Los desactivados solo
    /// los ve quien los gestiona. La búsqueda (por nombre, ID, proveedor o especificaciones) la hace
    /// la pantalla sobre esta lista.
    pub(crate) async fn productos(
        &self,
        actor: &ActorDeEmpresa,
        incluir_inactivos: bool,
    ) -> Result<Vec<Producto>, ErrorProductos> {
        exigir_consulta(actor)?;
        let incluir_inactivos = incluir_inactivos && actor.puede(Permiso::GestionarProductos);
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let lista = self
            .repositorio
            .productos(&mut c, actor.empresa, self.reloj.hoy(), incluir_inactivos)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(lista)
    }

    /// PRO-03 · Los precios que ha tenido un producto, con su vigencia.
    pub(crate) async fn historial_de_precios(
        &self,
        actor: &ActorDeEmpresa,
        producto: i64,
    ) -> Result<Vec<PrecioConVigencia>, ErrorProductos> {
        exigir_consulta(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        self.repositorio
            .producto(&mut c, actor.empresa, producto, self.reloj.hoy())
            .await?
            .ok_or(ErrorProductos::ProductoNoEncontrado)?;
        let historial = self
            .repositorio
            .historial_de_precios(&mut c, actor.empresa, producto)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(historial)
    }

    /// PRO-02 y PRO-03 · Registrar un producto con sus IDs y precios.
    pub(crate) async fn crear_producto(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosProducto,
        ip: IpAddr,
    ) -> Result<Producto, ErrorProductos> {
        Self::exigir_gestion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        self.validar_proveedor(&mut c, actor, datos.proveedor, None)
            .await?;
        let id = self
            .repositorio
            .crear_producto(&mut c, actor.empresa, &datos, actor.usuario)
            .await?;
        let creado = self.guardar_ids_y_precios(&mut c, actor, id, &datos).await?;
        self.avisar_catalogo(&mut c, actor, &creado).await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "producto.creado", "producto", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(para_auditoria(&creado));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, actor).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creado)
    }

    /// PRO-02 y PRO-03 · Editar (o desactivar) un producto. `version` es la que se leyó: si otra
    /// persona lo cambió, 409.
    pub(crate) async fn editar_producto(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        datos: DatosProducto,
        ip: IpAddr,
    ) -> Result<Producto, ErrorProductos> {
        Self::exigir_gestion(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .producto(&mut c, actor.empresa, id, self.reloj.hoy())
            .await?
            .ok_or(ErrorProductos::ProductoNoEncontrado)?;
        let tenia = antes.proveedor.as_ref().map(|p| p.id);
        self.validar_proveedor(&mut c, actor, datos.proveedor, tenia)
            .await?;
        if !self
            .repositorio
            .editar_producto(&mut c, actor.empresa, id, version, &datos, actor.usuario)
            .await?
        {
            return Err(ErrorProductos::Cambiado);
        }
        let despues = self.guardar_ids_y_precios(&mut c, actor, id, &datos).await?;
        self.avisar_catalogo(&mut c, actor, &despues).await?;
        let accion = if antes.activo && !despues.activo {
            "producto.desactivado"
        } else {
            "producto.editado"
        };
        let entrada = EntradaAuditoria::nueva(MODULO, accion, "producto", id)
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

    /// El proveedor elegido es de la empresa y está activo. Uno desactivado se acepta solo si el
    /// producto ya lo tenía.
    async fn validar_proveedor(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        elegido: Option<i64>,
        tenia: Option<i64>,
    ) -> Result<(), ErrorProductos> {
        let Some(id) = elegido else {
            return Ok(());
        };
        let mensaje = match self.repositorio.proveedor(c, actor.empresa, id).await? {
            None => "Ese proveedor no existe.",
            Some(p) if !p.activo && tenia != Some(id) => "Ese proveedor está desactivado. Elige otro.",
            Some(_) => return Ok(()),
        };
        Err(ErrorProductos::de_campo(ErrorDeCampo::nuevo(
            "proveedor_id",
            mensaje,
        )))
    }

    /// Los IDs de Dropi y los precios de hoy; devuelve el producto como quedó. Si un ID ya es de otro
    /// producto, nada se guarda (la transacción no se confirma).
    async fn guardar_ids_y_precios(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        id: i64,
        datos: &DatosProducto,
    ) -> Result<Producto, ErrorProductos> {
        let de_otro = self
            .repositorio
            .reemplazar_ids(c, actor.empresa, id, &datos.ids_dropi)
            .await?;
        if !de_otro.is_empty() {
            return Err(ErrorProductos::IdsDeOtroProducto(de_otro));
        }
        let hoy = self.reloj.hoy();
        self.repositorio
            .reemplazar_precios(c, actor.empresa, id, &datos.precios, hoy, actor.usuario)
            .await?;
        self.repositorio
            .producto(c, actor.empresa, id, hoy)
            .await?
            .ok_or(ErrorProductos::ProductoNoEncontrado)
    }
}
