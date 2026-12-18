//! Tipos de acceso: la sesión de una persona y su actor dentro de una empresa.
//! Reglas en `docs/diseno/acceso-y-empresas.md`.

use std::collections::BTreeSet;
use std::fmt;

use nucleo::{Alcance, IdEmpresa, IdUsuario};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Rol dentro de una empresa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Rol {
    Administrador,
    Confirmador,
}

impl Rol {
    pub const fn clave(self) -> &'static str {
        match self {
            Self::Administrador => "administrador",
            Self::Confirmador => "confirmador",
        }
    }

    pub fn desde_clave(clave: &str) -> Option<Self> {
        match clave {
            "administrador" => Some(Self::Administrador),
            "confirmador" => Some(Self::Confirmador),
            _ => None,
        }
    }
}

macro_rules! permisos {
    ($($variante:ident => $clave:literal, $texto:literal;)+) => {
        /// Permiso individual de un miembro (el administrador los tiene todos).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
        #[serde(rename_all = "snake_case")]
        pub enum Permiso {
            $($variante,)+
        }

        impl Permiso {
            /// Todos los permisos, en el orden en que se muestran.
            pub const TODOS: &'static [Permiso] = &[$(Permiso::$variante,)+];

            /// Clave estable (la misma de la base de datos y de la API).
            pub const fn clave(self) -> &'static str {
                match self {
                    $(Self::$variante => $clave,)+
                }
            }

            /// Texto para la pantalla.
            pub const fn texto(self) -> &'static str {
                match self {
                    $(Self::$variante => $texto,)+
                }
            }

            pub fn desde_clave(clave: &str) -> Option<Self> {
                match clave {
                    $($clave => Some(Self::$variante),)+
                    _ => None,
                }
            }
        }
    };
}

permisos! {
    GestionarPedidos => "gestionar_pedidos", "Gestionar pedidos (Mi día y notas)";
    VerPedidos => "ver_pedidos", "Ver pedidos y tablero";
    VerClientes => "ver_clientes", "Ver datos de clientes";
    VerValores => "ver_valores", "Ver valores $";
    Exportar => "exportar", "Descargar listas";
    EditarEnvios => "editar_envios", "Editar transportadoras y oficinas";
    BorrarNotas => "borrar_notas", "Borrar notas";
    GestionarProductos => "gestionar_productos", "Gestionar productos y precios";
    VerDesempeno => "ver_desempeno", "Ver desempeño y cortes";
    GestionarSeguimiento => "gestionar_seguimiento", "Gestionar novedades y oficinas";
}

impl fmt::Display for Permiso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.clave())
    }
}

/// Una sesión válida: quién hace la petición (sin empresa).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SesionActiva {
    pub sesion: i64,
    pub usuario: IdUsuario,
    pub nombre: String,
    pub es_superadministrador: bool,
}

impl SesionActiva {
    /// Alcance para ver solo lo propio (sus membresías y las empresas donde trabaja).
    pub fn alcance(&self) -> Alcance {
        Alcance::Persona {
            usuario: self.usuario,
        }
    }
}

/// Una persona trabajando en una empresa: miembro activo de una empresa activa (validado en cada
/// petición). Los casos de uso deciden con [`ActorDeEmpresa::puede`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorDeEmpresa {
    pub empresa: IdEmpresa,
    pub usuario: IdUsuario,
    pub rol: Rol,
    pub es_propietario: bool,
    permisos: BTreeSet<Permiso>,
    /// La tienda de trabajo de la petición (cabecera `X-Notiasis-Tienda`): una fuente de pedidos de `pedidos`, es
    /// decir, una cuenta de Dropi. `None`: todas.
    tienda: Option<i64>,
}

