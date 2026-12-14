//! PRO-01 a PRO-03: los productos de la empresa con sus IDs de Dropi y sus precios por cantidad. Los
//! consulta quien gestiona pedidos (para confirmar) o productos; los cambia quien tiene
//! `gestionar_productos`. Un precio nuevo rige desde hoy: el anterior queda en el historial.

use std::collections::HashMap;
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, Permiso};
use nucleo::{ErrorDeCampo, texto};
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

/// Cuántos productos se agregan de una vez (los que muestra la lista de los que no están en el catálogo).
pub(crate) const MAXIMO_POR_LOTE: usize = 300;

/// Un producto que se agrega junto con otros: como llega en los pedidos de Dropi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProductoNuevo {
    pub(crate) nombre: String,
    pub(crate) pais: String,
    pub(crate) ids_dropi: Vec<i64>,
}

/// Uno que no se agregó, y por qué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Omitido {
    pub(crate) nombre: String,
    pub(crate) pais: String,
    pub(crate) motivo: String,
}

/// Lo que pasó al agregar varios productos.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Agregados {
    pub(crate) agregados: Vec<Producto>,
    pub(crate) omitidos: Vec<Omitido>,
}

impl Agregados {
    fn omitir(&mut self, nombre: String, pais: String, motivo: String) {
        self.omitidos.push(Omitido { nombre, pais, motivo });
    }
}

/// Los nombres (sin tildes ni mayúsculas) y los IDs de Dropi que ya tienen dueño, por país: los del
/// catálogo (también los desactivados) y los que se van agregando. Se revisan antes de guardar porque
/// un nombre repetido dañaría la transacción de todos.
#[derive(Default)]
struct Ocupados {
    nombres: HashMap<(String, String), String>,
    ids: HashMap<(String, i64), String>,
}

impl Ocupados {
    fn anotar(&mut self, p: &Producto) {
        self.nombres
            .insert((p.pais.clone(), texto::normalizar(&p.nombre)), p.nombre.clone());
        for id in &p.ids_dropi {
            self.ids.insert((p.pais.clone(), *id), p.nombre.clone());
        }
    }

    /// Por qué no se puede agregar: ya hay uno con ese nombre o alguno de sus IDs es de otro.
    fn choque(&self, datos: &DatosProducto) -> Option<String> {
        let nombre = (datos.pais.clone(), texto::normalizar(&datos.nombre));
        if let Some(otro) = self.nombres.get(&nombre) {
            return Some(format!("Ya está en el catálogo como «{otro}»."));
        }
        let de_otros: Vec<String> = datos
            .ids_dropi
            .iter()
            .filter_map(|id| {
                let otro = self.ids.get(&(datos.pais.clone(), *id))?;
                Some(format!("{id} ({otro})"))
            })
            .collect();
        (!de_otros.is_empty()).then(|| {
            format!(
                "Estos IDs de Dropi ya son de otro producto: {}.",
                de_otros.join(", ")
            )
        })
    }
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
        let creado = self.registrar(&mut c, actor, &datos, ip).await?;
        self.avisar_cambio(&mut c, actor).await?;
        self.transacciones.confirmar(c).await?;
        Ok(creado)
    }

    /// PED-08 · Agregar de una vez los productos que llegan en los pedidos y no están en el catálogo: con
    /// su nombre, su país y sus IDs de Dropi, sin precios ni proveedor (se ponen después al editarlos).
    /// Los que ya están (con ese nombre o con alguno de sus IDs) o no son válidos se omiten con el motivo;
    /// los demás se crean en una sola transacción, cada uno con su auditoría, y las pantallas recargan una
    /// sola vez.
    pub(crate) async fn agregar_productos(
        &self,
        actor: &ActorDeEmpresa,
        nuevos: Vec<ProductoNuevo>,
        ip: IpAddr,
    ) -> Result<Agregados, ErrorProductos> {
        Self::exigir_gestion(actor)?;
        if nuevos.is_empty() || nuevos.len() > MAXIMO_POR_LOTE {
            return Err(ErrorProductos::de_campo(ErrorDeCampo::nuevo(
                "productos",
                format!("Agrega de 1 a {MAXIMO_POR_LOTE} productos a la vez."),
            )));
        }
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut ocupados = Ocupados::default();
        for p in self
            .repositorio
            .productos(&mut c, actor.empresa, self.reloj.hoy(), true)
            .await?
        {
            ocupados.anotar(&p);
        }
        let mut agregados = Agregados::default();
        for nuevo in nuevos {
            let datos = match DatosProducto::nuevos(
                &nuevo.nombre,
                &nuevo.pais,
                &nuevo.ids_dropi,
                None,
                None,
                true,
                &[],
            ) {
                Ok(datos) => datos,
                Err(errores) => {
                    let motivo = errores.into_iter().map(|e| e.mensaje).collect::<Vec<_>>();
                    agregados.omitir(nuevo.nombre, nuevo.pais, motivo.join(" "));
                    continue;
                }
            };
            if let Some(motivo) = ocupados.choque(&datos) {
                agregados.omitir(datos.nombre, datos.pais, motivo);
                continue;
            }
            let creado = self.registrar(&mut c, actor, &datos, ip).await?;
            ocupados.anotar(&creado);
            agregados.agregados.push(creado);
        }
        if !agregados.agregados.is_empty() {
            self.avisar_cambio(&mut c, actor).await?;
        }
        self.transacciones.confirmar(c).await?;
        Ok(agregados)
    }

    /// Crea el producto con sus IDs y precios, avisa a los pedidos y lo audita (sin confirmar).
    async fn registrar(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        datos: &DatosProducto,
        ip: IpAddr,
    ) -> Result<Producto, ErrorProductos> {
        let id = self
            .repositorio
            .crear_producto(c, actor.empresa, datos, actor.usuario)
            .await?;
        let creado = self.guardar_ids_y_precios(c, actor, id, datos).await?;
        self.avisar_catalogo(c, actor, &creado).await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "producto.creado", "producto", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(para_auditoria(&creado));
        self.auditar(c, entrada).await?;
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
