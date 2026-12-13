//! EMP-01, EMP-03 y EMP-04: crear una empresa (solo la superadministración o la consola), cambiar su
//! estado y listar las empresas con su uso. Corren en modo plataforma (ADR 0012). Las empresas no se
//! registran solas: solo un superadministrador las crea (02/12/2026).

use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::{Rol, SesionActiva};
use identidad::api::{DatosCuentaNueva, EnlaceGenerado, Proposito};
use nucleo::{Alcance, ErrorDeCampo, IdEmpresa, IdUsuario};
use serde_json::json;

use super::puertos::{EmpresaConUso, EmpresaNueva};
use super::{CasosDeUso, ErrorEmpresas, MODULO, recortar_nombre};
use crate::dominio::{EstadoEmpresa, EstadoMiembro, Miembro, motivo_suspension, nit, nombre_empresa};

/// Propietario de una empresa creada por la superadministración.
#[derive(Debug, Clone)]
pub(crate) enum Propietario {
    /// Una cuenta que ya existe (por su usuario).
    Existente { usuario: String },
    /// Una cuenta nueva, sin contraseña: recibe su enlace de activación.
    Nuevo { usuario: String, nombre: String },
}

#[derive(Debug, Clone)]
pub(crate) struct DatosEmpresaNueva {
    pub(crate) nombre: String,
    pub(crate) nit: Option<String>,
    pub(crate) propietario: Propietario,
    /// Llenar Envíos con las transportadoras, recomendaciones y oficinas de ejemplo (ENV-07).
    pub(crate) con_ejemplos: bool,
}

/// EMP-03 · Cambios de estado de una empresa. «Suspender» es inhabilitarla (p. ej. por falta de
/// pago): nadie entra y los datos se conservan; «Reactivar» la habilita de nuevo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CambioDeEstado {
    Suspender { motivo: String },
    Reactivar,
    Cerrar,
}

fn validar_empresa(nombre: &str, nit_texto: Option<&str>) -> Result<(String, Option<String>), ErrorEmpresas> {
    let mut errores = Vec::new();
    let nombre = nombre_empresa(nombre).map_err(|e| errores.push(e)).ok();
    let nit = nit(nit_texto).map_err(|e| errores.push(e)).ok().flatten();
    match nombre {
        Some(nombre) if errores.is_empty() => Ok((nombre, nit)),
        _ => Err(ErrorEmpresas::Datos(errores)),
    }
}

/// La ruta ya lo exige (`ConSuperadministrador`); el caso de uso lo vuelve a comprobar porque corre
/// en modo plataforma, sin el filtro por empresa de la base.
fn exigir_superadministrador(sesion: &SesionActiva) -> Result<(), ErrorEmpresas> {
    if sesion.es_superadministrador {
        Ok(())
    } else {
        Err(ErrorEmpresas::SinPermiso)
    }
}

impl<C: Send> CasosDeUso<C> {
    /// Crea al propietario como miembro activo y administrador.
    async fn alta_de_propietario(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usuario: IdUsuario,
        nombre: &str,
    ) -> Result<(), ErrorEmpresas> {
        let ahora = self.reloj.ahora();
        self.repositorio
            .crear_miembro(
                c,
                &Miembro {
                    empresa,
                    usuario,
                    nombre_visible: recortar_nombre(nombre),
                    rol: Rol::Administrador,
                    estado: EstadoMiembro::Activo,
                    es_propietario: true,
                    invitado_por: None,
                    aprobado_por: None,
                    aprobado_en: None,
                    ultimo_acceso_en: None,
                    creado_en: ahora,
                },
            )
            .await?;
        Ok(())
    }

