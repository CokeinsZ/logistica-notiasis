//! Resultado de una gestión de confirmación (GES-05 y GES-06). Los de novedades y oficina llegan en la fase 8.

/// Lo que se registró al trabajar un pedido pendiente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Resultado {
    Aviso1,
    Aviso2,
    /// El cliente lo quiere otro día: lleva la fecha y el pedido se esconde hasta entonces (GES-12).
    Programado,
    Confirmado,
    Cancelado,
}

impl Resultado {
    pub(crate) const TODOS: [Self; 5] = [
        Self::Aviso1,
        Self::Aviso2,
        Self::Programado,
        Self::Confirmado,
        Self::Cancelado,
    ];

    /// Clave estable (la de `gestion.resultado` y la API).
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::Aviso1 => "aviso_1",
            Self::Aviso2 => "aviso_2",
            Self::Programado => "programado",
            Self::Confirmado => "confirmado",
            Self::Cancelado => "cancelado",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|r| r.clave() == clave)
    }

    /// Confirmado o cancelado: la **marca**. Confirmar o cancelar se hace a mano en dropi.co (el token es de
    /// solo lectura); la marca queda esperando que Dropi lo refleje (bandeja «Por pasar a Dropi», GES-20).
    pub(crate) const fn es_marca(self) -> bool {
        matches!(self, Self::Confirmado | Self::Cancelado)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_claves_van_y_vuelven() {
        for resultado in Resultado::TODOS {
            assert_eq!(Resultado::desde_clave(resultado.clave()), Some(resultado));
        }
        assert_eq!(Resultado::desde_clave("solucionado"), None);
    }

    #[test]
    fn solo_confirmado_y_cancelado_son_marcas() {
        let marcas: Vec<Resultado> = Resultado::TODOS.into_iter().filter(|r| r.es_marca()).collect();
        assert_eq!(marcas, [Resultado::Confirmado, Resultado::Cancelado]);
    }
}
