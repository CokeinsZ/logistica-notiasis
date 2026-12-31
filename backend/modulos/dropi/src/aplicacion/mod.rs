//! Casos de uso de las pantallas de `dropi`. Dependen de puertos (traits), nunca de SQLx, de Axum ni de la API
//! de Dropi: lo que habla con Dropi es el worker (`infraestructura::sincronizador`).
//!
//! - Cuentas (DRO-01, DRO-02 y DRO-14): conectar, configurar y probar; el token nunca sale.
//! - Sincronización (DRO-06 a DRO-10): pedirla sin quedarse esperando, refrescar un pedido y ver su estado
//!   y sus ejecuciones.

pub(crate) mod errores;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use notificaciones::api::{Evento, Eventos};
use nucleo::{ErrorDeCampo, ErrorPersistencia, IdEmpresa, IdUsuario, Reloj, Transacciones, ZONA_HORARIA};
use serde_json::json;
use trabajos::api::{NuevoTrabajo, Trabajos};

pub(crate) use self::errores::ErrorDropi;
use self::puertos::{
    Cifrado, Conciliacion, Cuenta, CuentaNueva, EdicionDeCuenta, Ejecucion, Pais, RepositorioDropi, Solicitud,
};
use crate::dominio::calendario::dias_de_conciliacion_pedida;
use crate::dominio::{Configuracion, TokenDropi};

pub(crate) const MODULO: &str = "dropi";
/// Tema de los cambios en vivo de las pantallas de Dropi.
pub(crate) const TEMA: &str = "dropi";

/// Los trabajos del worker de este módulo.
pub(crate) const TRABAJO_SINCRONIZAR: &str = "dropi.sincronizar";
pub(crate) const TRABAJO_PROBAR: &str = "dropi.probar_cuenta";
/// Lo que pide una persona sale antes que lo planificado (100).
const PRIORIDAD_DE_PERSONA: i16 = 10;

/// Cuántas ejecuciones se muestran.
pub(crate) const LIMITE_EJECUCIONES: u32 = 50;
/// Días de conciliación que se muestran en el estado.
const DIAS_DE_CONCILIACIONES: i32 = 14;
/// El historial más viejo que se puede pedir.
const HISTORIAL_MINIMO: Date = date(2020, 1, 1);

/// El trabajo de sincronizar una cuenta: uno activo por cuenta.
pub(crate) fn trabajo_de_sincronizar(
    empresa: IdEmpresa,
    cuenta: i64,
    persona: Option<IdUsuario>,
) -> NuevoTrabajo {
    let mut trabajo = NuevoTrabajo::nuevo(
        TRABAJO_SINCRONIZAR,
        json!({ "cuenta": cuenta, "solicitada": persona.is_some() }),
    );
    trabajo.empresa = Some(empresa);
    trabajo.clave_activa = Some(format!("{TRABAJO_SINCRONIZAR}:{cuenta}"));
    trabajo.solicitado_por = persona;
    // La vuelta anota sus propias fallas en la cuenta: el trabajo solo se reintenta si falla la base.
    trabajo.max_intentos = 3;
    if persona.is_some() {
        trabajo.prioridad = PRIORIDAD_DE_PERSONA;
    }
    trabajo
}

pub(crate) fn trabajo_de_probar(empresa: IdEmpresa, cuenta: i64, persona: IdUsuario) -> NuevoTrabajo {
    let mut trabajo = NuevoTrabajo::nuevo(TRABAJO_PROBAR, json!({ "cuenta": cuenta }));
    trabajo.empresa = Some(empresa);
    trabajo.clave_activa = Some(format!("{TRABAJO_PROBAR}:{cuenta}"));
    trabajo.solicitado_por = Some(persona);
    trabajo.prioridad = PRIORIDAD_DE_PERSONA;
    trabajo.max_intentos = 2;
    trabajo
}

/// La zona horaria de una cuenta (la de su país); si no se conoce, la de Colombia.
pub(crate) fn zona_de(nombre: &str) -> TimeZone {
    TimeZone::get(nombre).unwrap_or_else(|_| ZONA_HORARIA.clone())
}

/// Lo que escribe el administrador al conectar una cuenta.
#[derive(Debug, Clone)]
pub(crate) struct DatosDeCuenta {
    pub(crate) nombre: String,
    pub(crate) pais: String,
    pub(crate) token: String,
    pub(crate) historial_desde: Option<Date>,
    pub(crate) configuracion: Configuracion,
}