impl ActorDeEmpresa {
    pub fn nuevo(
        empresa: IdEmpresa,
        usuario: IdUsuario,
        rol: Rol,
        es_propietario: bool,
        permisos: impl IntoIterator<Item = Permiso>,
    ) -> Self {
        Self {
            empresa,
            usuario,
            rol,
            es_propietario,
            permisos: permisos.into_iter().collect(),
            tienda: None,
        }
    }

    /// El mismo actor trabajando solo con una tienda (`None`: con todas).
    #[must_use]
    pub fn con_tienda(mut self, tienda: Option<i64>) -> Self {
        self.tienda = tienda;
        self
    }

    /// La tienda de trabajo que eligió en la cabecera, si eligió una: las pantallas con pedidos (Mi día, las
    /// bandejas, la búsqueda, el tablero, el desempeño, los cortes y la sincronización) muestran solo lo de esa
    /// tienda. Lo de una tienda que no es de la empresa no existe: no se ve nada.
    pub fn tienda(&self) -> Option<i64> {
        self.tienda
    }

    /// Si un pedido de esa fuente (su tienda) entra en la tienda de trabajo.
    pub fn ve_tienda(&self, fuente: i64) -> bool {
        self.tienda.is_none_or(|t| t == fuente)
    }

    pub fn es_administrador(&self) -> bool {
        self.rol == Rol::Administrador
    }

    /// El administrador puede todo; el confirmador, lo que tenga marcado.
    pub fn puede(&self, permiso: Permiso) -> bool {
        self.es_administrador() || self.permisos.contains(&permiso)
    }

    /// Permisos efectivos (todos, si es administrador).
    pub fn permisos(&self) -> Vec<Permiso> {
        if self.es_administrador() {
            Permiso::TODOS.to_vec()
        } else {
            self.permisos.iter().copied().collect()
        }
    }

    /// Alcance de las transacciones de este actor: solo los datos de su empresa.
    pub fn alcance(&self) -> Alcance {
        Alcance::Empresa {
            empresa: self.empresa,
            usuario: self.usuario,
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_administrador_puede_todo_y_el_confirmador_lo_suyo() {
        let confirmador = ActorDeEmpresa::nuevo(
            IdEmpresa::nuevo(1),
            IdUsuario::nuevo(2),
            Rol::Confirmador,
            false,
            [Permiso::GestionarPedidos],
        );
        assert!(confirmador.puede(Permiso::GestionarPedidos));
        assert!(!confirmador.puede(Permiso::VerValores));
        assert_eq!(confirmador.permisos(), [Permiso::GestionarPedidos]);

        let administrador = ActorDeEmpresa::nuevo(
            IdEmpresa::nuevo(1),
            IdUsuario::nuevo(3),
            Rol::Administrador,
            false,
            [],
        );
        assert!(Permiso::TODOS.iter().all(|p| administrador.puede(*p)));
        assert_eq!(administrador.permisos().len(), Permiso::TODOS.len());
    }

    #[test]
    fn sin_tienda_ve_todas_y_con_una_solo_esa() {
        let actor = ActorDeEmpresa::nuevo(
            IdEmpresa::nuevo(1),
            IdUsuario::nuevo(2),
            Rol::Confirmador,
            false,
            [],
        );
        assert_eq!(actor.tienda(), None);
        assert!(actor.ve_tienda(7) && actor.ve_tienda(8));
        let en_una = actor.clone().con_tienda(Some(7));
        assert_eq!(en_una.tienda(), Some(7));
        assert!(en_una.ve_tienda(7) && !en_una.ve_tienda(8));
        assert_eq!(en_una.con_tienda(None), actor);
    }

    #[test]
    fn las_claves_van_y_vuelven() {
        for permiso in Permiso::TODOS {
            assert_eq!(Permiso::desde_clave(permiso.clave()), Some(*permiso));
        }
        assert_eq!(Permiso::TODOS.len(), 10);
        assert_eq!(Rol::desde_clave("confirmador"), Some(Rol::Confirmador));
        assert_eq!(Permiso::desde_clave("otro"), None);
    }
}
