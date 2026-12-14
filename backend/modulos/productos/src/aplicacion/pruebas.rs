//! Casos de uso con dobles en memoria: permisos, vigencia de los precios, IDs de Dropi, proveedores,
//! concurrencia, auditoría y avisos en vivo. Lo que resuelve la base (la RLS, los nombres únicos, que
//! un error no deje nada guardado) lo prueban `crates/app/tests/productos.rs` y la matriz de acceso.

use std::cmp::Reverse;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::civil::{Date, date};
use jiff::{SignedDuration, Timestamp};
use notificaciones::api::NotificacionesEnMemoria;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, Reloj, SinTransaccion};

use super::puertos::*;
use super::{CasosDeUso, ErrorProductos, ProductoNuevo};
use crate::dominio::{DatosProducto, DatosProveedor, PrecioPorCantidad};

// ---------------------------------------------------------------------------------------------------
// Dobles
// ---------------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ProductoGuardado {
    empresa: IdEmpresa,
    id: i64,
    nombre: String,
    pais: String,
    especificaciones: Option<String>,
    proveedor: Option<i64>,
    activo: bool,
    version: i32,
}

/// Un precio con su vigencia `[desde, hasta)`, como un `daterange` de PostgreSQL.
#[derive(Debug, Clone)]
struct PrecioGuardado {
    empresa: IdEmpresa,
    producto: i64,
    cantidad: i16,
    precio: i64,
    desde: Date,
    hasta: Option<Date>,
}

impl PrecioGuardado {
    fn rige_en(&self, dia: Date) -> bool {
        self.desde <= dia && self.hasta.is_none_or(|hasta| dia < hasta)
    }
}

#[derive(Debug, Clone)]
struct ProveedorGuardado {
    empresa: IdEmpresa,
    id: i64,
    datos: DatosProveedor,
    version: i32,
}

/// Productos, IDs de Dropi, precios y proveedores en memoria. No revisa nombres únicos (lo hace un
/// índice de la base; lo prueba `crates/app/tests/productos.rs`).
#[derive(Debug, Default)]
struct Memoria {
    productos: Mutex<Vec<ProductoGuardado>>,
    /// (empresa, ID de Dropi, producto).
    ids: Mutex<Vec<(IdEmpresa, i64, i64)>>,
    precios: Mutex<Vec<PrecioGuardado>>,
    proveedores: Mutex<Vec<ProveedorGuardado>>,
    siguiente_id: Mutex<i64>,
}

impl Memoria {
    fn nuevo_id(&self) -> i64 {
        let mut siguiente = self.siguiente_id.lock().unwrap();
        *siguiente += 1;
        *siguiente
    }

    /// El producto como lo lee la base: IDs en orden y los precios que rigen `hoy`.
    fn armar(&self, p: &ProductoGuardado, hoy: Date) -> Producto {
        let mut ids_dropi: Vec<i64> = self
            .ids
            .lock()
            .unwrap()
            .iter()
            .filter(|(empresa, _, producto)| *empresa == p.empresa && *producto == p.id)
            .map(|(_, id, _)| *id)
            .collect();
        ids_dropi.sort_unstable();
        let mut precios: Vec<PrecioPorCantidad> = self
            .precios
            .lock()
            .unwrap()
            .iter()
            .filter(|x| x.empresa == p.empresa && x.producto == p.id && x.rige_en(hoy))
            .map(|x| PrecioPorCantidad {
                cantidad: x.cantidad,
                precio: x.precio,
            })
            .collect();
        precios.sort();
        let proveedor = p.proveedor.and_then(|id| {
            self.proveedores
                .lock()
                .unwrap()
                .iter()
                .find(|x| x.empresa == p.empresa && x.id == id)
                .map(|x| ProveedorResumen {
                    id: x.id,
                    nombre: x.datos.nombre.clone(),
                    id_externo: x.datos.id_externo.clone(),
                    ciudad_bodega: x.datos.ciudad_bodega.clone(),
                    activo: x.datos.activo,
                })
        });
        Producto {
            id: p.id,
            nombre: p.nombre.clone(),
            pais: p.pais.clone(),
            ids_dropi,
            especificaciones: p.especificaciones.clone(),
            proveedor,
            activo: p.activo,
            precios,
            version: p.version,
        }
    }

    fn leer_proveedor(&self, g: &ProveedorGuardado) -> Proveedor {
        let productos = self
            .productos
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.empresa == g.empresa && p.proveedor == Some(g.id))
            .count();
        Proveedor {
            id: g.id,
            nombre: g.datos.nombre.clone(),
            id_externo: g.datos.id_externo.clone(),
            ciudad_bodega: g.datos.ciudad_bodega.clone(),
            contacto: g.datos.contacto.clone(),
            notas: g.datos.notas.clone(),
            activo: g.datos.activo,
            version: g.version,
            productos: i64::try_from(productos).unwrap(),
        }
    }
}