    /// EMP-01 · Crear una empresa activa con su propietario (superadministración o consola). Si el
    /// propietario es nuevo, se devuelve su enlace de activación.
    pub(crate) async fn crear_empresa(
        &self,
        por: Option<&SesionActiva>,
        datos: DatosEmpresaNueva,
        ip: Option<IpAddr>,
    ) -> Result<(IdEmpresa, Option<EnlaceGenerado>), ErrorEmpresas> {
        if let Some(sesion) = por {
            exigir_superadministrador(sesion)?;
        }
        let (nombre, nit) = validar_empresa(&datos.nombre, datos.nit.as_deref())?;
        let ahora = self.reloj.ahora();
        let mut c = self.transacciones.iniciar(Alcance::Plataforma).await?;
        let (propietario, nombre_propietario, enlace) = match datos.propietario {
            Propietario::Existente { usuario } => {
                let cuenta = self
                    .cuentas
                    .buscar_por_usuario(&mut c, &usuario)
                    .await?
                    .ok_or_else(|| {
                        ErrorEmpresas::de_campo(ErrorDeCampo::nuevo(
                            "propietario",
                            "No existe una cuenta con ese usuario.",
                        ))
                    })?;
                (cuenta.id, cuenta.nombre, None)
            }
            Propietario::Nuevo { usuario, nombre } => {
                let id = self
                    .cuentas
                    .crear(
                        &mut c,
                        DatosCuentaNueva {
                            usuario,
                            nombre: nombre.clone(),
                            contrasena: None,
                        },
                    )
                    .await?;
                let enlace = self
                    .cuentas
                    .generar_enlace(&mut c, id, Proposito::Activacion, por.map(|s| s.usuario))
                    .await?;
                (id, nombre, Some(enlace))
            }
        };
        let empresa = self
            .repositorio
            .crear_empresa(
                &mut c,
                EmpresaNueva {
                    nombre: nombre.clone(),
                    nit: nit.clone(),
                    estado: EstadoEmpresa::Activa,
                    aprobada_por: por.map(|s| s.usuario),
                    aprobada_en: por.map(|_| ahora),
                },
            )
            .await?;
        self.alta_de_propietario(&mut c, empresa, propietario, &nombre_propietario)
            .await?;
        self.al_crear
            .empresa_creada(&mut c, empresa, datos.con_ejemplos)
            .await?;
        let mut entrada = EntradaAuditoria::nueva(MODULO, "empresa.creada", "empresa", empresa)
            .en_empresa(empresa)
            .despues(json!({
                "nombre": nombre,
                "nit": nit,
                "propietario": propietario.valor(),
                "con_ejemplos": datos.con_ejemplos,
            }));
        if let Some(sesion) = por {
            entrada = entrada.por(sesion.usuario);
        }
        if let Some(ip) = ip {
            entrada = entrada.desde(ip);
        }
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, None, "empresas").await?;
        self.transacciones.confirmar(c).await?;
        Ok((empresa, enlace))
    }

    /// EMP-03 · Inhabilitar, habilitar o cerrar una empresa (superadministración).
    pub(crate) async fn cambiar_estado_empresa(
        &self,
        superadministrador: &SesionActiva,
        empresa: IdEmpresa,
        cambio: CambioDeEstado,
        ip: IpAddr,
    ) -> Result<(), ErrorEmpresas> {
        exigir_superadministrador(superadministrador)?;
        let ahora = self.reloj.ahora();
        let mut c = self.transacciones.iniciar(Alcance::Plataforma).await?;
        let mut registro = self
            .repositorio
            .empresa(&mut c, empresa)
            .await?
            .ok_or(ErrorEmpresas::EmpresaNoEncontrada)?;
        let antes = registro.estado;
        let accion = match cambio {
            CambioDeEstado::Suspender { motivo } => {
                let motivo = motivo_suspension(&motivo).map_err(ErrorEmpresas::de_campo)?;
                registro.suspender(motivo, ahora)?;
                "empresa.suspendida"
            }
            CambioDeEstado::Reactivar => {
                registro.reactivar()?;
                "empresa.reactivada"
            }
            CambioDeEstado::Cerrar => {
                registro.cerrar()?;
                "empresa.cerrada"
            }
        };
        self.repositorio.guardar_empresa(&mut c, &registro).await?;
        self.auditar(
            &mut c,
            EntradaAuditoria::nueva(MODULO, accion, "empresa", empresa)
                .en_empresa(empresa)
                .por(superadministrador.usuario)
                .desde(ip)
                .antes(json!({ "estado": antes.clave() }))
                .despues(json!({ "estado": registro.estado.clave(), "motivo": registro.motivo_suspension })),
        )
        .await?;
        self.avisar_cambio(&mut c, None, "empresas").await?;
        self.avisar_cambio(&mut c, Some(empresa), "empresa").await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// EMP-04 · Las empresas de la plataforma con su uso.
    pub(crate) async fn empresas_de_la_plataforma(
        &self,
        superadministrador: &SesionActiva,
    ) -> Result<Vec<EmpresaConUso>, ErrorEmpresas> {
        exigir_superadministrador(superadministrador)?;
        let mut c = self.transacciones.iniciar(Alcance::Plataforma).await?;
        let empresas = self.repositorio.empresas_con_uso(&mut c).await?;
        self.transacciones.confirmar(c).await?;
        Ok(empresas)
    }
}
