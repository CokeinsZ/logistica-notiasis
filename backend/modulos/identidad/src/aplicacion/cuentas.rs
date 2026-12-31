//! IDN-04, IDN-05 e IDN-09: cambiar la contraseña, usar un enlace, crear superadministradores; y la
//! API de cuentas que usa `empresas` (crear cuentas y enlaces dentro de su transacción).

use std::net::IpAddr;

use async_trait::async_trait;
use auditoria::api::EntradaAuditoria;
use contratos::acceso::SesionActiva;
use nucleo::{Alcance, ErrorDeCampo, ErrorPersistencia, IdUsuario};
use plataforma::seguridad;

use super::puertos::{CuentaNueva, EnlaceNuevo, Proposito, SesionNueva};
use super::{CasosDeUso, CuentaResumen, ErrorIdentidad, SesionIniciada};
use crate::api::{CuentaPublica, Cuentas, DatosCuentaNueva, EnlaceGenerado};
use crate::dominio::{
    ContrasenaNueva, INACTIVIDAD, MINUTOS_VENTANA_POR_IP, NombreDeUsuario, NombrePersona,
    VIGENCIA_ACTIVACION, VIGENCIA_RECUPERACION,
};

const MODULO: &str = "identidad";

/// Lo que se muestra al abrir un enlace (antes de definir la contraseña).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnlaceConsultado {
    pub(crate) proposito: Proposito,
    pub(crate) usuario: String,
    pub(crate) nombre: String,
}

impl<C: Send> CasosDeUso<C> {
    /// IDN-04 · Cambiar mi contraseña: exige la actual y cierra mis demás sesiones. Con una sesión
    /// robada, la actual se podría adivinar aquí: cada error cuenta en el mismo límite por IP que al
    /// entrar.
    pub(crate) async fn cambiar_contrasena(
        &self,
        sesion: &SesionActiva,
        actual: String,
        nueva: String,
        ip: IpAddr,
    ) -> Result<(), ErrorIdentidad> {
        let ip_texto = ip.to_string();
        if self.intentos_ip.excedido(&ip_texto) {
            return Err(ErrorIdentidad::DemasiadosIntentos {
                minutos: MINUTOS_VENTANA_POR_IP,
            });
        }
        let ahora = self.reloj.ahora();
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        let cuenta = self
            .cuentas
            .por_id(&mut contexto, sesion.usuario)
            .await?
            .ok_or(ErrorIdentidad::SesionInvalida)?;
        let guardada = self.cuentas.huella_de(&mut contexto, sesion.usuario).await?;
        if !seguridad::verificar_contrasena(actual, guardada).await {
            self.intentos_ip.anotar_fallo(&ip_texto);
            return Err(ErrorIdentidad::de_campo(ErrorDeCampo::nuevo(
                "actual",
                "La contraseña actual no es correcta.",
            )));
        }
        let nueva =
            ContrasenaNueva::nueva(&nueva, Some(&cuenta.usuario)).map_err(ErrorIdentidad::de_campo)?;
        let hash = seguridad::cifrar_contrasena(nueva.exponer().to_owned()).await?;
        self.cuentas
            .cambiar_contrasena(&mut contexto, sesion.usuario, &hash)
            .await?;
        self.sesiones
            .revocar_de(&mut contexto, sesion.usuario, Some(sesion.sesion), ahora)
            .await?;
        self.auditoria
            .registrar(
                &mut contexto,
                EntradaAuditoria::nueva(MODULO, "cuenta.contrasena_cambiada", "cuenta", sesion.usuario)
                    .por(sesion.usuario)
                    .desde(ip),
            )
            .await?;
        self.transacciones.confirmar(contexto).await?;
        Ok(())
    }

    /// IDN-05 · Ver a quién pertenece un enlace (para saludar antes de pedir la contraseña).
    pub(crate) async fn consultar_enlace(&self, codigo: &str) -> Result<EnlaceConsultado, ErrorIdentidad> {
        if !seguridad::parece_token(codigo) {
            return Err(ErrorIdentidad::EnlaceInvalido);
        }
        let ahora = self.reloj.ahora();
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        let enlace = self
            .enlaces
            .vigente(&mut contexto, seguridad::huella(codigo), ahora)
            .await?
            .ok_or(ErrorIdentidad::EnlaceInvalido)?;
        self.transacciones.confirmar(contexto).await?;
        Ok(EnlaceConsultado {
            proposito: enlace.proposito,
            usuario: enlace.usuario,
            nombre: enlace.nombre,
        })
    }