#[async_trait]
impl RepositorioProductos<()> for Memoria {
    async fn productos(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        hoy: Date,
        incluir_inactivos: bool,
    ) -> Result<Vec<Producto>, ErrorPersistencia> {
        let guardados = self.productos.lock().unwrap().clone();
        let mut lista: Vec<Producto> = guardados
            .iter()
            .filter(|p| p.empresa == empresa && (p.activo || incluir_inactivos))
            .map(|p| self.armar(p, hoy))
            .collect();
        lista.sort_by_key(|p| p.nombre.to_lowercase());
        Ok(lista)
    }

    async fn producto(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        hoy: Date,
    ) -> Result<Option<Producto>, ErrorPersistencia> {
        let guardado = self
            .productos
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.empresa == empresa && p.id == id)
            .cloned();
        Ok(guardado.map(|p| self.armar(&p, hoy)))
    }

    async fn crear_producto(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        datos: &DatosProducto,
        _por: IdUsuario,
    ) -> Result<i64, ErrorPersistencia> {
        let id = self.nuevo_id();
        self.productos.lock().unwrap().push(ProductoGuardado {
            empresa,
            id,
            nombre: datos.nombre.clone(),
            pais: datos.pais.clone(),
            especificaciones: datos.especificaciones.clone(),
            proveedor: datos.proveedor,
            activo: datos.activo,
            version: 1,
        });
        Ok(id)
    }

    async fn editar_producto(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosProducto,
        _por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let mut productos = self.productos.lock().unwrap();
        let Some(p) = productos
            .iter_mut()
            .find(|p| p.empresa == empresa && p.id == id && p.version == version)
        else {
            return Ok(false);
        };
        p.nombre = datos.nombre.clone();
        p.pais = datos.pais.clone();
        p.especificaciones = datos.especificaciones.clone();
        p.proveedor = datos.proveedor;
        p.activo = datos.activo;
        p.version += 1;
        Ok(true)
    }

    async fn reemplazar_ids(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        producto: i64,
        ids: &[i64],
    ) -> Result<Vec<(i64, String)>, ErrorPersistencia> {
        // Como en la base: los IDs son del país del producto (el mismo número puede ser de otro país).
        let productos = self.productos.lock().unwrap();
        let pais_de = |id: i64| productos.iter().find(|p| p.id == id).map(|p| p.pais.clone());
        let pais = pais_de(producto);
        let mut guardados = self.ids.lock().unwrap();
        guardados.retain(|(e, _, p)| !(*e == empresa && *p == producto));
        let mut de_otro = Vec::new();
        for id in ids {
            match guardados
                .iter()
                .find(|(e, x, otro)| *e == empresa && x == id && pais_de(*otro) == pais)
            {
                Some((_, _, otro)) => de_otro.push((*id, *otro)),
                None => guardados.push((empresa, *id, producto)),
            }
        }
        drop(guardados);
        let nombre = |id: i64| productos.iter().find(|p| p.id == id).map(|p| p.nombre.clone());
        Ok(de_otro
            .into_iter()
            .map(|(id, otro)| (id, nombre(otro).unwrap()))
            .collect())
    }

    async fn reemplazar_precios(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        producto: i64,
        precios: &[PrecioPorCantidad],
        hoy: Date,
        _por: IdUsuario,
    ) -> Result<(), ErrorPersistencia> {
        let mut guardados = self.precios.lock().unwrap();
        let vigente = |g: &PrecioGuardado| g.empresa == empresa && g.producto == producto && g.rige_en(hoy);
        let sigue = |g: &PrecioGuardado| {
            precios
                .iter()
                .any(|n| n.cantidad == g.cantidad && n.precio == g.precio)
        };
        // Los mismos tres pasos que en PostgreSQL.
        guardados.retain(|g| !(vigente(g) && g.desde == hoy && !sigue(g)));
        for g in guardados.iter_mut().filter(|g| vigente(g) && !sigue(g)) {
            g.hasta = Some(hoy);
        }
        for n in precios {
            if !guardados.iter().any(|g| vigente(g) && g.cantidad == n.cantidad) {
                guardados.push(PrecioGuardado {
                    empresa,
                    producto,
                    cantidad: n.cantidad,
                    precio: n.precio,
                    desde: hoy,
                    hasta: None,
                });
            }
        }
        Ok(())
    }

    async fn historial_de_precios(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        producto: i64,
    ) -> Result<Vec<PrecioConVigencia>, ErrorPersistencia> {
        let mut lista: Vec<PrecioGuardado> = self
            .precios
            .lock()
            .unwrap()
            .iter()
            .filter(|g| g.empresa == empresa && g.producto == producto)
            .cloned()
            .collect();
        lista.sort_by_key(|g| (g.cantidad, Reverse(g.desde)));
        Ok(lista
            .into_iter()
            .map(|g| PrecioConVigencia {
                cantidad: g.cantidad,
                precio: g.precio,
                desde: g.desde,
                hasta: g.hasta.map(|h| h.yesterday().unwrap()),
            })
            .collect())
    }

    async fn proveedores(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        incluir_inactivos: bool,
    ) -> Result<Vec<Proveedor>, ErrorPersistencia> {
        let guardados = self.proveedores.lock().unwrap().clone();
        let mut lista: Vec<Proveedor> = guardados
            .iter()
            .filter(|g| g.empresa == empresa && (g.datos.activo || incluir_inactivos))
            .map(|g| self.leer_proveedor(g))
            .collect();
        lista.sort_by_key(|p| p.nombre.to_lowercase());
        Ok(lista)
    }

    async fn proveedor(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Proveedor>, ErrorPersistencia> {
        let guardado = self
            .proveedores
            .lock()
            .unwrap()
            .iter()
            .find(|g| g.empresa == empresa && g.id == id)
            .cloned();
        Ok(guardado.map(|g| self.leer_proveedor(&g)))
    }

    async fn crear_proveedor(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        datos: &DatosProveedor,
    ) -> Result<i64, ErrorPersistencia> {
        let id = self.nuevo_id();
        self.proveedores.lock().unwrap().push(ProveedorGuardado {
            empresa,
            id,
            datos: datos.clone(),
            version: 1,
        });
        Ok(id)
    }

    async fn editar_proveedor(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosProveedor,
    ) -> Result<bool, ErrorPersistencia> {
        let mut proveedores = self.proveedores.lock().unwrap();
        let Some(g) = proveedores
            .iter_mut()
            .find(|g| g.empresa == empresa && g.id == id && g.version == version)
        else {
            return Ok(false);
        };
        g.datos = datos.clone();
        g.version += 1;
        Ok(true)
    }
}

