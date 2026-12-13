//! El actor de cada petición, mis empresas (EMP-05) y salir de una empresa (EMP-18).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{ActorDeEmpresa, SesionActiva};
use nucleo::{Alcance, IdEmpresa};
use serde_json::json;

use super::puertos::MiEmpresa;
use super::{CasosDeUso, ErrorEmpresas, MODULO};
use crate::dominio::EstadoMiembro;

impl<C: Send> CasosDeUso<C> {
    /// El actor de la persona en la empresa, si es miembro activo de una empresa activa.
    pub(crate) async fn resolver_actor(
        &self,
        sesion: &SesionActiva,
        empresa: IdEmpresa,
    ) -> Result<Option<ActorDeEmpresa>, ErrorEmpresas> {
        let mut c = self
            .transacciones
            .iniciar(Alcance::Empresa {
                empresa,
                usuario: sesion.usuario,
            })
            .await?;
        let actor = self
            .repositorio
            .actor(&mut c, empresa, sesion.usuario, self.reloj.ahora())
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(actor)
    }

    /// EMP-05 · Las empresas donde trabaja la persona (también las pendientes y suspendidas, para
    /// explicarle por qué no puede entrar).
    pub(crate) async fn mis_empresas(&self, sesion: &SesionActiva) -> Result<Vec<MiEmpresa>, ErrorEmpresas> {
        let mut c = self.transacciones.iniciar(sesion.alcance()).await?;
        let empresas = self.repositorio.empresas_de(&mut c, sesion.usuario).await?;
        self.transacciones.confirmar(c).await?;
        Ok(empresas
            .into_iter()
            .filter(|e| e.estado_miembro != EstadoMiembro::Retirado)
            .map(solo_el_propietario_ve_el_motivo)
            .collect())
    }

    /// EMP-18 · Salir de una empresa. El propietario primero transfiere la propiedad.
    pub(crate) async fn salir(
        &self,
        sesion: &SesionActiva,
        empresa: IdEmpresa,
        ip: IpAddr,
    ) -> Result<(), ErrorEmpresas> {
        let mut c = self
            .transacciones
            .iniciar(Alcance::Empresa {
                empresa,
                usuario: sesion.usuario,
            })
            .await?;
        let mut miembro = self
            .repositorio
            .miembro(&mut c, empresa, sesion.usuario)
            .await?
            .filter(|m| m.estado != EstadoMiembro::Retirado)
            .ok_or(ErrorEmpresas::EmpresaNoEncontrada)?;
        let antes = miembro.estado;
        miembro.retirar()?;
        self.repositorio.guardar_miembro(&mut c, &miembro).await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, "miembro.salio", "miembro", sesion.usuario)
                .en_empresa(empresa)
                .por(sesion.usuario)
                .desde(ip)
                .antes(json!({ "estado": antes.clave() })),
        )
        .await?;
        self.avisar_cambio(&mut c, Some(empresa), "miembros").await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}

/// EMP-03 · El motivo de una inhabilitación (p. ej. «Falta de pago») es asunto del propietario: él habla con
/// la plataforma. El resto del equipo solo sabe que está inhabilitada y que hable con él.
fn solo_el_propietario_ve_el_motivo(mut empresa: MiEmpresa) -> MiEmpresa {
    if !empresa.es_propietario {
        empresa.motivo_suspension = None;
    }
    empresa
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use contratos::acceso::Rol;

    use crate::dominio::EstadoEmpresa;

    fn inhabilitada(es_propietario: bool, rol: Rol) -> MiEmpresa {
        MiEmpresa {
            id: IdEmpresa::nuevo(1),
            nombre: "Tienda".into(),
            estado_empresa: EstadoEmpresa::Suspendida,
            estado_miembro: EstadoMiembro::Activo,
            rol,
            es_propietario,
            permisos: Vec::new(),
            motivo_suspension: Some("Falta de pago".into()),
        }
    }

    #[test]
    fn solo_el_propietario_ve_por_que_la_inhabilitaron() {
        assert_eq!(
            solo_el_propietario_ve_el_motivo(inhabilitada(true, Rol::Administrador))
                .motivo_suspension
                .as_deref(),
            Some("Falta de pago")
        );
        for rol in [Rol::Administrador, Rol::Confirmador] {
            assert_eq!(
                solo_el_propietario_ve_el_motivo(inhabilitada(false, rol)).motivo_suspension,
                None
            );
        }
    }
}
