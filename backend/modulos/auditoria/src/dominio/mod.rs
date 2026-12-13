//! Una entrada de auditoría: quién hizo qué, sobre qué, en qué empresa, con el antes y el después.

use std::net::IpAddr;

use nucleo::{IdEmpresa, IdUsuario};
use serde_json::Value;

/// Lo que se registra. Nunca contraseñas, tokens ni datos personales de clientes.
#[derive(Debug, Clone, PartialEq)]
pub struct EntradaAuditoria {
    pub empresa: Option<IdEmpresa>,
    /// `None`: la hizo el sistema (el worker, un flujo automático).
    pub usuario: Option<IdUsuario>,
    pub modulo: &'static str,
    /// `entidad.verbo`, p. ej. `miembro.permisos_cambiados` (ver §5 del diseño).
    pub accion: &'static str,
    pub entidad: &'static str,
    pub entidad_id: String,
    pub antes: Option<Value>,
    pub despues: Option<Value>,
    pub ip: Option<IpAddr>,
}

impl EntradaAuditoria {
    pub fn nueva(
        modulo: &'static str,
        accion: &'static str,
        entidad: &'static str,
        entidad_id: impl ToString,
    ) -> Self {
        Self {
            empresa: None,
            usuario: None,
            modulo,
            accion,
            entidad,
            entidad_id: entidad_id.to_string(),
            antes: None,
            despues: None,
            ip: None,
        }
    }

    pub fn en_empresa(mut self, empresa: IdEmpresa) -> Self {
        self.empresa = Some(empresa);
        self
    }

    pub fn por(mut self, usuario: IdUsuario) -> Self {
        self.usuario = Some(usuario);
        self
    }

    pub fn antes(mut self, valor: Value) -> Self {
        self.antes = Some(valor);
        self
    }

    pub fn despues(mut self, valor: Value) -> Self {
        self.despues = Some(valor);
        self
    }

    pub fn desde(mut self, ip: IpAddr) -> Self {
        self.ip = Some(ip);
        self
    }
}

#[cfg(test)]
mod pruebas {
    use serde_json::json;

    use super::*;

    #[test]
    fn se_arma_con_el_constructor() {
        let entrada = EntradaAuditoria::nueva("empresas", "miembro.aprobado", "miembro", 7)
            .en_empresa(IdEmpresa::nuevo(1))
            .por(IdUsuario::nuevo(2))
            .despues(json!({"estado": "activo"}));
        assert_eq!(entrada.entidad_id, "7");
        assert_eq!(entrada.empresa, Some(IdEmpresa::nuevo(1)));
        assert!(entrada.antes.is_none());
    }
}