/// Reloj que las pruebas adelantan de a días.
#[derive(Debug)]
struct RelojAjustable(Mutex<Timestamp>);

impl RelojAjustable {
    fn pasar_dias(&self, dias: i64) {
        *self.0.lock().unwrap() += SignedDuration::from_hours(24 * dias);
    }
}

impl Reloj for RelojAjustable {
    fn ahora(&self) -> Timestamp {
        *self.0.lock().unwrap()
    }
}

// ---------------------------------------------------------------------------------------------------
// Entorno
// ---------------------------------------------------------------------------------------------------

/// Recuerda los productos que se avisaron a otros módulos.
#[derive(Debug, Default)]
struct Catalogados(Mutex<Vec<ProductoCatalogado>>);

#[async_trait]
impl AlCatalogarProducto<()> for Catalogados {
    async fn producto_catalogado(
        &self,
        _: &mut (),
        producto: ProductoCatalogado,
    ) -> Result<(), ErrorPersistencia> {
        self.0.lock().unwrap().push(producto);
        Ok(())
    }
}

struct Entorno {
    casos: CasosDeUso<()>,
    catalogados: Arc<Catalogados>,
    reloj: Arc<RelojAjustable>,
    auditoria: Arc<AuditoriaEnMemoria>,
    notificaciones: Arc<NotificacionesEnMemoria>,
}

/// Las pruebas empiezan el 1 de diciembre de 2026 a mediodía en Bogotá.
fn entorno() -> Entorno {
    let memoria = Arc::new(Memoria::default());
    let reloj = Arc::new(RelojAjustable(Mutex::new(
        "2026-12-01T17:00:00Z".parse().unwrap(),
    )));
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let notificaciones = Arc::new(NotificacionesEnMemoria::default());
    let catalogados = Arc::new(Catalogados::default());
    let casos = CasosDeUso {
        transacciones: Arc::new(SinTransaccion),
        repositorio: memoria,
        auditoria: auditoria.clone(),
        eventos: notificaciones.clone(),
        reloj: reloj.clone(),
        al_catalogar: catalogados.clone(),
    };
    Entorno {
        casos,
        catalogados,
        reloj,
        auditoria,
        notificaciones,
    }
}

fn ip() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

fn administrador(empresa: i64) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(empresa),
        IdUsuario::nuevo(10 + empresa),
        Rol::Administrador,
        true,
        [],
    )
}

fn confirmador(permisos: impl IntoIterator<Item = Permiso>) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(1),
        IdUsuario::nuevo(20),
        Rol::Confirmador,
        false,
        permisos,
    )
}

fn precio(cantidad: i16, precio: i64) -> PrecioPorCantidad {
    PrecioPorCantidad { cantidad, precio }
}

fn producto(nombre: &str, ids: &[i64], precios: &[PrecioPorCantidad]) -> DatosProducto {
    DatosProducto::nuevos(nombre, "CO", ids, None, None, true, precios).unwrap()
}

fn proveedor(nombre: &str) -> DatosProveedor {
    DatosProveedor::nuevos(nombre, None, Some("Bogotá"), None, None, true).unwrap()
}

fn vigencia(cantidad: i16, precio: i64, desde: Date, hasta: Option<Date>) -> PrecioConVigencia {
    PrecioConVigencia {
        cantidad,
        precio,
        desde,
        hasta,
    }
}

