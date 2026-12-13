//! IDN-01 a IDN-03 e IDN-08: iniciar, resolver, cerrar y listar sesiones.

use auditoria::api::EntradaAuditoria;
use contratos::acceso::SesionActiva;
use jiff::Timestamp;
use nucleo::Alcance;
use plataforma::seguridad;

use super::puertos::{SesionListada, SesionNueva};
use super::{CasosDeUso, Credenciales, CuentaResumen, ErrorIdentidad, SesionIniciada};
use crate::dominio::{
    DURACION_BLOQUEO, DURACION_MAXIMA, INACTIVIDAD, INACTIVIDAD_RECORDARME, INTERVALO_TOQUE, MAXIMO_INTENTOS,
    MINUTOS_VENTANA_POR_IP,
};

const MODULO: &str = "identidad";

fn minutos_hasta(ahora: Timestamp, hasta: Timestamp) -> i64 {
    let segundos = hasta.duration_since(ahora).as_secs();
    ((segundos + 59) / 60).max(1)
}

impl<C: Send> CasosDeUso<C> {
    /// IDN-01 · Iniciar sesión. Las 5 contraseñas equivocadas seguidas bloquean la cuenta 15 minutos;
    /// la fila de la cuenta queda bloqueada mientras se decide, así que intentos en paralelo no
    /// saltan el límite. Los intentos fallidos se confirman aunque la respuesta sea un error.
    pub(crate) async fn iniciar_sesion(
        &self,
        credenciales: Credenciales,
    ) -> Result<SesionIniciada, ErrorIdentidad> {
        let ip = credenciales.ip.to_string();
        if self.intentos_ip.excedido(&ip) {
            return Err(ErrorIdentidad::DemasiadosIntentos {
                minutos: MINUTOS_VENTANA_POR_IP,
            });
        }
        let ahora = self.reloj.ahora();
        let usuario = credenciales.usuario.trim().to_lowercase();
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;

        let Some(cuenta) = self.cuentas.para_entrar(&mut contexto, &usuario).await? else {
            // Tarda lo mismo que con una cuenta real: no se revela si existe.
            let _ = seguridad::verificar_contrasena(credenciales.contrasena, None).await;
            self.intentos_ip.anotar_fallo(&ip);
            self.auditoria
                .registrar(
                    &mut contexto,
                    EntradaAuditoria::nueva(MODULO, "sesion.fallida", "cuenta", "desconocida")
                        .desde(credenciales.ip),
                )
                .await?;
            self.transacciones.confirmar(contexto).await?;
            return Err(ErrorIdentidad::CredencialesInvalidas);
        };

        if let Some(hasta) = cuenta.bloqueado_hasta
            && hasta > ahora
        {
            self.transacciones.confirmar(contexto).await?;
            return Err(ErrorIdentidad::DemasiadosIntentos {
                minutos: minutos_hasta(ahora, hasta),
            });
        }

        if !seguridad::verificar_contrasena(credenciales.contrasena, cuenta.hash.clone()).await {
            let intentos = cuenta.intentos_fallidos + 1;
            let bloqueo = (intentos >= MAXIMO_INTENTOS).then(|| ahora + DURACION_BLOQUEO);
            self.cuentas
                .anotar_fallo(
                    &mut contexto,
                    cuenta.id,
                    if bloqueo.is_some() { 0 } else { intentos },
                    bloqueo,
                )
                .await?;
            self.intentos_ip.anotar_fallo(&ip);
            let fallida = EntradaAuditoria::nueva(MODULO, "sesion.fallida", "cuenta", cuenta.id)
                .por(cuenta.id)
                .desde(credenciales.ip);
            self.auditoria.registrar(&mut contexto, fallida).await?;
            if bloqueo.is_some() {
                let bloqueada = EntradaAuditoria::nueva(MODULO, "sesion.bloqueada", "cuenta", cuenta.id)
                    .por(cuenta.id)
                    .desde(credenciales.ip);
                self.auditoria.registrar(&mut contexto, bloqueada).await?;
            }
            self.transacciones.confirmar(contexto).await?;
            return Err(match bloqueo {
                Some(hasta) => ErrorIdentidad::DemasiadosIntentos {
                    minutos: minutos_hasta(ahora, hasta),
                },
                None => ErrorIdentidad::CredencialesInvalidas,
            });
        }

        if !cuenta.activa {
            self.transacciones.confirmar(contexto).await?;
            return Err(ErrorIdentidad::CuentaBloqueada);
        }

        self.cuentas
            .anotar_acceso(&mut contexto, cuenta.id, ahora)
            .await?;
        let token = seguridad::token_nuevo()?;
        let vida = if credenciales.recordarme {
            INACTIVIDAD_RECORDARME
        } else {
            INACTIVIDAD
        };
        self.sesiones
            .crear(
                &mut contexto,
                SesionNueva {
                    usuario: cuenta.id,
                    huella: token.huella,
                    recordarme: credenciales.recordarme,
                    creada_en: ahora,
                    expira_en: ahora + vida,
                    ip: Some(ip),
                    agente_usuario: credenciales.agente_usuario.map(|a| a.chars().take(300).collect()),
                },
            )
            .await?;
        self.auditoria
            .registrar(
                &mut contexto,
                EntradaAuditoria::nueva(MODULO, "sesion.iniciada", "cuenta", cuenta.id)
                    .por(cuenta.id)
                    .desde(credenciales.ip),
            )
            .await?;
        self.transacciones.confirmar(contexto).await?;

        let max_edad = credenciales
            .recordarme
            .then(|| u64::try_from(INACTIVIDAD_RECORDARME.as_secs()).unwrap_or(0));
        Ok(SesionIniciada {
            token: token.valor,
            cuenta: CuentaResumen {
                id: cuenta.id,
                usuario,
                nombre: cuenta.nombre,
                es_superadministrador: cuenta.es_superadministrador,
            },
            max_edad,
        })
    }

