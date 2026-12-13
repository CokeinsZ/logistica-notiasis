//! Casos de uso: consultar la auditoría de una empresa (administradores) o de toda la plataforma
//! (superadministradores). Registrar es el puerto [`puertos::Auditar`], que usan los demás módulos.

pub(crate) mod memoria;
pub(crate) mod puertos;

use std::fmt;
use std::sync::Arc;

use contratos::acceso::{ActorDeEmpresa, SesionActiva};
use nucleo::{Alcance, Categoria, ErrorDeAplicacion, ErrorPersistencia, IdEmpresa, Transacciones};

use self::puertos::{Filtro, LecturaAuditoria, RegistroLeido};

/// Máximo de registros por página.
pub(crate) const LIMITE_MAXIMO: i64 = 200;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorAuditoria {
    #[error("Solo los administradores pueden ver la auditoría.")]
    SinPermiso,
    #[error("Solo la superadministración ve la auditoría de la plataforma.")]
    SoloPlataforma,
    #[error(transparent)]
    Persistencia(#[from] ErrorPersistencia),
}

impl ErrorDeAplicacion for ErrorAuditoria {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso | Self::SoloPlataforma => Categoria::Prohibido,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso | Self::SoloPlataforma => "sin_permiso",
            Self::Persistencia(e) => e.codigo(),
        }
    }
}

pub(crate) struct CasosDeUso<C: Send> {
    transacciones: Arc<dyn Transacciones<C>>,
    lectura: Arc<dyn LecturaAuditoria<C>>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

impl<C: Send> CasosDeUso<C> {
    pub(crate) fn nuevos(
        transacciones: Arc<dyn Transacciones<C>>,
        lectura: Arc<dyn LecturaAuditoria<C>>,
    ) -> Self {
        Self {
            transacciones,
            lectura,
        }
    }

    /// AUD-02 · Auditoría de la empresa del actor (solo administradores).
    pub(crate) async fn de_la_empresa(
        &self,
        actor: &ActorDeEmpresa,
        antes_de: Option<i64>,
        limite: i64,
    ) -> Result<Vec<RegistroLeido>, ErrorAuditoria> {
        if !actor.es_administrador() {
            return Err(ErrorAuditoria::SinPermiso);
        }
        let filtro = Filtro {
            empresa: Some(actor.empresa),
            solo_plataforma: false,
            antes_de,
            limite: limite.clamp(1, LIMITE_MAXIMO),
        };
        let mut contexto = self.transacciones.iniciar(actor.alcance()).await?;
        let registros = self.lectura.listar(&mut contexto, filtro).await?;
        self.transacciones.confirmar(contexto).await?;
        Ok(registros)
    }

    /// AUD-02 · Auditoría de la plataforma (superadministradores): de una empresa o, sin empresa, las
    /// acciones que no son de ninguna (accesos, altas de empresas).
    pub(crate) async fn de_la_plataforma(
        &self,
        superadministrador: &SesionActiva,
        empresa: Option<IdEmpresa>,
        antes_de: Option<i64>,
        limite: i64,
    ) -> Result<Vec<RegistroLeido>, ErrorAuditoria> {
        // La ruta ya lo exige; aquí se repite porque la lectura corre sin el filtro por empresa.
        if !superadministrador.es_superadministrador {
            return Err(ErrorAuditoria::SoloPlataforma);
        }
        let filtro = Filtro {
            empresa,
            solo_plataforma: empresa.is_none(),
            antes_de,
            limite: limite.clamp(1, LIMITE_MAXIMO),
        };
        let mut contexto = self.transacciones.iniciar(Alcance::Plataforma).await?;
        let registros = self.lectura.listar(&mut contexto, filtro).await?;
        self.transacciones.confirmar(contexto).await?;
        Ok(registros)
    }
}

#[cfg(test)]
mod pruebas {
    use std::sync::Mutex;

    use async_trait::async_trait;
    use contratos::acceso::Rol;
    use nucleo::{IdUsuario, SinTransaccion};

    use super::*;

    /// Anota el filtro con que se leyó.
    #[derive(Debug, Default)]
    struct Lectura(Mutex<Vec<Filtro>>);

    #[async_trait]
    impl LecturaAuditoria<()> for Lectura {
        async fn listar(&self, _: &mut (), filtro: Filtro) -> Result<Vec<RegistroLeido>, ErrorPersistencia> {
            self.0.lock().unwrap().push(filtro);
            Ok(Vec::new())
        }
    }

    fn escenario() -> (CasosDeUso<()>, Arc<Lectura>) {
        let lectura = Arc::new(Lectura::default());
        (
            CasosDeUso::nuevos(Arc::new(SinTransaccion), lectura.clone()),
            lectura,
        )
    }

    fn actor(rol: Rol) -> ActorDeEmpresa {
        ActorDeEmpresa::nuevo(IdEmpresa::nuevo(1), IdUsuario::nuevo(2), rol, false, [])
    }

    fn sesion(es_superadministrador: bool) -> SesionActiva {
        SesionActiva {
            sesion: 1,
            usuario: IdUsuario::nuevo(9),
            nombre: "Soporte".into(),
            es_superadministrador,
        }
    }

    #[tokio::test]
    async fn un_administrador_ve_solo_su_empresa_con_un_limite_acotado() {
        let (casos, lectura) = escenario();
        assert!(matches!(
            casos.de_la_empresa(&actor(Rol::Confirmador), None, 50).await,
            Err(ErrorAuditoria::SinPermiso)
        ));
        let administrador = actor(Rol::Administrador);
        casos
            .de_la_empresa(&administrador, Some(77), 5_000)
            .await
            .unwrap();
        casos.de_la_empresa(&administrador, None, 0).await.unwrap();
        assert_eq!(
            *lectura.0.lock().unwrap(),
            [
                Filtro {
                    empresa: Some(IdEmpresa::nuevo(1)),
                    solo_plataforma: false,
                    antes_de: Some(77),
                    limite: LIMITE_MAXIMO,
                },
                Filtro {
                    empresa: Some(IdEmpresa::nuevo(1)),
                    solo_plataforma: false,
                    antes_de: None,
                    limite: 1,
                },
            ]
        );
    }

    #[tokio::test]
    async fn la_plataforma_ve_una_empresa_o_lo_que_no_es_de_ninguna() {
        let (casos, lectura) = escenario();
        assert!(matches!(
            casos.de_la_plataforma(&sesion(false), None, None, 50).await,
            Err(ErrorAuditoria::SoloPlataforma)
        ));
        let soporte = sesion(true);
        casos
            .de_la_plataforma(&soporte, Some(IdEmpresa::nuevo(3)), None, 50)
            .await
            .unwrap();
        casos.de_la_plataforma(&soporte, None, None, 50).await.unwrap();
        let filtros = lectura.0.lock().unwrap();
        assert_eq!(
            filtros
                .iter()
                .map(|f| (f.empresa, f.solo_plataforma))
                .collect::<Vec<_>>(),
            [(Some(IdEmpresa::nuevo(3)), false), (None, true)]
        );
    }
}
