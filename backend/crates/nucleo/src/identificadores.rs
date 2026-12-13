//! Identificadores compartidos. Son tipos distintos para que el compilador impida confundir,
//! por ejemplo, el ID de una empresa con el de una persona.

use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! identificador {
    ($(#[$doc:meta])* $nombre:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $nombre(i64);

        impl $nombre {
            pub const fn nuevo(valor: i64) -> Self {
                Self(valor)
            }

            pub const fn valor(self) -> i64 {
                self.0
            }
        }

        impl fmt::Display for $nombre {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

identificador!(
    /// Una empresa de la plataforma (un *tenant*).
    IdEmpresa
);
identificador!(
    /// Una cuenta de persona (global: puede pertenecer a varias empresas).
    IdUsuario
);

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_muestran_y_serializan_como_numeros() {
        let empresa = IdEmpresa::nuevo(42);
        assert_eq!(empresa.to_string(), "42");
        assert_eq!(empresa.valor(), 42);
        assert_eq!(serde_json::to_string(&empresa).unwrap(), "42");
        assert_eq!(
            serde_json::from_str::<IdUsuario>("7").unwrap(),
            IdUsuario::nuevo(7)
        );
        assert!(serde_json::from_str::<IdUsuario>("\"7\"").is_err());
    }
}