/// Lo que puede cambiar de una cuenta. `token: None` deja el que tiene.
#[derive(Debug, Clone)]
pub(crate) struct DatosDeEdicion {
    pub(crate) nombre: String,
    pub(crate) token: Option<String>,
    pub(crate) activa: bool,
    pub(crate) historial_desde: Option<Date>,
    pub(crate) configuracion: Configuracion,
}

/// Qué sincronización pide una persona (DRO-06, DRO-08 y DRO-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TipoDeSincronizacion {
    /// «Traer de Dropi»: pendientes, nuevos y cambios ya.
    Rapida,
    /// Revisar los 7 días anteriores y corregir (solo administradores).
    Conciliacion,
    /// Volver a traer el historial (solo administradores).
    Historial,
}

/// El estado de la sincronización de la empresa (DRO-09).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EstadoDeSincronizacion {
    pub(crate) cuentas: Vec<Cuenta>,
    pub(crate) conciliaciones: Vec<Conciliacion>,
}

/// Por qué una cuenta no sincroniza ahora (`None`: sí sincroniza).
pub(crate) fn motivo_de_detencion(cuenta: &Cuenta, ahora: Timestamp) -> Option<String> {
    if !cuenta.activa {
        Some(format!("La cuenta «{}» está desactivada.", cuenta.nombre))
    } else if cuenta.token_rechazado_en.is_some() {
        Some(format!(
            "Dropi rechazó el token de la cuenta «{}». Pega uno nuevo para seguir.",
            cuenta.nombre
        ))
    } else if cuenta.pausada_hasta.is_some_and(|p| p > ahora) {
        Some(format!(
            "La cuenta «{}» está en pausa por fallas seguidas. Se reanuda sola en unos minutos, o al guardarla.",
            cuenta.nombre
        ))
    } else {
        None
    }
}

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioDropi<C>>,
    pub(crate) cifrado: Arc<dyn Cifrado>,
    pub(crate) trabajos: Arc<dyn Trabajos<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
    pub(crate) reloj: Arc<dyn Reloj>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

fn exigir_administrador(actor: &ActorDeEmpresa) -> Result<(), ErrorDropi> {
    if actor.es_administrador() {
        Ok(())
    } else {
        Err(ErrorDropi::SinPermiso)
    }
}

/// Ver el estado o pedir «Traer de Dropi»: `ver_pedidos` o `gestionar_pedidos` (DRO-06, DRO-09).
fn exigir_pedidos(actor: &ActorDeEmpresa) -> Result<(), ErrorDropi> {
    if actor.puede(Permiso::VerPedidos) || actor.puede(Permiso::GestionarPedidos) {
        Ok(())
    } else {
        Err(ErrorDropi::SinPermiso)
    }
}

fn validar_nombre(nombre: &str, errores: &mut Vec<ErrorDeCampo>) -> String {
    nucleo::texto::obligatorio("nombre", nombre, 2..=60, "Escribe un nombre de 2 a 60 letras.")
        .map_err(|e| errores.push(e))
        .unwrap_or_default()
}

fn validar_configuracion(configuracion: Configuracion, errores: &mut Vec<ErrorDeCampo>) {
    if let Err(e) = configuracion.validar() {
        errores.extend(e);
    }
}

fn validar_historial(desde: Option<Date>, hoy: Date, errores: &mut Vec<ErrorDeCampo>) {
    if desde.is_some_and(|d| d > hoy || d < HISTORIAL_MINIMO) {
        errores.push(ErrorDeCampo::nuevo(
            "historial_desde",
            "Elige un día desde el 1 de enero de 2020 hasta hoy.",
        ));
    }
}

fn validar_token(token: &str, errores: &mut Vec<ErrorDeCampo>) -> Option<TokenDropi> {
    TokenDropi::nuevo(token).map_err(|e| errores.push(e)).ok()
}

/// Lo que queda en la auditoría de una cuenta: nunca el token, solo sus últimos 4.
fn para_auditoria(cuenta: &Cuenta) -> serde_json::Value {
    let c = cuenta.configuracion;
    json!({
        "nombre": cuenta.nombre,
        "pais": cuenta.pais,
        "token_final": cuenta.token_final,
        "activa": cuenta.activa,
        "historial_desde": cuenta.historial_desde.map(|d| d.to_string()),
        "nuevos_dia_min": c.nuevos_dia_min,
        "nuevos_noche_min": c.nuevos_noche_min,
        "cambios_dia_min": c.cambios_dia_min,
        "cambios_noche_min": c.cambios_noche_min,
        "pendientes_dia_min": c.pendientes_dia_min,
        "dia_desde": c.dia_desde,
        "dia_hasta": c.dia_hasta,
    })
}