fn campos(error: &ErrorProductos) -> Vec<(String, String)> {
    match error {
        ErrorProductos::Datos(errores) => errores
            .iter()
            .map(|e| (e.campo.clone(), e.mensaje.clone()))
            .collect(),
        otro => panic!("se esperaban errores de datos: {otro:?}"),
    }
}

fn nombres(productos: Vec<Producto>) -> Vec<String> {
    productos.into_iter().map(|p| p.nombre).collect()
}

// ---------------------------------------------------------------------------------------------------
// Permisos
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn ver_productos_pide_gestionar_pedidos_o_gestionar_productos() {
    let e = entorno();
    let sin_permisos = confirmador([]);
    assert!(matches!(
        e.casos.productos(&sin_permisos, false).await,
        Err(ErrorProductos::SinPermiso)
    ));
    assert!(matches!(
        e.casos.historial_de_precios(&sin_permisos, 1).await,
        Err(ErrorProductos::SinPermiso)
    ));
    for permiso in [Permiso::GestionarPedidos, Permiso::GestionarProductos] {
        e.casos.productos(&confirmador([permiso]), false).await.unwrap();
    }
}

#[tokio::test]
async fn cambiar_productos_y_ver_proveedores_pide_gestionar_productos() {
    let e = entorno();
    let admin = administrador(1);
    let gorra = e
        .casos
        .crear_producto(&admin, producto("Gorra", &[], &[]), ip())
        .await
        .unwrap();
    let bodega = e
        .casos
        .crear_proveedor(&admin, proveedor("Bodega Central"), ip())
        .await
        .unwrap();
    let auditadas = e.auditoria.acciones().len();
    let quien_confirma = confirmador([Permiso::GestionarPedidos]);
    let errores = [
        e.casos
            .crear_producto(&quien_confirma, producto("Reloj", &[], &[]), ip())
            .await
            .err(),
        e.casos
            .editar_producto(
                &quien_confirma,
                gorra.id,
                gorra.version,
                producto("Gorra roja", &[], &[]),
                ip(),
            )
            .await
            .err(),
        e.casos.proveedores(&quien_confirma, false).await.err(),
        e.casos
            .crear_proveedor(&quien_confirma, proveedor("Otra"), ip())
            .await
            .err(),
        e.casos
            .editar_proveedor(
                &quien_confirma,
                bodega.id,
                bodega.version,
                proveedor("Otra"),
                ip(),
            )
            .await
            .err(),
    ];
    for error in errores {
        assert!(matches!(error, Some(ErrorProductos::SinPermiso)), "{error:?}");
    }
    assert_eq!(e.auditoria.acciones().len(), auditadas, "nada se auditó");
    assert_eq!(e.casos.productos(&admin, false).await.unwrap(), [gorra]);
}

#[tokio::test]
async fn los_desactivados_solo_los_ve_quien_gestiona_productos() {
    let e = entorno();
    let admin = administrador(1);
    for (nombre, activo) in [("Reloj", false), ("Gorra", true)] {
        let datos = DatosProducto {
            activo,
            ..producto(nombre, &[], &[])
        };
        e.casos.crear_producto(&admin, datos, ip()).await.unwrap();
    }
    assert_eq!(
        nombres(e.casos.productos(&admin, false).await.unwrap()),
        ["Gorra"]
    );
    assert_eq!(
        nombres(e.casos.productos(&admin, true).await.unwrap()),
        ["Gorra", "Reloj"]
    );
    let quien_confirma = confirmador([Permiso::GestionarPedidos]);
    assert_eq!(
        nombres(e.casos.productos(&quien_confirma, true).await.unwrap()),
        ["Gorra"],
        "pedir los desactivados no basta"
    );
}

// ---------------------------------------------------------------------------------------------------
// Productos (PRO-01, PRO-02)
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn crear_un_producto_guarda_sus_ids_y_precios_y_queda_auditado() {
    let e = entorno();
    let admin = administrador(1);
    let bodega = e
        .casos
        .crear_proveedor(&admin, proveedor("Bodega Central"), ip())
        .await
        .unwrap();
    let datos = DatosProducto {
        proveedor: Some(bodega.id),
        ..producto(
            "Reloj Cayenne",
            &[67890, 12345],
            &[precio(2, 99_000), precio(1, 59_900)],
        )
    };
    let creado = e.casos.crear_producto(&admin, datos, ip()).await.unwrap();
    assert_eq!(creado.ids_dropi, [12345, 67890]);
    assert_eq!(creado.precios, [precio(1, 59_900), precio(2, 99_000)]);
    assert_eq!(
        creado.proveedor,
        Some(ProveedorResumen {
            id: bodega.id,
            nombre: "Bodega Central".into(),
            id_externo: None,
            ciudad_bodega: Some("Bogotá".into()),
            activo: true,
        })
    );
    assert_eq!(creado.version, 1);
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!((entrada.accion, entrada.entidad), ("producto.creado", "producto"));
    assert_eq!(entrada.entidad_id, creado.id.to_string());
    assert_eq!(entrada.empresa, Some(admin.empresa));
    assert_eq!(entrada.usuario, Some(admin.usuario));
    let despues = entrada.despues.unwrap();
    assert_eq!(despues["proveedor"], "Bodega Central");
    assert_eq!(despues["ids_dropi"][0], 12345);
    assert_eq!(despues["precios"][1]["precio"], 99_000);
    assert_eq!(e.notificaciones.temas(), ["productos", "productos"]);
    let quien_confirma = confirmador([Permiso::GestionarPedidos]);
    assert_eq!(e.casos.productos(&quien_confirma, false).await.unwrap(), [creado]);
    assert_eq!(e.casos.proveedores(&admin, false).await.unwrap()[0].productos, 1);
}

