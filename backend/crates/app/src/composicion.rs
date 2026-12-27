//! Raíz de composición: el único lugar que conoce a todos los módulos. Construye los adaptadores
//! y se los entrega a cada módulo.

use std::path::PathBuf;
use std::sync::Arc;

use archivos::ModuloArchivos;
use auditoria::ModuloAuditoria;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use clientes::ModuloClientes;
use configuracion::ModuloConfiguracion;
use cortes::ModuloCortes;
use dropi::ModuloDropi;
use dropi::api::{Cifrador, ErrorCifrado};
use empresas::ModuloEmpresas;
use envios::ModuloEnvios;
use gestion::ModuloGestion;
use identidad::ModuloIdentidad;
use notificaciones::{CentralDeEventos, ModuloNotificaciones};
use nucleo::RelojSistema;
use pedidos::ModuloPedidos;
use plataforma::configuracion::{ConfiguracionApi, ConfiguracionDropi, Secreto};
use plataforma::http::OrigenesPermitidos;
use plataforma::limitador::Limitador;
use productos::ModuloProductos;
use reportes::ModuloReportes;
use sqlx::PgPool;

use crate::acceso::{EstadoAcceso, VENTANA_PUBLICA};
use crate::exportacion::Exportaciones;
use crate::operacion::Operacion;
use crate::reacciones::{
    AlCatalogarProductoApp, AlCrearEmpresaApp, DireccionesDePedidosApp, EquipoApp, TiendasApp,
};

#[derive(Debug, Clone)]
pub struct Composicion {
    pub pool: PgPool,
    pub origenes: OrigenesPermitidos,
    pub acceso: EstadoAcceso,
    pub envios: ModuloEnvios,
    pub productos: ModuloProductos,
    pub pedidos: ModuloPedidos,
    pub clientes: ModuloClientes,
    pub dropi: ModuloDropi,
    pub auditoria: ModuloAuditoria,
    pub identidad: ModuloIdentidad,
    pub empresas: ModuloEmpresas,
    pub configuracion: ModuloConfiguracion,
    pub notificaciones: ModuloNotificaciones,
    pub archivos: ModuloArchivos,
    pub gestion: ModuloGestion,
    pub reportes: ModuloReportes,
    pub cortes: ModuloCortes,
    /// OPS-03: respaldos, worker y empresas.
    pub operacion: Operacion,
    /// EMP-19 · La exportación de los datos de cada empresa.
    pub exportaciones: Exportaciones,
    pub https: bool,
    /// El frontend compilado, si está (en la imagen de Docker, `/app/web`).
    pub web: Option<PathBuf>,
}

impl Composicion {
    /// `central`: la central de cambios en vivo (en la API, `CentralDeEventos::iniciar`). Falla solo si la
    /// clave de los tokens de Dropi no sirve (la configuración ya la validó).
    pub fn nueva(
        pool: PgPool,
        configuracion: &ConfiguracionApi,
        central: CentralDeEventos,
    ) -> Result<Self, ErrorCifrado> {
        let identidad = ModuloIdentidad::nuevo(pool.clone());
        let empresas = modulo_empresas(pool.clone(), &identidad);
        let dropi = ModuloDropi::nuevo(
            pool.clone(),
            cifrador(&configuracion.dropi)?,
            Arc::new(RelojSistema),
        );
        // La clave de las firmas de los archivos se deriva de la de los tokens (ya validada).
        let secreto = STANDARD
            .decode(configuracion.dropi.clave_cifrado.exponer())
            .map_err(|_| ErrorCifrado::ClaveInvalida("NOTIASIS_CLAVE_CIFRADO"))?;
        let archivos =
            ModuloArchivos::nuevo(pool.clone(), configuracion.directorio_archivos.clone(), &secreto);
        let gestion = ModuloGestion::nuevo(pool.clone(), Arc::new(EquipoApp), archivos.enlaces());
        Ok(Self {
            origenes: OrigenesPermitidos::nuevos(configuracion.origenes_permitidos.clone()),
            acceso: EstadoAcceso {
                identidad: identidad.clone(),
                empresas: empresas.clone(),
                https: configuracion.usa_https(),
                confiar_proxy: configuracion.confiar_proxy,
                limite_publico: Arc::new(Limitador::nuevo(configuracion.limite_publico, VENTANA_PUBLICA)),
            },
            envios: ModuloEnvios::nuevo(pool.clone(), Arc::new(DireccionesDePedidosApp)),
            productos: ModuloProductos::nuevo(pool.clone(), Arc::new(AlCatalogarProductoApp)),
            pedidos: ModuloPedidos::nuevo(pool.clone()),
            clientes: ModuloClientes::nuevo(pool.clone(), Arc::new(EquipoApp)),
            dropi,
            auditoria: ModuloAuditoria::nuevo(pool.clone()),
            configuracion: ModuloConfiguracion::nuevo(pool.clone()),
            notificaciones: ModuloNotificaciones::nuevo(pool.clone(), central),
            archivos,
            gestion,
            reportes: ModuloReportes::nuevo(pool.clone(), Arc::new(EquipoApp), Arc::new(TiendasApp)),
            cortes: ModuloCortes::nuevo(pool.clone(), Arc::new(EquipoApp)),
            operacion: Operacion {
                pool: pool.clone(),
                estado_respaldos: configuracion.comun.estado_respaldos.clone(),
            },
            exportaciones: Exportaciones::nuevas(pool.clone(), configuracion.directorio_archivos.clone()),
            identidad,
            empresas,
            https: configuracion.usa_https(),
            web: crate::web::directorio(&configuracion.directorio_web),
            pool,
        })
    }
}

/// Las claves de los tokens de Dropi (ADR 0009): la actual y, mientras se rota, la anterior.
pub fn cifrador(dropi: &ConfiguracionDropi) -> Result<Arc<Cifrador>, ErrorCifrado> {
    Cifrador::nuevo(
        dropi.clave_cifrado.exponer(),
        dropi.clave_cifrado_version,
        dropi.clave_cifrado_anterior.as_ref().map(Secreto::exponer),
    )
    .map(Arc::new)
}

/// `empresas` con las reacciones de los demás módulos a sus hechos (al crear una empresa, `envios`
/// siembra sus ejemplos). Lo usan la API, la consola y las pruebas.
pub fn modulo_empresas(pool: PgPool, identidad: &ModuloIdentidad) -> ModuloEmpresas {
    ModuloEmpresas::nuevo(pool, identidad.cuentas(), Arc::new(AlCrearEmpresaApp))
}
