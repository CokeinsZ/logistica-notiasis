//! Casos de uso: subir un comprobante (quien gestiona pedidos) y descargarlo con un enlace firmado.
//!
//! - El contenido se escribe primero en el disco y luego se anota en la base; si la base falla, se borra.
//! - El enlace de descarga lleva la empresa, el archivo, hasta cuándo sirve (una hora) y la firma: sirve en
//!   un `<img src>` o al abrir el PDF, sin cabeceras. Quien no tiene el enlace no ve nada.

#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;

use std::fmt;
use std::sync::Arc;

use contratos::acceso::{ActorDeEmpresa, Permiso};
use nucleo::{
    Alcance, Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia, IdEmpresa, Reloj, Transacciones,
};
use sha2::{Digest, Sha256};

use self::puertos::{Almacen, Archivo, Firmas, NuevoArchivo, RepositorioArchivos};
use crate::dominio::{ArchivoInvalido, nombre_para_mostrar, tipo_de};

/// Cuánto sirve un enlace de descarga.
pub(crate) const VIGENCIA_DEL_ENLACE: i64 = 3600;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorArchivos {
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("{0}")]
    Invalido(ArchivoInvalido),
    #[error("Ese archivo no existe.")]
    NoEncontrado,
    #[error("El enlace del archivo venció. Recarga la página para verlo.")]
    EnlaceVencido,
    #[error(transparent)]
    Persistencia(#[from] ErrorPersistencia),
}

impl ErrorDeAplicacion for ErrorArchivos {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso | Self::EnlaceVencido => Categoria::Prohibido,
            Self::Invalido(_) => Categoria::Validacion,
            Self::NoEncontrado => Categoria::NoEncontrado,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
            Self::Invalido(ArchivoInvalido::Vacio) => "archivo_vacio",
            Self::Invalido(ArchivoInvalido::Grande) => "archivo_grande",
            Self::Invalido(ArchivoInvalido::Tipo) => "tipo_de_archivo",
            Self::NoEncontrado => "archivo_no_encontrado",
            Self::EnlaceVencido => "enlace_vencido",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        match self {
            Self::Invalido(e) => vec![ErrorDeCampo::nuevo("archivo", e.to_string())],
            _ => Vec::new(),
        }
    }
}

/// Un archivo con su enlace de descarga.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArchivoConEnlace {
    pub(crate) archivo: Archivo,
    pub(crate) url: String,
}

/// Lo que se entrega al descargar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Descarga {
    pub(crate) archivo: Archivo,
    pub(crate) contenido: Vec<u8>,
}

pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioArchivos<C>>,
    pub(crate) almacen: Arc<dyn Almacen>,
    pub(crate) firmas: Arc<dyn Firmas>,
    pub(crate) reloj: Arc<dyn Reloj>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

/// El enlace de descarga de un archivo, relativo al sitio.
pub(crate) fn enlace(firmas: &dyn Firmas, empresa: IdEmpresa, archivo: i64, vence: i64) -> String {
    let firma = firmas.firmar(empresa, archivo, vence);
    format!(
        "/api/v1/archivos/{}/{archivo}?vence={vence}&firma={firma}",
        empresa.valor()
    )
}

impl<C: Send> CasosDeUso<C> {
    fn enlace(&self, empresa: IdEmpresa, archivo: i64) -> String {
        let vence = self.reloj.ahora().as_second() + VIGENCIA_DEL_ENLACE;
        enlace(self.firmas.as_ref(), empresa, archivo, vence)
    }

    /// GES-17 · Sube un comprobante de anticipo. Lo pide quien gestiona pedidos.
    pub(crate) async fn subir(
        &self,
        actor: &ActorDeEmpresa,
        contenido: &[u8],
        nombre: Option<&str>,
    ) -> Result<ArchivoConEnlace, ErrorArchivos> {
        if !actor.puede(Permiso::GestionarPedidos) {
            return Err(ErrorArchivos::SinPermiso);
        }
        let tipo = tipo_de(contenido).map_err(ErrorArchivos::Invalido)?;
        let tamano =
            u32::try_from(contenido.len()).map_err(|_| ErrorArchivos::Invalido(ArchivoInvalido::Grande))?;
        let empresa = actor.empresa;
        let ruta = self.almacen.escribir(empresa, contenido).await?;
        let nuevo = NuevoArchivo {
            tipo,
            tamano,
            sha256: Sha256::digest(contenido).into(),
            ruta: ruta.clone(),
            nombre: nombre_para_mostrar(nombre),
            subido_por: actor.usuario,
        };
        match self.anotar(actor.alcance(), empresa, &nuevo).await {
            Ok(archivo) => Ok(ArchivoConEnlace {
                url: self.enlace(empresa, archivo.id),
                archivo,
            }),
            Err(error) => {
                if let Err(e) = self.almacen.borrar(&ruta).await {
                    tracing::warn!(error = %e, "no se pudo borrar un archivo que no quedó en la base");
                }
                Err(error.into())
            }
        }
    }

    async fn anotar(
        &self,
        alcance: Alcance,
        empresa: IdEmpresa,
        nuevo: &NuevoArchivo,
    ) -> Result<Archivo, ErrorPersistencia> {
        let mut c = self.transacciones.iniciar(alcance).await?;
        let archivo = self.repositorio.guardar(&mut c, empresa, nuevo).await?;
        self.transacciones.confirmar(c).await?;
        Ok(archivo)
    }

    /// Descarga con un enlace firmado. Una firma que no corresponde responde igual que un archivo que no
    /// existe.
    pub(crate) async fn descargar(
        &self,
        empresa: IdEmpresa,
        archivo: i64,
        vence: i64,
        firma: &str,
    ) -> Result<Descarga, ErrorArchivos> {
        if !self.firmas.verificar(empresa, archivo, vence, firma) {
            return Err(ErrorArchivos::NoEncontrado);
        }
        if vence < self.reloj.ahora().as_second() {
            return Err(ErrorArchivos::EnlaceVencido);
        }
        let mut c = self.transacciones.iniciar(Alcance::Sistema { empresa }).await?;
        let encontrado = self.repositorio.obtener(&mut c, empresa, archivo).await?;
        self.transacciones.confirmar(c).await?;
        let encontrado = encontrado.ok_or(ErrorArchivos::NoEncontrado)?;
        let Some(contenido) = self.almacen.leer(&encontrado.ruta).await? else {
            tracing::error!(archivo, "el archivo está en la base pero no en el disco");
            return Err(ErrorArchivos::NoEncontrado);
        };
        Ok(Descarga {
            archivo: encontrado,
            contenido,
        })
    }
}