#[tokio::test]
async fn un_id_de_dropi_es_de_un_solo_producto_de_la_empresa() {
    let e = entorno();
    let admin = administrador(1);
    let gorra = e
        .casos
        .crear_producto(&admin, producto("Gorra", &[123], &[]), ip())
        .await
        .unwrap();
    let error = e
        .casos
        .crear_producto(&admin, producto("Reloj", &[456, 123], &[]), ip())
        .await
        .unwrap_err();
    assert!(
        matches!(&error, ErrorProductos::IdsDeOtroProducto(ids) if ids == &[(123, "Gorra".to_string())]),
        "{error:?}"
    );
    // Sus propios IDs no son «de otro producto».
    let editada = e
        .casos
        .editar_producto(
            &admin,
            gorra.id,
            gorra.version,
            producto("Gorra", &[789, 123], &[]),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(editada.ids_dropi, [123, 789]);
    // Cada país de Dropi tiene su catálogo: el mismo número puede ser otro producto en Guatemala.
    let de_guatemala = e
        .casos
        .crear_producto(
            &admin,
            DatosProducto::nuevos("Gorra", "GT", &[123], None, None, true, &[]).unwrap(),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(
        (de_guatemala.pais.as_str(), de_guatemala.ids_dropi.as_slice()),
        ("GT", &[123][..])
    );
    // El catálogo de Dropi es uno solo: otra empresa puede vender el mismo producto.
    let ajena = e
        .casos
        .crear_producto(&administrador(2), producto("Gorra", &[123], &[]), ip())
        .await
        .unwrap();
    assert_eq!(ajena.ids_dropi, [123]);
}

fn nuevo(nombre: &str, pais: &str, ids: &[i64]) -> ProductoNuevo {
    ProductoNuevo {
        nombre: nombre.into(),
        pais: pais.into(),
        ids_dropi: ids.to_vec(),
    }
}

#[tokio::test]
async fn agregar_varios_crea_los_que_faltan_y_omite_los_que_ya_estan_con_su_motivo() {
    let e = entorno();
    let admin = administrador(1);
    e.casos
        .crear_producto(&admin, producto("Reloj Cayenne", &[12345], &[]), ip())
        .await
        .unwrap();
    let gorra = DatosProducto {
        activo: false,
        ..producto("Gorra Vieja", &[], &[])
    };
    e.casos.crear_producto(&admin, gorra, ip()).await.unwrap();
    let antes = (e.auditoria.entradas().len(), e.notificaciones.temas().len());

    let lote = e
        .casos
        .agregar_productos(
            &admin,
            vec![
                nuevo("Crema facial nocturna", "CO", &[2240718, 2240719]),
                nuevo("  reloj CAYENNE ", "CO", &[]),
                nuevo("Gorra vieja", "CO", &[]),
                nuevo("Sérum", "CO", &[777, 12345]),
                nuevo("Crema Facial Nocturna", "CO", &[999]),
                nuevo("x", "CO", &[]),
                nuevo("Reloj Cayenne", "GT", &[12345]),
            ],
            ip(),
        )
        .await
        .unwrap();

    let agregados: Vec<_> = lote
        .agregados
        .iter()
        .map(|p| {
            (
                p.nombre.as_str(),
                p.pais.as_str(),
                p.ids_dropi.as_slice(),
                p.precios.len(),
            )
        })
        .collect();
    assert_eq!(
        agregados,
        [
            ("Crema facial nocturna", "CO", &[2240718, 2240719][..], 0),
            ("Reloj Cayenne", "GT", &[12345][..], 0),
        ]
    );
    let omitidos: Vec<_> = lote
        .omitidos
        .iter()
        .map(|o| (o.nombre.as_str(), o.motivo.as_str()))
        .collect();
    assert_eq!(
        omitidos,
        [
            ("reloj CAYENNE", "Ya está en el catálogo como «Reloj Cayenne»."),
            // Los desactivados también cuentan: se reactivan editándolos.
            ("Gorra vieja", "Ya está en el catálogo como «Gorra Vieja»."),
            (
                "Sérum",
                "Estos IDs de Dropi ya son de otro producto: 12345 (Reloj Cayenne)."
            ),
            // Lo que se acaba de agregar también.
            (
                "Crema Facial Nocturna",
                "Ya está en el catálogo como «Crema facial nocturna»."
            ),
            (
                "x",
                "Escribe el nombre exacto como sale en Dropi (de 2 a 200 caracteres)."
            ),
        ]
    );
    // Cada uno con su auditoría y su aviso a los pedidos; las pantallas recargan una sola vez.
    let entradas = e.auditoria.entradas();
    let nuevas: Vec<_> = entradas[antes.0..].iter().map(|x| x.accion).collect();
    assert_eq!(nuevas, ["producto.creado", "producto.creado"]);
    let avisados: Vec<_> = e.catalogados.0.lock().unwrap()[2..]
        .iter()
        .map(|p| (p.nombre.clone(), p.pais.clone()))
        .collect();
    assert_eq!(
        avisados,
        [
            ("Crema facial nocturna".to_string(), "CO".to_string()),
            ("Reloj Cayenne".to_string(), "GT".to_string())
        ]
    );
    assert_eq!(e.notificaciones.temas().len(), antes.1 + 1);

    // Si no se agrega ninguno, nadie recarga.
    let nada = e
        .casos
        .agregar_productos(&admin, vec![nuevo("Reloj Cayenne", "CO", &[])], ip())
        .await
        .unwrap();
    assert!(nada.agregados.is_empty());
    assert_eq!(e.notificaciones.temas().len(), antes.1 + 1);
}

#[tokio::test]
async fn agregar_varios_pide_gestionar_productos_y_de_1_a_300() {
    let e = entorno();
    let quien_confirma = confirmador([Permiso::GestionarPedidos]);
    let error = e
        .casos
        .agregar_productos(&quien_confirma, vec![nuevo("Gorra", "CO", &[])], ip())
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorProductos::SinPermiso), "{error:?}");
    let admin = administrador(1);
    for cuantos in [0, 301] {
        let nuevos = (0..cuantos)
            .map(|i| nuevo(&format!("Producto {i}"), "CO", &[]))
            .collect();
        let error = e.casos.agregar_productos(&admin, nuevos, ip()).await.unwrap_err();
        assert_eq!(
            campos(&error),
            [(
                "productos".to_string(),
                "Agrega de 1 a 300 productos a la vez.".to_string()
            )]
        );
    }
    assert!(e.casos.productos(&admin, true).await.unwrap().is_empty());
}

