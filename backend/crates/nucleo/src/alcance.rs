//! Alcance de una transacción: sobre qué datos trabaja.
//!
//! La base de datos lo hace cumplir con seguridad por filas (RLS): la unidad de trabajo fija el
//! alcance al abrir la transacción y PostgreSQL solo deja ver y escribir las filas de esa empresa.
//! Ver `docs/diseno/base-de-datos.md`, sección 3.

use crate::identificadores::{IdEmpresa, IdUsuario};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alcance {
    /// Los datos de una empresa, en nombre de uno de sus miembros.
    Empresa { empresa: IdEmpresa, usuario: IdUsuario },
    /// Los datos de una empresa sin una persona detrás: lo que el worker hace por ella (sincronizar con
    /// Dropi). Ve solo esa empresa, como `Empresa`.
    Sistema { empresa: IdEmpresa },
    /// Una persona sin empresa elegida: solo ve sus propias membresías y las empresas donde trabaja
    /// (para elegir con cuál trabajar). No ve datos de ninguna empresa.
    Persona { usuario: IdUsuario },
    /// Toda la plataforma. Solo para el planificador del worker y la superadministración.
    Plataforma,
    /// Sin empresa: catálogos compartidos y flujos de acceso. No ve datos de ninguna empresa.
    Global,
}

impl Alcance {
    /// Empresa del alcance, si la tiene.
    pub fn empresa(&self) -> Option<IdEmpresa> {
        match self {
            Self::Empresa { empresa, .. } | Self::Sistema { empresa } => Some(*empresa),
            Self::Persona { .. } | Self::Plataforma | Self::Global => None,
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_el_alcance_de_empresa_tiene_empresa() {
        let empresa = IdEmpresa::nuevo(3);
        let alcance = Alcance::Empresa {
            empresa,
            usuario: IdUsuario::nuevo(9),
        };
        assert_eq!(alcance.empresa(), Some(empresa));
        assert_eq!(Alcance::Sistema { empresa }.empresa(), Some(empresa));
        assert_eq!(Alcance::Plataforma.empresa(), None);
        assert_eq!(Alcance::Global.empresa(), None);
    }
}