/// El nombre de una cuenta choca con otra de la empresa (la cuenta o su fuente de pedidos).
fn nombre_repetido(error: ErrorPersistencia) -> ErrorDropi {
    match &error {
        ErrorPersistencia::Duplicado { restriccion }
            if restriccion == "cuenta_nombre_uk" || restriccion == "fuente_nombre_uk" =>
        {
            ErrorDropi::NombreRepetido
        }
        _ => error.into(),
    }
}

impl<C: Send> CasosDeUso<C> {
    fn evento(empresa: IdEmpresa) -> Evento {
        Evento {
            empresa: Some(empresa.valor()),
            tema: TEMA,
        }
    }

    /// Los países donde se puede conectar una cuenta (ADR 0014).
    pub(crate) async fn paises(&self, actor: &ActorDeEmpresa) -> Result<Vec<Pais>, ErrorDropi> {
        exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let paises = self.repositorio.paises(&mut c).await?;
        self.transacciones.confirmar(c).await?;
        Ok(paises)
    }

    /// DRO-01 · Las cuentas de Dropi de la empresa (sin el token).
    pub(crate) async fn cuentas(&self, actor: &ActorDeEmpresa) -> Result<Vec<Cuenta>, ErrorDropi> {
        exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let cuentas = self.repositorio.cuentas(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(cuentas)
    }

    /// DRO-01, DRO-02 y DRO-14 · Conecta una cuenta: guarda el token cifrado, crea su fuente de pedidos y
    /// pide probarlo. Si tiene fecha de historial, empieza a traerlo ya (DRO-05).
    pub(crate) async fn crear_cuenta(
        &self,
        actor: &ActorDeEmpresa,
        datos: DatosDeCuenta,
        ip: IpAddr,
    ) -> Result<Cuenta, ErrorDropi> {
        exigir_administrador(actor)?;
        let mut errores = Vec::new();
        let nombre = validar_nombre(&datos.nombre, &mut errores);
        let token = validar_token(&datos.token, &mut errores);
        validar_configuracion(datos.configuracion, &mut errores);
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let paises = self.repositorio.paises(&mut c).await?;
        let pais = paises.iter().find(|p| p.codigo == datos.pais.trim()).map(|p| {
            let hoy = zona_de(&p.zona_horaria).to_datetime(self.reloj.ahora()).date();
            (p, hoy)
        });
        match pais {
            Some((_, hoy)) => validar_historial(datos.historial_desde, hoy, &mut errores),
            None => errores.push(ErrorDeCampo::nuevo(
                "pais",
                "Elige uno de los países de la lista.",
            )),
        }
        let (Some(token), Some((pais, hoy)), true) = (token, pais, errores.is_empty()) else {
            return Err(ErrorDropi::Datos(errores));
        };
        let id = self.repositorio.nuevo_id(&mut c).await?;
        let cifrado = self
            .cifrado
            .cifrar_token(&token, actor.empresa, id)
            .map_err(|e| {
                tracing::error!(error = %e, "no se pudo cifrar un token de Dropi");
                ErrorDropi::Cifrado
            })?;
        let nueva = CuentaNueva {
            id,
            empresa: actor.empresa,
            nombre,
            pais: pais.codigo.clone(),
            token: cifrado,
            configuracion: datos.configuracion,
            historial_desde: datos.historial_desde,
            hoy,
            autor: actor.usuario,
        };
        self.repositorio
            .crear(&mut c, &nueva)
            .await
            .map_err(nombre_repetido)?;
        let cuenta = self
            .repositorio
            .cuenta(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorDropi::CuentaNoEncontrada)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "cuenta.creada", "cuenta_dropi", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(para_auditoria(&cuenta));
        self.auditoria.registrar(&mut c, entrada).await?;
        self.trabajos
            .encolar_o_adelantar(&mut c, trabajo_de_probar(actor.empresa, id, actor.usuario))
            .await?;
        self.eventos.publicar(&mut c, Self::evento(actor.empresa)).await?;
        self.transacciones.confirmar(c).await?;
        Ok(cuenta)
    }

    /// DRO-02 · Cambia el nombre, la configuración, el historial, si está activa o el token. Guardarla quita la
    /// pausa por fallas (DRO-11); con un token nuevo se olvida el rechazo del anterior y se vuelve a probar.
    pub(crate) async fn editar_cuenta(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        datos: DatosDeEdicion,
        ip: IpAddr,
    ) -> Result<Cuenta, ErrorDropi> {
        exigir_administrador(actor)?;
        let mut errores = Vec::new();
        let nombre = validar_nombre(&datos.nombre, &mut errores);
        let token = match datos.token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            Some(t) => validar_token(t, &mut errores).map(Some),
            None => Some(None),
        };
        validar_configuracion(datos.configuracion, &mut errores);
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .cuenta(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorDropi::CuentaNoEncontrada)?;
        let hoy = zona_de(&antes.zona_horaria)
            .to_datetime(self.reloj.ahora())
            .date();
        validar_historial(datos.historial_desde, hoy, &mut errores);
        let (Some(token), true) = (token, errores.is_empty()) else {
            return Err(ErrorDropi::Datos(errores));
        };
        let token_cambiado = token.is_some();
        let token = token
            .map(|t| self.cifrado.cifrar_token(&t, actor.empresa, id))
            .transpose()
            .map_err(|e| {
                tracing::error!(error = %e, "no se pudo cifrar un token de Dropi");
                ErrorDropi::Cifrado
            })?;
        let edicion = EdicionDeCuenta {
            nombre,
            token,
            activa: datos.activa,
            configuracion: datos.configuracion,
            historial_desde: datos.historial_desde,
            autor: actor.usuario,
        };
        let editada = self
            .repositorio
            .editar(&mut c, actor.empresa, id, version, &edicion)
            .await
            .map_err(nombre_repetido)?;
        if !editada {
            return Err(ErrorDropi::Cambiado);
        }
        let despues = self
            .repositorio
            .cuenta(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorDropi::CuentaNoEncontrada)?;
        let mut valores = para_auditoria(&despues);
        valores["token_cambiado"] = json!(token_cambiado);
        let entrada = EntradaAuditoria::nueva(MODULO, "cuenta.editada", "cuenta_dropi", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&antes))
            .despues(valores);
        self.auditoria.registrar(&mut c, entrada).await?;
        if token_cambiado {
            self.trabajos
                .encolar_o_adelantar(&mut c, trabajo_de_probar(actor.empresa, id, actor.usuario))
                .await?;
        }
        self.eventos.publicar(&mut c, Self::evento(actor.empresa)).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    /// DRO-14 · Pide probar el token (lo hace el worker en segundos; el resultado queda en la cuenta).
    pub(crate) async fn probar_cuenta(&self, actor: &ActorDeEmpresa, id: i64) -> Result<(), ErrorDropi> {
        exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        self.repositorio
            .cuenta(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorDropi::CuentaNoEncontrada)?;
        self.trabajos
            .encolar_o_adelantar(&mut c, trabajo_de_probar(actor.empresa, id, actor.usuario))
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// DRO-09 · Cómo va la sincronización de cada cuenta y las conciliaciones de los últimos días (con una tienda
    /// elegida, solo las de su cuenta).
    pub(crate) async fn estado(&self, actor: &ActorDeEmpresa) -> Result<EstadoDeSincronizacion, ErrorDropi> {
        exigir_pedidos(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut cuentas = self.repositorio.cuentas(&mut c, actor.empresa).await?;
        cuentas.retain(|x| actor.ve_tienda(x.fuente));
        let hoy = ZONA_HORARIA.to_datetime(self.reloj.ahora()).date();
        let conciliaciones = self
            .repositorio
            .conciliaciones(
                &mut c,
                actor.empresa,
                hoy.saturating_sub(DIAS_DE_CONCILIACIONES.days()),
            )
            .await?;
        self.transacciones.confirmar(c).await?;
        let conciliaciones = conciliaciones
            .into_iter()
            .filter(|k| cuentas.iter().any(|x| x.id == k.cuenta))
            .collect();
        Ok(EstadoDeSincronizacion {
            cuentas,
            conciliaciones,
        })
    }

    /// DRO-09 · Las últimas vueltas de la sincronización (de una cuenta o de todas).
    pub(crate) async fn ejecuciones(
        &self,
        actor: &ActorDeEmpresa,
        cuenta: Option<i64>,
    ) -> Result<Vec<Ejecucion>, ErrorDropi> {
        exigir_pedidos(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let ejecuciones = self
            .repositorio
            .ejecuciones(&mut c, actor.empresa, cuenta, LIMITE_EJECUCIONES)
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(ejecuciones)
    }

    /// DRO-06, DRO-08 y DRO-10 · Pide una sincronización sin quedarse esperando: la anota en la cuenta y
    /// adelanta su trabajo. «Traer de Dropi» lo puede pedir quien ve o gestiona pedidos; conciliar y recargar
    /// el historial, solo un administrador. Sin `cuenta`, todas las que sincronizan (con una tienda elegida, la
    /// suya). Devuelve cuántas cuentas.
    pub(crate) async fn sincronizar(
        &self,
        actor: &ActorDeEmpresa,
        tipo: TipoDeSincronizacion,
        cuenta: Option<i64>,
    ) -> Result<u32, ErrorDropi> {
        match tipo {
            TipoDeSincronizacion::Rapida => exigir_pedidos(actor)?,
            TipoDeSincronizacion::Conciliacion | TipoDeSincronizacion::Historial => {
                exigir_administrador(actor)?
            }
        }
        let ahora = self.reloj.ahora();
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut cuentas = self.repositorio.cuentas(&mut c, actor.empresa).await?;
        if cuenta.is_none() {
            cuentas.retain(|x| actor.ve_tienda(x.fuente));
        }
        if let Some(id) = cuenta {
            cuentas.retain(|x| x.id == id);
            let elegida = cuentas.first().ok_or(ErrorDropi::CuentaNoEncontrada)?;
            if let Some(motivo) = motivo_de_detencion(elegida, ahora) {
                return Err(ErrorDropi::CuentaDetenida(motivo));
            }
            if tipo == TipoDeSincronizacion::Historial && elegida.historial_desde.is_none() {
                return Err(ErrorDropi::Datos(vec![ErrorDeCampo::nuevo(
                    "cuenta",
                    "Esta cuenta no tiene fecha de historial: edítala y elige desde cuándo traerlo.",
                )]));
            }
        }
        cuentas.retain(|x| {
            motivo_de_detencion(x, ahora).is_none()
                && (tipo != TipoDeSincronizacion::Historial || x.historial_desde.is_some())
        });
        if cuentas.is_empty() {
            return Err(ErrorDropi::SinCuentas);
        }
        for cuenta in &cuentas {
            let solicitud = match tipo {
                TipoDeSincronizacion::Rapida => Solicitud::Traer(ahora),
                TipoDeSincronizacion::Conciliacion => {
                    let hoy = zona_de(&cuenta.zona_horaria).to_datetime(ahora).date();
                    Solicitud::Conciliar(dias_de_conciliacion_pedida(hoy))
                }
                TipoDeSincronizacion::Historial => Solicitud::RecargarHistorial,
            };
            self.repositorio
                .solicitar(&mut c, actor.empresa, cuenta.id, &solicitud)
                .await?;
            self.trabajos
                .encolar_o_adelantar(
                    &mut c,
                    trabajo_de_sincronizar(actor.empresa, cuenta.id, Some(actor.usuario)),
                )
                .await?;
        }
        self.eventos.publicar(&mut c, Self::evento(actor.empresa)).await?;
        self.transacciones.confirmar(c).await?;
        Ok(u32::try_from(cuentas.len()).unwrap_or(u32::MAX))
    }

    /// DRO-07 · Trae de Dropi un pedido (con su historial de estados) en la siguiente vuelta de su cuenta.
    pub(crate) async fn refrescar_pedido(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
    ) -> Result<(), ErrorDropi> {
        if !actor.puede(Permiso::GestionarPedidos) {
            return Err(ErrorDropi::SinPermiso);
        }
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (cuenta, id_dropi) = self
            .repositorio
            .ubicar_pedido(&mut c, actor.empresa, pedido)
            .await?
            .ok_or(ErrorDropi::PedidoNoEncontrado)?;
        let datos = self
            .repositorio
            .cuenta(&mut c, actor.empresa, cuenta)
            .await?
            .ok_or(ErrorDropi::PedidoNoEncontrado)?;
        if let Some(motivo) = motivo_de_detencion(&datos, self.reloj.ahora()) {
            return Err(ErrorDropi::CuentaDetenida(motivo));
        }
        self.repositorio
            .pedir_refresco(&mut c, actor.empresa, cuenta, id_dropi, actor.usuario)
            .await?;
        self.trabajos
            .encolar_o_adelantar(
                &mut c,
                trabajo_de_sincronizar(actor.empresa, cuenta, Some(actor.usuario)),
            )
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