    /// IDN-05 · Usar un enlace de activación o restablecimiento: define la contraseña, anula los
    /// demás enlaces, cierra todas las sesiones y abre una nueva.
    pub(crate) async fn usar_enlace(
        &self,
        codigo: &str,
        contrasena: String,
        ip: IpAddr,
        agente_usuario: Option<String>,
    ) -> Result<SesionIniciada, ErrorIdentidad> {
        if !seguridad::parece_token(codigo) {
            return Err(ErrorIdentidad::EnlaceInvalido);
        }
        let ahora = self.reloj.ahora();
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        let enlace = self
            .enlaces
            .vigente(&mut contexto, seguridad::huella(codigo), ahora)
            .await?
            .ok_or(ErrorIdentidad::EnlaceInvalido)?;
        let cuenta = self
            .cuentas
            .por_id(&mut contexto, enlace.cuenta)
            .await?
            .ok_or(ErrorIdentidad::EnlaceInvalido)?;
        // Si la cuenta está bloqueada o la contraseña no sirve, no se toca nada: la transacción se
        // descarta y el enlace sigue vigente.
        if !cuenta.activa {
            return Err(ErrorIdentidad::CuentaBloqueada);
        }
        let nueva =
            ContrasenaNueva::nueva(&contrasena, Some(&enlace.usuario)).map_err(ErrorIdentidad::de_campo)?;
        let hash = seguridad::cifrar_contrasena(nueva.exponer().to_owned()).await?;
        self.cuentas
            .cambiar_contrasena(&mut contexto, enlace.cuenta, &hash)
            .await?;
        self.enlaces.marcar_usado(&mut contexto, enlace.id, ahora).await?;
        self.enlaces
            .anular_de(&mut contexto, enlace.cuenta, ahora)
            .await?;
        self.sesiones
            .revocar_de(&mut contexto, enlace.cuenta, None, ahora)
            .await?;
        self.auditoria
            .registrar(
                &mut contexto,
                EntradaAuditoria::nueva(MODULO, "cuenta.enlace_usado", "cuenta", enlace.cuenta)
                    .por(enlace.cuenta)
                    .desde(ip)
                    .despues(serde_json::json!({ "proposito": enlace.proposito.clave() })),
            )
            .await?;
        let token = seguridad::token_nuevo()?;
        self.sesiones
            .crear(
                &mut contexto,
                SesionNueva {
                    usuario: cuenta.id,
                    huella: token.huella,
                    recordarme: false,
                    creada_en: ahora,
                    expira_en: ahora + INACTIVIDAD,
                    ip: Some(ip.to_string()),
                    agente_usuario: agente_usuario.map(|a| a.chars().take(300).collect()),
                },
            )
            .await?;
        self.cuentas
            .anotar_acceso(&mut contexto, cuenta.id, ahora)
            .await?;
        self.transacciones.confirmar(contexto).await?;
        Ok(SesionIniciada {
            token: token.valor,
            cuenta: CuentaResumen {
                id: cuenta.id,
                usuario: cuenta.usuario,
                nombre: cuenta.nombre,
                es_superadministrador: cuenta.es_superadministrador,
            },
            max_edad: None,
        })
    }

    /// IDN-09 · Crear un superadministrador desde la consola, o convertir en superadministradora una
    /// cuenta que ya existe. Una cuenta nueva queda sin contraseña: se devuelve su enlace de activación.
    pub(crate) async fn crear_superadministrador(
        &self,
        usuario: &str,
        nombre: &str,
    ) -> Result<(IdUsuario, Option<EnlaceGenerado>), ErrorIdentidad> {
        let usuario = NombreDeUsuario::nuevo(usuario).map_err(ErrorIdentidad::de_campo)?;
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        let (cuenta, enlace) = match self
            .cuentas
            .por_usuario(&mut contexto, usuario.como_texto())
            .await?
        {
            Some(existente) => {
                self.cuentas
                    .hacer_superadministrador(&mut contexto, existente.id)
                    .await?;
                (existente.id, None)
            }
            None => {
                let nombre = NombrePersona::nuevo(nombre).map_err(ErrorIdentidad::de_campo)?;
                let id = self
                    .cuentas
                    .crear(
                        &mut contexto,
                        CuentaNueva {
                            usuario,
                            nombre,
                            hash: None,
                            es_superadministrador: true,
                        },
                    )
                    .await?;
                let enlace = self
                    .generar(&mut contexto, id, Proposito::Activacion, None)
                    .await?;
                (id, Some(enlace))
            }
        };
        self.auditoria
            .registrar(
                &mut contexto,
                EntradaAuditoria::nueva(MODULO, "cuenta.superadministrador", "cuenta", cuenta),
            )
            .await?;
        self.transacciones.confirmar(contexto).await?;
        Ok((cuenta, enlace))
    }

