//! Reacciones entre módulos (plan §4.4): lo que hace un módulo cuando otro registra un hecho, en la
//! misma transacción. Las conecta `app` porque es el único que conoce a todos; así ningún módulo de
//! negocio depende de otro.

use std::collections::HashMap;

use async_trait::async_trait;
use dropi::api::DirectorioDeEmpresas;
use empresas::api::AlCrearEmpresa;
use envios::api::{DireccionDePedidos, DireccionesDePedidos};
use gestion::api::Equipo;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use pedidos::api::{AlCambiarEstado, SalidaDePendiente};
use plataforma::base_datos::UnidadDeTrabajo;
use productos::api::{AlCatalogarProducto, ProductoCatalogado};
use reportes::api::{Tienda, Tiendas};

/// `EmpresaCreada`: si se pidieron, `envios` siembra las transportadoras, recomendaciones y oficinas de ejemplo
/// (ENV-07); `pedidos` siempre siembra los motivos de novedad (NOV-01) y `cortes` las horas de omisión de los cortes
/// (CFG-02).
#[derive(Debug, Clone, Copy, Default)]
pub struct AlCrearEmpresaApp;

#[async_trait]
impl AlCrearEmpresa<UnidadDeTrabajo> for AlCrearEmpresaApp {
    async fn empresa_creada(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        con_ejemplos: bool,
    ) -> Result<(), ErrorPersistencia> {
        if con_ejemplos {
            envios::api::sembrar_ejemplos(c, empresa).await?;
        }
        // NOV-01 · Los motivos de novedad de siempre (la empresa los ajusta después).
        pedidos::api::sembrar_motivos_de_novedad(c, empresa).await?;
        cortes::api::sembrar_horas(c, empresa).await
    }
}

/// ENV-09 · `envios` cuenta los usos de sus oficinas y propone otras con las direcciones de los pedidos guardados
/// (`pedidos` depende de `envios`: por eso se las entrega `app`).
#[derive(Debug, Clone, Copy, Default)]
pub struct DireccionesDePedidosApp;

#[async_trait]
impl DireccionesDePedidos<UnidadDeTrabajo> for DireccionesDePedidosApp {
    async fn direcciones(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        frases: &[String],
    ) -> Result<Vec<DireccionDePedidos>, ErrorPersistencia> {
        Ok(pedidos::api::direcciones_con(c, empresa, frases)
            .await?
            .into_iter()
            .map(|d| DireccionDePedidos {
                direccion: d.direccion,
                departamento: d.departamento,
                ciudad: d.ciudad,
                municipio: d.municipio,
                transportadora: d.transportadora,
                pedidos: d.pedidos,
                ultimo: d.ultimo,
            })
            .collect())
    }
}

/// `ProductoCatalogado`: `pedidos` vuelve a relacionar las líneas de los pedidos con el producto (PED-08):
/// las que traen uno de sus IDs de Dropi o se llaman como él.
#[derive(Debug, Clone, Copy, Default)]
pub struct AlCatalogarProductoApp;

#[async_trait]
impl AlCatalogarProducto<UnidadDeTrabajo> for AlCatalogarProductoApp {
    async fn producto_catalogado(
        &self,
        c: &mut UnidadDeTrabajo,
        producto: ProductoCatalogado,
    ) -> Result<(), ErrorPersistencia> {
        pedidos::api::relacionar_producto(
            c,
            producto.empresa,
            producto.id,
            &producto.pais,
            &producto.nombre,
            &producto.ids_dropi,
        )
        .await
        .map(|_| ())
    }
}

/// Lo que `dropi` necesita saber de las empresas: a quién avisar de una cuenta pausada o un token rechazado
/// (DRO-11) y cuáles están activas (las demás no se sincronizan).
#[derive(Debug, Clone, Copy, Default)]
pub struct DirectorioDeEmpresasApp;

#[async_trait]
impl DirectorioDeEmpresas for DirectorioDeEmpresasApp {
    async fn administradores(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        empresas::api::administradores(c, empresa).await
    }

    async fn activas(&self, c: &mut UnidadDeTrabajo) -> Result<Vec<IdEmpresa>, ErrorPersistencia> {
        empresas::api::activas(c).await
    }
}

/// `EstadoPedidoCambiado` (salidas de pendiente): `gestion` atribuye cada salida a quien marcó el pedido, o la
/// deja sin marcar (GES-08), en la transacción de la sincronización.
#[derive(Debug, Clone, Copy, Default)]
pub struct AlCambiarEstadoApp;

#[async_trait]
impl AlCambiarEstado for AlCambiarEstadoApp {
    async fn salieron_de_pendiente(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        salidas: &[SalidaDePendiente],
    ) -> Result<(), ErrorPersistencia> {
        gestion::api::atribuir(c, empresa, salidas).await
    }
}

/// Lo que `gestion`, `reportes`, `cortes` y `clientes` necesitan saber de las personas de la empresa, por la API
/// de `empresas`.
#[derive(Debug, Clone, Copy, Default)]
pub struct EquipoApp;

#[async_trait]
impl Equipo<UnidadDeTrabajo> for EquipoApp {
    async fn nombres(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia> {
        empresas::api::nombres(c, empresa, usuarios).await
    }

    async fn quienes_gestionan(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia> {
        empresas::api::quienes_gestionan(c, empresa).await
    }

    async fn nombre_de_la_empresa(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<String, ErrorPersistencia> {
        empresas::api::nombre(c, empresa).await
    }
}

#[async_trait]
impl reportes::api::Equipo<UnidadDeTrabajo> for EquipoApp {
    async fn nombres(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia> {
        empresas::api::nombres(c, empresa, usuarios).await
    }

    async fn quienes_gestionan(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia> {
        empresas::api::quienes_gestionan(c, empresa).await
    }
}

/// Las tiendas de la empresa para `reportes` (CAJ-01, CAJ-05, LOG-05): las fuentes de `pedidos` con la moneda de su país y
/// desde qué día están todos sus pedidos, por la API de `dropi`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TiendasApp;

#[async_trait]
impl Tiendas<UnidadDeTrabajo> for TiendasApp {
    async fn tiendas(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<Tienda>, ErrorPersistencia> {
        let monedas = dropi::api::monedas(c).await?;
        let completas_desde = dropi::api::completas_desde(c, empresa).await?;
        pedidos::api::fuentes(c, empresa)
            .await?
            .into_iter()
            .map(|f| {
                let moneda = monedas.get(&f.pais).cloned().ok_or_else(|| {
                    ErrorPersistencia::Otro(format!("el país {} de una tienda no tiene moneda", f.pais))
                })?;
                Ok(Tienda {
                    id: f.id,
                    nombre: f.nombre,
                    moneda,
                    completa_desde: completas_desde.get(&f.id).copied(),
                })
            })
            .collect()
    }
}

#[async_trait]
impl cortes::api::Equipo<UnidadDeTrabajo> for EquipoApp {
    async fn nombres(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia> {
        empresas::api::nombres(c, empresa, usuarios).await
    }

    async fn quienes_gestionan(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia> {
        empresas::api::quienes_gestionan(c, empresa).await
    }
}

#[async_trait]
impl clientes::api::Equipo<UnidadDeTrabajo> for EquipoApp {
    async fn nombres(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia> {
        empresas::api::nombres(c, empresa, usuarios).await
    }
}
