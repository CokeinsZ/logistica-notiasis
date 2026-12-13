//! Errores de los casos de uso de `gestion`, con su categoría y su código estable para la API.

use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorGestion {
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("Solo quien la registró o un administrador puede hacerlo.")]
    Ajena,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Ese pedido no existe.")]
    PedidoNoEncontrado,
    #[error("Este pedido ya no está pendiente de confirmar: Dropi ya lo cambió.")]
    PedidoNoPendiente,
    /// GES-18 y GES-19 · Ya no está en novedad u oficina (la clave del proceso que se pidió).
    #[error("Este pedido ya no está {}: Dropi ya lo cambió. Recarga la lista.", if *.0 == "oficina" { "en oficina" } else { "en novedad" })]
    PedidoSinSeguimiento(&'static str),
    #[error("Esa gestión no existe o ya se anuló.")]
    GestionNoEncontrada,
    #[error("Esa nota no existe o ya se borró.")]
    NotaNoEncontrada,
    #[error("Esa etiqueta no existe.")]
    EtiquetaNoEncontrada,
    #[error("Ya hay una etiqueta con ese nombre.")]
    EtiquetaRepetida,
    #[error("Ya está en notas: desactívala para que no salga en los botones.")]
    EtiquetaEnUso,
    #[error("Ya hay 40 etiquetas activas: desactiva alguna antes.")]
    DemasiadasEtiquetas,
    #[error("Ese motivo no existe.")]
    MotivoNoEncontrado,
    #[error("Ya hay un motivo con ese nombre.")]
    MotivoRepetido,
    #[error("Ya está en pedidos cancelados: desactívalo para que no salga al cancelar.")]
    MotivoEnUso,
    #[error("Ya hay 30 motivos activos: desactiva alguno antes.")]
    DemasiadosMotivos,
    #[error("Este pedido ya tiene un anticipo: anúlalo antes de registrar otro.")]
    AnticipoVigente,
    #[error("Ese anticipo no existe o ya se anuló.")]
    AnticipoNoEncontrado,
    #[error("Otra persona cambió este registro mientras lo editabas. Recarga y vuelve a intentar.")]
    Cambiado,
    /// GES-15 · Otra persona lo está gestionando (su nombre).
    #[error("Lo está gestionando {0}: elige otro pedido o espera a que termine.")]
    PedidoTomado(String),
    /// Un administrador se lo dio a otra persona (su nombre).
    #[error("Este pedido se lo asignaron a {0}.")]
    PedidoAsignado(String),
    #[error(transparent)]
    Persistencia(ErrorPersistencia),
}

impl From<ErrorPersistencia> for ErrorGestion {
    fn from(error: ErrorPersistencia) -> Self {
        let restriccion = match &error {
            ErrorPersistencia::Duplicado { restriccion } | ErrorPersistencia::Restriccion { restriccion } => {
                restriccion.as_str()
            }
            _ => "",
        };
        match restriccion {
            "etiqueta_nombre_uk" => Self::EtiquetaRepetida,
            "nota_etiqueta_etiqueta_fk" => Self::EtiquetaEnUso,
            "motivo_nombre_uk" => Self::MotivoRepetido,
            "gestion_motivo_fk" => Self::MotivoEnUso,
            "anticipo_vigente_uk" => Self::AnticipoVigente,
            "anticipo_comprobante_fk" => {
                Self::de_campo("comprobante_id", "Ese comprobante no existe: vuelve a subirlo.")
            }
            _ => Self::Persistencia(error),
        }
    }
}

impl ErrorGestion {
    pub(crate) fn de_campo(campo: &str, mensaje: &str) -> Self {
        Self::Datos(vec![ErrorDeCampo::nuevo(campo, mensaje)])
    }
}

impl ErrorDeAplicacion for ErrorGestion {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso | Self::Ajena => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::PedidoNoEncontrado
            | Self::GestionNoEncontrada
            | Self::NotaNoEncontrada
            | Self::EtiquetaNoEncontrada
            | Self::MotivoNoEncontrado
            | Self::AnticipoNoEncontrado => Categoria::NoEncontrado,
            Self::PedidoNoPendiente
            | Self::PedidoSinSeguimiento(_)
            | Self::EtiquetaRepetida
            | Self::EtiquetaEnUso
            | Self::DemasiadasEtiquetas
            | Self::MotivoRepetido
            | Self::MotivoEnUso
            | Self::DemasiadosMotivos
            | Self::AnticipoVigente
            | Self::Cambiado
            | Self::PedidoTomado(_)
            | Self::PedidoAsignado(_) => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
            Self::Ajena => "registro_ajeno",
            Self::Datos(_) => "datos_invalidos",
            Self::PedidoNoEncontrado => "pedido_no_encontrado",
            Self::PedidoNoPendiente => "pedido_no_pendiente",
            Self::PedidoSinSeguimiento(_) => "pedido_sin_seguimiento",
            Self::GestionNoEncontrada => "gestion_no_encontrada",
            Self::NotaNoEncontrada => "nota_no_encontrada",
            Self::EtiquetaNoEncontrada => "etiqueta_no_encontrada",
            Self::EtiquetaRepetida => "etiqueta_repetida",
            Self::EtiquetaEnUso => "etiqueta_en_uso",
            Self::DemasiadasEtiquetas => "demasiadas_etiquetas",
            Self::MotivoNoEncontrado => "motivo_no_encontrado",
            Self::MotivoRepetido => "motivo_repetido",
            Self::MotivoEnUso => "motivo_en_uso",
            Self::DemasiadosMotivos => "demasiados_motivos",
            Self::AnticipoVigente => "anticipo_vigente",
            Self::AnticipoNoEncontrado => "anticipo_no_encontrado",
            Self::Cambiado => "registro_cambiado",
            Self::PedidoTomado(_) => "pedido_tomado",
            Self::PedidoAsignado(_) => "pedido_asignado",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        match self {
            Self::Datos(errores) => errores.clone(),
            Self::EtiquetaRepetida | Self::MotivoRepetido => {
                vec![ErrorDeCampo::nuevo("nombre", self.to_string())]
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_restriccion_tiene_su_error() {
        for (error, codigo) in [
            (
                ErrorPersistencia::Duplicado {
                    restriccion: "etiqueta_nombre_uk".into(),
                },
                "etiqueta_repetida",
            ),
            (
                ErrorPersistencia::Restriccion {
                    restriccion: "nota_etiqueta_etiqueta_fk".into(),
                },
                "etiqueta_en_uso",
            ),
            (
                ErrorPersistencia::Duplicado {
                    restriccion: "motivo_nombre_uk".into(),
                },
                "motivo_repetido",
            ),
            (
                ErrorPersistencia::Restriccion {
                    restriccion: "gestion_motivo_fk".into(),
                },
                "motivo_en_uso",
            ),
            (
                ErrorPersistencia::Duplicado {
                    restriccion: "anticipo_vigente_uk".into(),
                },
                "anticipo_vigente",
            ),
            (
                ErrorPersistencia::Restriccion {
                    restriccion: "anticipo_comprobante_fk".into(),
                },
                "datos_invalidos",
            ),
        ] {
            assert_eq!(ErrorGestion::from(error).codigo(), codigo);
        }
        let otra = ErrorGestion::from(ErrorPersistencia::Restriccion {
            restriccion: "otra_ck".into(),
        });
        assert_eq!(otra.categoria(), Categoria::Interno);
    }
}