    /// Soporte · `notiasis enlace-acceso`: enlace para cualquier cuenta, también la del propietario de
    /// una empresa, la de un superadministrador o la de quien trabaja con varias empresas (desde la
    /// app nadie se los genera). De activación si la cuenta no tiene contraseña; si no, de
    /// restablecimiento.
    pub(crate) async fn enlace_desde_consola(&self, usuario: &str) -> Result<EnlaceGenerado, ErrorIdentidad> {
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        let cuenta = self
            .cuentas
            .por_usuario(&mut contexto, &usuario.trim().to_lowercase())
            .await?
            .ok_or(ErrorIdentidad::CuentaNoEncontrada)?;
        let proposito = if cuenta.tiene_contrasena {
            Proposito::Recuperacion
        } else {
            Proposito::Activacion
        };
        let enlace = self.generar(&mut contexto, cuenta.id, proposito, None).await?;
        self.auditoria
            .registrar(
                &mut contexto,
                EntradaAuditoria::nueva(MODULO, "cuenta.enlace_generado", "cuenta", cuenta.id)
                    .despues(serde_json::json!({ "proposito": proposito, "origen": "consola" })),
            )
            .await?;
        self.transacciones.confirmar(contexto).await?;
        Ok(enlace)
    }

    /// Crea un enlace nuevo (y anula los anteriores sin usar de la cuenta).
    async fn generar(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        proposito: Proposito,
        creado_por: Option<IdUsuario>,
    ) -> Result<EnlaceGenerado, ErrorIdentidad> {
        let ahora = self.reloj.ahora();
        let vigencia = match proposito {
            Proposito::Activacion => VIGENCIA_ACTIVACION,
            Proposito::Recuperacion => VIGENCIA_RECUPERACION,
        };
        let token = seguridad::token_nuevo()?;
        self.enlaces.anular_de(contexto, cuenta, ahora).await?;
        self.enlaces
            .crear(
                contexto,
                EnlaceNuevo {
                    cuenta,
                    proposito,
                    huella: token.huella,
                    creado_por,
                    creado_en: ahora,
                    expira_en: ahora + vigencia,
                },
            )
            .await?;
        Ok(EnlaceGenerado {
            codigo: token.valor,
            proposito,
            expira_en: ahora + vigencia,
        })
    }
}

impl From<super::puertos::Cuenta> for CuentaPublica {
    fn from(cuenta: super::puertos::Cuenta) -> Self {
        Self {
            id: cuenta.id,
            usuario: cuenta.usuario,
            nombre: cuenta.nombre,
            activa: cuenta.activa,
            tiene_contrasena: cuenta.tiene_contrasena,
            es_superadministrador: cuenta.es_superadministrador,
        }
    }
}

#[async_trait]
impl<C: Send> Cuentas<C> for CasosDeUso<C> {
    async fn crear(&self, contexto: &mut C, datos: DatosCuentaNueva) -> Result<IdUsuario, ErrorIdentidad> {
        let mut errores = Vec::new();
        let usuario = NombreDeUsuario::nuevo(&datos.usuario)
            .map_err(|e| errores.push(e))
            .ok();
        let nombre = NombrePersona::nuevo(&datos.nombre)
            .map_err(|e| errores.push(e))
            .ok();
        let contrasena = match &datos.contrasena {
            Some(texto) => ContrasenaNueva::nueva(texto, Some(&datos.usuario.trim().to_lowercase()))
                .map_err(|e| errores.push(e))
                .ok(),
            None => None,
        };
        let (Some(usuario), Some(nombre), true) = (usuario, nombre, errores.is_empty()) else {
            return Err(ErrorIdentidad::Datos(errores));
        };
        let hash = match contrasena {
            Some(c) => Some(seguridad::cifrar_contrasena(c.exponer().to_owned()).await?),
            None => None,
        };
        Ok(self
            .cuentas
            .crear(
                contexto,
                CuentaNueva {
                    usuario,
                    nombre,
                    hash,
                    es_superadministrador: false,
                },
            )
            .await?)
    }

    async fn buscar(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
    ) -> Result<Option<CuentaPublica>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .por_id(contexto, cuenta)
            .await?
            .map(CuentaPublica::from))
    }

    async fn buscar_por_usuario(
        &self,
        contexto: &mut C,
        usuario: &str,
    ) -> Result<Option<CuentaPublica>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .por_usuario(contexto, &usuario.trim().to_lowercase())
            .await?
            .map(CuentaPublica::from))
    }

    async fn buscar_varias(
        &self,
        contexto: &mut C,
        cuentas: &[IdUsuario],
    ) -> Result<Vec<CuentaPublica>, ErrorPersistencia> {
        Ok(self
            .cuentas
            .varias(contexto, cuentas)
            .await?
            .into_iter()
            .map(CuentaPublica::from)
            .collect())
    }

    async fn generar_enlace(
        &self,
        contexto: &mut C,
        cuenta: IdUsuario,
        proposito: Proposito,
        creado_por: Option<IdUsuario>,
    ) -> Result<EnlaceGenerado, ErrorIdentidad> {
        self.generar(contexto, cuenta, proposito, creado_por).await
    }

    async fn superadministradores(&self, contexto: &mut C) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        self.cuentas.superadministradores(contexto).await
    }

    async fn cerrar_sesiones(&self, contexto: &mut C, cuenta: IdUsuario) -> Result<u64, ErrorPersistencia> {
        self.sesiones
            .revocar_de(contexto, cuenta, None, self.reloj.ahora())
            .await
    }
}