    /// Resuelve el token de la cookie: sesión vigente de una cuenta activa. Extiende su vigencia
    /// (como mucho cada 5 minutos), sin pasar nunca de 30 días desde que se abrió.
    pub(crate) async fn resolver_sesion(&self, token: &str) -> Result<Option<SesionActiva>, ErrorIdentidad> {
        if !seguridad::parece_token(token) {
            return Ok(None);
        }
        let ahora = self.reloj.ahora();
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        let Some(sesion) = self
            .sesiones
            .vigente(&mut contexto, seguridad::huella(token), ahora)
            .await?
        else {
            self.transacciones.confirmar(contexto).await?;
            return Ok(None);
        };
        if ahora.duration_since(sesion.ultimo_uso_en) >= INTERVALO_TOQUE {
            let vida = if sesion.recordarme {
                INACTIVIDAD_RECORDARME
            } else {
                INACTIVIDAD
            };
            let expira_en = (ahora + vida).min(sesion.creada_en + DURACION_MAXIMA);
            self.sesiones
                .tocar(&mut contexto, sesion.id, ahora, expira_en)
                .await?;
        }
        self.transacciones.confirmar(contexto).await?;
        Ok(Some(SesionActiva {
            sesion: sesion.id,
            usuario: sesion.usuario,
            nombre: sesion.nombre,
            es_superadministrador: sesion.es_superadministrador,
        }))
    }

    /// IDN-02 · Cerrar sesión: la revoca en el servidor (sin error si ya no existía).
    pub(crate) async fn cerrar_sesion(&self, token: &str) -> Result<(), ErrorIdentidad> {
        if !seguridad::parece_token(token) {
            return Ok(());
        }
        let ahora = self.reloj.ahora();
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        self.sesiones
            .revocar_por_huella(&mut contexto, seguridad::huella(token), ahora)
            .await?;
        self.transacciones.confirmar(contexto).await?;
        Ok(())
    }

    /// IDN-08 · Mis sesiones abiertas.
    pub(crate) async fn mis_sesiones(
        &self,
        sesion: &SesionActiva,
    ) -> Result<Vec<SesionListada>, ErrorIdentidad> {
        let ahora = self.reloj.ahora();
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        let sesiones = self
            .sesiones
            .vigentes_de(&mut contexto, sesion.usuario, ahora)
            .await?;
        self.transacciones.confirmar(contexto).await?;
        Ok(sesiones)
    }

    /// IDN-08 · Cerrar otra de mis sesiones (p. ej. la de un celular perdido).
    pub(crate) async fn cerrar_mi_sesion(
        &self,
        sesion: &SesionActiva,
        otra: i64,
    ) -> Result<(), ErrorIdentidad> {
        let ahora = self.reloj.ahora();
        let mut contexto = self.transacciones.iniciar(Alcance::Global).await?;
        let cerrada = self
            .sesiones
            .revocar_una(&mut contexto, sesion.usuario, otra, ahora)
            .await?;
        self.transacciones.confirmar(contexto).await?;
        if cerrada {
            Ok(())
        } else {
            Err(ErrorIdentidad::SesionNoEncontrada)
        }
    }
}
