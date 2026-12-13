//! Errores de los casos de uso de `productos`, con su categoría y su código estable para la API.

use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorProductos {
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Ese producto no existe.")]
    ProductoNoEncontrado,
    #[error("Ese proveedor no existe.")]
    ProveedorNoEncontrado,
    #[error("Ese producto ya está registrado (quizás escrito de otra forma). Edítalo en lugar de agregarlo.")]
    ProductoRepetido,
    #[error("Ya hay un proveedor con ese nombre.")]
    ProveedorRepetido,
    /// Cada ID con el nombre del producto que ya lo tiene.
    #[error("Estos IDs de Dropi ya son de otro producto: {}.", nombrar(.0))]
    IdsDeOtroProducto(Vec<(i64, String)>),
    #[error("Otra persona cambió este registro mientras lo editabas. Recarga y vuelve a intentar.")]
    Cambiado,
    #[error(transparent)]
    Persistencia(ErrorPersistencia),
}

fn nombrar(ids: &[(i64, String)]) -> String {
    ids.iter()
        .map(|(id, producto)| format!("{id} ({producto})"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl From<ErrorPersistencia> for ErrorProductos {
    fn from(error: ErrorPersistencia) -> Self {
        match &error {
            ErrorPersistencia::Duplicado { restriccion } => match restriccion.as_str() {
                "producto_nombre_uk" => Self::ProductoRepetido,
                "proveedor_nombre_uk" => Self::ProveedorRepetido,
                _ => Self::Persistencia(error),
            },
            _ => Self::Persistencia(error),
        }
    }
}

impl ErrorProductos {
    pub(crate) fn de_campo(error: ErrorDeCampo) -> Self {
        Self::Datos(vec![error])
    }
}

impl ErrorDeAplicacion for ErrorProductos {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::ProductoNoEncontrado | Self::ProveedorNoEncontrado => Categoria::NoEncontrado,
            Self::ProductoRepetido
            | Self::ProveedorRepetido
            | Self::IdsDeOtroProducto(_)
            | Self::Cambiado => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
            Self::Datos(_) => "datos_invalidos",
            Self::ProductoNoEncontrado => "producto_no_encontrado",
            Self::ProveedorNoEncontrado => "proveedor_no_encontrado",
            Self::ProductoRepetido => "producto_repetido",
            Self::ProveedorRepetido => "proveedor_repetido",
            Self::IdsDeOtroProducto(_) => "id_dropi_repetido",
            Self::Cambiado => "registro_cambiado",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        let campo = |campo: &str| vec![ErrorDeCampo::nuevo(campo, self.to_string())];
        match self {
            Self::Datos(errores) => errores.clone(),
            Self::ProductoRepetido | Self::ProveedorRepetido => campo("nombre"),
            Self::IdsDeOtroProducto(_) => campo("ids_dropi"),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_restriccion_unica_tiene_su_error_y_su_campo() {
        for (restriccion, codigo) in [
            ("producto_nombre_uk", "producto_repetido"),
            ("proveedor_nombre_uk", "proveedor_repetido"),
        ] {
            let error: ErrorProductos = ErrorPersistencia::Duplicado {
                restriccion: restriccion.into(),
            }
            .into();
            assert_eq!(error.codigo(), codigo);
            assert_eq!(error.categoria(), Categoria::Conflicto);
            assert_eq!(error.errores_de_campo()[0].campo, "nombre");
        }
        let otra: ErrorProductos = ErrorPersistencia::Duplicado {
            restriccion: "otra_uk".into(),
        }
        .into();
        assert_eq!(otra.categoria(), Categoria::Interno);
    }

    #[test]
    fn los_ids_repetidos_dicen_de_que_producto_son() {
        let error = ErrorProductos::IdsDeOtroProducto(vec![(123, "Gorra".into()), (456, "Reloj".into())]);
        assert_eq!(
            error.errores_de_campo(),
            [ErrorDeCampo::nuevo(
                "ids_dropi",
                "Estos IDs de Dropi ya son de otro producto: 123 (Gorra), 456 (Reloj)."
            )]
        );
    }
}