#[tokio::test]
async fn editar_con_una_version_vieja_es_un_conflicto_y_no_cambia_nada() {
    let e = entorno();
    let admin = administrador(1);
    let gorra = e
        .casos
        .crear_producto(&admin, producto("Gorra", &[1], &[precio(1, 30_000)]), ip())
        .await
        .unwrap();
    let editada = e
        .casos
        .editar_producto(
            &admin,
            gorra.id,
            gorra.version,
            producto("Gorra negra", &[1], &[precio(1, 30_000)]),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(editada.version, 2);
    let tarde = e
        .casos
        .editar_producto(
            &admin,
            gorra.id,
            gorra.version,
            producto("Gorra roja", &[2], &[precio(1, 35_000)]),
            ip(),
        )
        .await;
    assert!(matches!(tarde, Err(ErrorProductos::Cambiado)), "{tarde:?}");
    assert_eq!(
        e.casos.productos(&admin, false).await.unwrap(),
        [editada],
        "ni los IDs ni los precios cambian"
    );
    assert_eq!(e.auditoria.acciones(), ["producto.creado", "producto.editado"]);
}

#[tokio::test]
async fn un_producto_de_otra_empresa_no_existe_para_ella() {
    let e = entorno();
    let gorra = e
        .casos
        .crear_producto(
            &administrador(1),
            producto("Gorra", &[], &[precio(1, 30_000)]),
            ip(),
        )
        .await
        .unwrap();
    let otra = administrador(2);
    let editar = e
        .casos
        .editar_producto(&otra, gorra.id, gorra.version, producto("Mía", &[], &[]), ip())
        .await;
    assert!(matches!(editar, Err(ErrorProductos::ProductoNoEncontrado)));
    assert!(matches!(
        e.casos.historial_de_precios(&otra, gorra.id).await,
        Err(ErrorProductos::ProductoNoEncontrado)
    ));
    assert!(e.casos.productos(&otra, true).await.unwrap().is_empty());
}

#[tokio::test]
async fn desactivar_un_producto_queda_auditado_como_tal() {
    let e = entorno();
    let admin = administrador(1);
    let gorra = e
        .casos
        .crear_producto(&admin, producto("Gorra", &[], &[]), ip())
        .await
        .unwrap();
    let desactivar = DatosProducto {
        activo: false,
        ..producto("Gorra", &[], &[])
    };
    let desactivada = e
        .casos
        .editar_producto(&admin, gorra.id, gorra.version, desactivar, ip())
        .await
        .unwrap();
    assert!(!desactivada.activo);
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(entrada.accion, "producto.desactivado");
    assert_eq!(entrada.antes.unwrap()["activo"], true);
    assert_eq!(entrada.despues.unwrap()["activo"], false);
    // Volver a activarlo es una edición.
    e.casos
        .editar_producto(
            &admin,
            gorra.id,
            desactivada.version,
            producto("Gorra", &[], &[]),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(
        e.auditoria.acciones(),
        ["producto.creado", "producto.desactivado", "producto.editado"]
    );
}

#[tokio::test]
async fn el_proveedor_elegido_es_de_la_empresa_y_esta_activo() {
    let e = entorno();
    let admin = administrador(1);
    let con = |nombre: &str, proveedor: i64| DatosProducto {
        proveedor: Some(proveedor),
        ..producto(nombre, &[], &[])
    };
    let ajeno = e
        .casos
        .crear_proveedor(&administrador(2), proveedor("Ajeno"), ip())
        .await
        .unwrap();
    for no_existe in [999, ajeno.id] {
        let error = e
            .casos
            .crear_producto(&admin, con("Gorra", no_existe), ip())
            .await
            .unwrap_err();
        assert_eq!(
            campos(&error),
            [("proveedor_id".into(), "Ese proveedor no existe.".into())]
        );
    }
    let bodega = e
        .casos
        .crear_proveedor(&admin, proveedor("Bodega Central"), ip())
        .await
        .unwrap();
    let gorra = e
        .casos
        .crear_producto(&admin, con("Gorra", bodega.id), ip())
        .await
        .unwrap();
    let desactivar = DatosProveedor {
        activo: false,
        ..proveedor("Bodega Central")
    };
    e.casos
        .editar_proveedor(&admin, bodega.id, bodega.version, desactivar, ip())
        .await
        .unwrap();
    let error = e
        .casos
        .crear_producto(&admin, con("Reloj", bodega.id), ip())
        .await
        .unwrap_err();
    assert_eq!(
        campos(&error),
        [(
            "proveedor_id".into(),
            "Ese proveedor está desactivado. Elige otro.".into()
        )]
    );
    // El producto que ya lo tenía se sigue editando sin cambiarlo.
    let editada = e
        .casos
        .editar_producto(
            &admin,
            gorra.id,
            gorra.version,
            con("Gorra negra", bodega.id),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(
        editada.proveedor.map(|p| (p.id, p.activo)),
        Some((bodega.id, false))
    );
}

// ---------------------------------------------------------------------------------------------------
// Precios con vigencia (PRO-03)
// ---------------------------------------------------------------------------------------------------

const PRIMER_DIA: Date = date(2026, 12, 1);

#[tokio::test]
async fn un_precio_que_cambia_rige_desde_hoy_y_el_anterior_termina_ayer() {
    let e = entorno();
    let admin = administrador(1);
    let reloj = e
        .casos
        .crear_producto(
            &admin,
            producto("Reloj", &[], &[precio(1, 59_900), precio(2, 99_000)]),
            ip(),
        )
        .await
        .unwrap();
    e.reloj.pasar_dias(3);
    let nuevos = [precio(1, 64_900), precio(2, 99_000), precio(3, 129_000)];
    let editado = e
        .casos
        .editar_producto(
            &admin,
            reloj.id,
            reloj.version,
            producto("Reloj", &[], &nuevos),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(editado.precios, nuevos);
    let hoy = date(2026, 12, 4);
    assert_eq!(
        e.casos.historial_de_precios(&admin, reloj.id).await.unwrap(),
        [
            vigencia(1, 64_900, hoy, None),
            vigencia(1, 59_900, PRIMER_DIA, Some(date(2026, 12, 3))),
            vigencia(2, 99_000, PRIMER_DIA, None),
            vigencia(3, 129_000, hoy, None),
        ],
        "el que no cambia conserva su fecha"
    );
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(entrada.antes.unwrap()["precios"][0]["precio"], 59_900);
    assert_eq!(entrada.despues.unwrap()["precios"][0]["precio"], 64_900);
    // Quien confirma ve el historial (para revisar pedidos viejos).
    let quien_confirma = confirmador([Permiso::GestionarPedidos]);
    assert_eq!(
        e.casos
            .historial_de_precios(&quien_confirma, reloj.id)
            .await
            .unwrap()
            .len(),
        4
    );
}

#[tokio::test]
async fn corregir_un_precio_el_mismo_dia_no_deja_historial() {
    let e = entorno();
    let admin = administrador(1);
    let reloj = e
        .casos
        .crear_producto(&admin, producto("Reloj", &[], &[precio(1, 59_900)]), ip())
        .await
        .unwrap();
    e.reloj.pasar_dias(1);
    let editar = |version: i32, precios: &[PrecioPorCantidad]| {
        e.casos
            .editar_producto(&admin, reloj.id, version, producto("Reloj", &[], precios), ip())
    };
    let errado = editar(reloj.version, &[precio(1, 6_490), precio(2, 99_000)])
        .await
        .unwrap();
    // El mismo día: se corrige el x1 y se quita el x2 que se agregó hoy.
    let corregido = editar(errado.version, &[precio(1, 64_900)]).await.unwrap();
    assert_eq!(corregido.precios, [precio(1, 64_900)]);
    assert_eq!(
        e.casos.historial_de_precios(&admin, reloj.id).await.unwrap(),
        [
            vigencia(1, 64_900, date(2026, 12, 2), None),
            vigencia(1, 59_900, PRIMER_DIA, Some(PRIMER_DIA)),
        ]
    );
}

#[tokio::test]
async fn quitar_un_precio_lo_termina_ayer() {
    let e = entorno();
    let admin = administrador(1);
    let reloj = e
        .casos
        .crear_producto(
            &admin,
            producto("Reloj", &[], &[precio(1, 59_900), precio(2, 99_000)]),
            ip(),
        )
        .await
        .unwrap();
    e.reloj.pasar_dias(5);
    let editado = e
        .casos
        .editar_producto(
            &admin,
            reloj.id,
            reloj.version,
            producto("Reloj", &[], &[precio(1, 59_900)]),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(editado.precios, [precio(1, 59_900)]);
    assert_eq!(
        e.casos.historial_de_precios(&admin, reloj.id).await.unwrap(),
        [
            vigencia(1, 59_900, PRIMER_DIA, None),
            vigencia(2, 99_000, PRIMER_DIA, Some(date(2026, 12, 5))),
        ]
    );
}

// ---------------------------------------------------------------------------------------------------
// Proveedores (PRO-05)
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn crear_editar_y_desactivar_un_proveedor_queda_auditado() {
    let e = entorno();
    let admin = administrador(1);
    let bodega = e
        .casos
        .crear_proveedor(&admin, proveedor("Bodega Central"), ip())
        .await
        .unwrap();
    assert_eq!((bodega.version, bodega.productos), (1, 0));
    let con_contacto = DatosProveedor {
        contacto: Some("Laura, de la bodega".into()),
        ..proveedor("Bodega Central")
    };
    let editada = e
        .casos
        .editar_proveedor(&admin, bodega.id, bodega.version, con_contacto, ip())
        .await
        .unwrap();
    assert_eq!(editada.contacto.as_deref(), Some("Laura, de la bodega"));
    let desactivar = DatosProveedor {
        activo: false,
        ..proveedor("Bodega Central")
    };
    let desactivada = e
        .casos
        .editar_proveedor(&admin, bodega.id, editada.version, desactivar.clone(), ip())
        .await
        .unwrap();
    assert_eq!(
        e.auditoria.acciones(),
        ["proveedor.creado", "proveedor.editado", "proveedor.desactivado"]
    );
    assert_eq!(e.notificaciones.temas(), ["productos"; 3]);
    let entrada = e.auditoria.entradas().pop().unwrap();
    assert_eq!(entrada.antes.unwrap()["contacto"], "Laura, de la bodega");
    let tarde = e
        .casos
        .editar_proveedor(&admin, bodega.id, bodega.version, desactivar.clone(), ip())
        .await;
    assert!(matches!(tarde, Err(ErrorProductos::Cambiado)), "{tarde:?}");
    let no_existe = e
        .casos
        .editar_proveedor(&admin, 999, 1, desactivar.clone(), ip())
        .await;
    assert!(matches!(no_existe, Err(ErrorProductos::ProveedorNoEncontrado)));
    let ajeno = e
        .casos
        .editar_proveedor(
            &administrador(2),
            bodega.id,
            desactivada.version,
            desactivar,
            ip(),
        )
        .await;
    assert!(matches!(ajeno, Err(ErrorProductos::ProveedorNoEncontrado)));
    assert!(e.casos.proveedores(&admin, false).await.unwrap().is_empty());
    assert_eq!(e.casos.proveedores(&admin, true).await.unwrap(), [desactivada]);
}

#[tokio::test]
async fn crear_o_editar_un_producto_avisa_a_los_pedidos_con_sus_ids_y_su_nombre() {
    let e = entorno();
    let admin = administrador(1);
    let gorra = e
        .casos
        .crear_producto(&admin, producto("Gorra", &[7, 3], &[precio(1, 30_000)]), ip())
        .await
        .unwrap();
    let avisado = |nombre: &str, ids: &[i64]| ProductoCatalogado {
        empresa: IdEmpresa::nuevo(1),
        id: gorra.id,
        nombre: nombre.into(),
        pais: "CO".into(),
        ids_dropi: ids.to_vec(),
    };
    assert_eq!(*e.catalogados.0.lock().unwrap(), [avisado("Gorra", &[3, 7])]);

    let vieja = e
        .casos
        .editar_producto(
            &admin,
            gorra.id,
            99,
            producto("Gorra roja", &[3], &[precio(1, 30_000)]),
            ip(),
        )
        .await;
    assert!(matches!(vieja, Err(ErrorProductos::Cambiado)));
    assert_eq!(
        e.catalogados.0.lock().unwrap().len(),
        1,
        "una edición rechazada no avisa"
    );

    e.casos
        .editar_producto(
            &admin,
            gorra.id,
            1,
            producto("Gorra roja", &[3], &[precio(1, 30_000)]),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(
        e.catalogados.0.lock().unwrap().last(),
        Some(&avisado("Gorra roja", &[3]))
    );
}
