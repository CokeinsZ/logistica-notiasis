//! Una vuelta de la sincronización de una cuenta (ADR 0006): decide qué le toca con el calendario, lo trae de
//! Dropi página por página y lo registra en `pedidos`, cada página en su propia transacción. Anota la vuelta
//! en `dropi.ejecucion` y su resultado en la cuenta:
//!
//! - correcta: la cuenta vuelve a cero fallas;
//! - fallida: una falla más; a la quinta seguida, pausa de 15 minutos y aviso a los administradores (DRO-11);
//! - `401`: el token quedó rechazado y la cuenta no sincroniza hasta que le pongan otro (aviso incluido).
//!
//! Un pedido se retira por dos caminos:
//!
//! - **Por lista**: al recorrer completo su día de creación (nuevos, conciliación e historial), con la regla del
//!   70 % de `pedidos`.
//! - **Uno por uno**: si `GET /myorders/{id}` responde que no existe. Se le pregunta así a Dropi por dos clases
//!   de pedidos:
//!   - los ausentes de un día que la regla del 70 % no deja retirar;
//!   - los que guardamos como pendientes y ya no salen en la lista de pendientes.
//!
//!   Dropi borra pedidos de días pasados: al cambiarle la transportadora a un pedido crea otro (otro número, la
//!   misma fecha de creación) y borra el viejo. Si se cambian muchos de un día, la regla del 70 % no deja
//!   retirar los viejos. Y el día de hoy es el único que se recorre a cada rato.
//!
//! Esas preguntas van a la lista de pedidos por traer (`dropi.refresco`, sin autor). Cada vuelta atiende hasta
//! [`REFRESCOS_POR_VUELTA`], primero los que pidió una persona.
//!
//! La vuelta tiene un presupuesto: al agotarlo no empieza otro recorrido y lo que falta queda para la siguiente.
//!
//! DIN-03 · La estrategia «detalle» va al final y usa lo que sobra del límite: pide el pedido completo de los que lo
//! necesitan (lo dice `pedidos`), a lo sumo [`DETALLES_POR_VUELTA`] y durante [`TIEMPO_DE_DETALLE`], y solo mientras
//! queden más de [`RESERVA_DEL_LIMITE`] peticiones libres en la ventana: nunca espera turno, así no atrasa lo que
//! piden las personas, y una vuelta que pidió una persona no la corre. Como en los refrescos, el pedido que Dropi dice
//! que no existe se retira. Al terminar cada vuelta se anota cuántos pedidos lo siguen necesitando.

use std::sync::Arc;
use std::time::{Duration, Instant};

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use notificaciones::api::{AvisoNuevo, Avisos, AvisosPg, Evento, Eventos, EventosPg, TipoAviso};
use nucleo::{Alcance, ErrorPersistencia, IdEmpresa, Reloj};
use pedidos::api::{AlCambiarEstado, Fuente, PedidoRecibido, Registro};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use sqlx::PgPool;

use super::cifrado::Cifrador;
use super::cliente::{ClienteDropi, Conexion, ErrorDropi, FechaDe, Filtro};
use super::limitador::Limitador;
use super::postgres::{self, CuentaDeTrabajo};
use super::traduccion::{Lectura, id_de, traducir};
use crate::api::DirectorioDeEmpresas;
use crate::aplicacion::TEMA;
use crate::aplicacion::puertos::{Conciliacion, Conteos, EstadoEjecucion};
use crate::dominio::Estrategia;
use crate::dominio::calendario::{dias_de_conciliacion, rango_de_pendientes};
use crate::dominio::fallas::{PAUSA, tras_fallar};
use crate::dominio::recorrido::{ErrorDeRecorrido, Recorrido};

/// El estado de los pedidos que trae la estrategia de pendientes.
const PENDIENTE_CONFIRMACION: &str = "PENDIENTE CONFIRMACION";
/// Los pedidos que una vuelta trae uno por uno, como mucho: cada uno es una petición, y lo demás de la vuelta
/// (pendientes, nuevos, cambios) también tiene que caber en el límite de la cuenta.
pub(crate) const REFRESCOS_POR_VUELTA: i64 = 20;
/// DIN-03 · Cuántos pedidos completos pide, a lo sumo, una vuelta.
pub(crate) const DETALLES_POR_VUELTA: u32 = 20;
/// DIN-03 · Cuánto tiempo, a lo sumo, pide pedidos completos una vuelta.
const TIEMPO_DE_DETALLE: Duration = Duration::from_secs(30);
/// DIN-03 · Las peticiones de la ventana que el detalle deja libres: lo de las personas y las demás estrategias.
pub(crate) const RESERVA_DEL_LIMITE: usize = 10;
/// Dónde ve el administrador sus cuentas de Dropi y el mapeo de estados (rutas del frontend).
const ENLACE_CUENTAS: &str = "/app/dropi";
const ENLACE_ESTADOS: &str = "/app/estados";

/// Cuánto puede hacer una vuelta antes de dejarle el turno a otra: al pasarse no empieza otro recorrido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presupuesto {
    pub paginas: u32,
    pub tiempo: Duration,
}

impl Default for Presupuesto {
    fn default() -> Self {
        Self {
            paginas: 15,
            tiempo: Duration::from_secs(180),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Sincronizador {
    pub(crate) pool: PgPool,
    pub(crate) cliente: ClienteDropi,
    pub(crate) limitador: Arc<Limitador>,
    pub(crate) cifrador: Arc<Cifrador>,
    pub(crate) empresas: Arc<dyn DirectorioDeEmpresas>,
    pub(crate) al_cambiar: Arc<dyn AlCambiarEstado>,
    pub(crate) reloj: Arc<dyn Reloj>,
    pub(crate) presupuesto: Presupuesto,
}

/// Por qué se cortó una vuelta.
#[derive(Debug)]
enum Corte {
    Dropi(ErrorDropi),
    Recorrido(ErrorDeRecorrido),
    Base(ErrorPersistencia),
}

impl From<ErrorPersistencia> for Corte {
    fn from(e: ErrorPersistencia) -> Self {
        Self::Base(e)
    }
}

impl From<ErrorDropi> for Corte {
    fn from(e: ErrorDropi) -> Self {
        Self::Dropi(e)
    }
}

impl Sincronizador {
    async fn sistema(&self, empresa: IdEmpresa) -> Result<UnidadDeTrabajo, ErrorPersistencia> {
        UnidadDeTrabajo::iniciar(&self.pool, Alcance::Sistema { empresa })
            .await
            .map_err(a_error_persistencia)
    }

    /// Si la cuenta no ha pedido nada desde que arrancó el worker y su última vuelta fue hace menos de una
    /// ventana, espera lo que falta: el límite vive en memoria y otro proceso pudo gastar parte de él.
    async fn gracia_de_arranque(
        &self,
        c: &mut UnidadDeTrabajo,
        cuenta: i64,
    ) -> Result<(), ErrorPersistencia> {
        if self.limitador.conocida(cuenta) {
            return Ok(());
        }
        if let Some(pasado) = postgres::actividad_reciente(c, cuenta).await? {
            let ventana = self.limitador.ventana();
            if pasado < ventana {
                self.limitador
                    .bloquear_hasta(cuenta, Instant::now() + (ventana - pasado));
            }
        }
        Ok(())
    }

    /// Una vuelta de la cuenta. Solo devuelve error si falla la base: lo de Dropi queda anotado en la cuenta.
    pub(crate) async fn sincronizar(
        &self,
        empresa: IdEmpresa,
        cuenta: i64,
        solicitada: bool,
    ) -> Result<(), ErrorPersistencia> {
        let ahora = self.reloj.ahora();
        let mut c = self.sistema(empresa).await?;
        let Some(datos) = postgres::cuenta_de_trabajo(&mut c, empresa, cuenta).await? else {
            return Ok(());
        };
        if let Some(motivo) = datos.detenida(ahora) {
            tracing::info!(cuenta, motivo, "cuenta de Dropi detenida: no se sincroniza");
            return Ok(());
        }
        let situacion = datos.situacion()?;
        let mut tareas = situacion.tareas(ahora);
        // DIN-03 · Lo que pidió una persona no espera al detalle: va en la vuelta siguiente del planificador.
        if solicitada {
            tareas.retain(|t| *t != Estrategia::Detalle);
        }
        if tareas.is_empty() {
            return Ok(());
        }
        self.gracia_de_arranque(&mut c, cuenta).await?;
        let ejecucion = postgres::iniciar_ejecucion(&mut c, empresa, cuenta, &tareas, solicitada).await?;
        EventosPg.publicar(&mut c, evento(empresa)).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;

        let token =
            match self
                .cifrador
                .descifrar(&datos.token_cifrado, datos.token_clave_version, empresa, cuenta)
            {
                Ok(token) => token,
                Err(e) => {
                    tracing::error!(cuenta, error = %e, "no se pudo descifrar el token de Dropi");
                    let error =
                        format!("No se pudo leer el token guardado ({e}). Vuelve a pegarlo en la cuenta.");
                    return self
                        .cerrar(
                            &datos,
                            ejecucion,
                            Conteos::default(),
                            Err(Corte::Dropi(ErrorDropi::SinRespuesta(error))),
                        )
                        .await;
                }
            };
        let mut vuelta = Vuelta {
            sinc: self,
            datos: &datos,
            fuente: datos.fuente(),
            lectura: datos.lectura(),
            conexion: self
                .cliente
                .conexion(&self.limitador, cuenta, &datos.url_api, token),
            ahora,
            hoy: situacion.hoy(ahora),
            dias_recientes: situacion.dias_recientes(ahora),
            inicio: Instant::now(),
            paginas: 0,
            cortada: false,
            conteos: Conteos::default(),
            estados_nuevos: Vec::new(),
            dinero_sin_avisar: false,
            dejaron_pendiente: None,
        };
        let resultado = vuelta.correr(&tareas).await;
        let mut conteos = vuelta.conteos;
        conteos.peticiones = vuelta.conexion.peticiones;
        conteos.esperas_por_limite = vuelta.conexion.esperas_por_limite;
        let estados_nuevos = std::mem::take(&mut vuelta.estados_nuevos);
        let cortada = vuelta.cortada;
        // DIN-03 · Una vez por vuelta, también si se cortó: lo que alcanzó a llegar ya está guardado.
        if vuelta.dinero_sin_avisar {
            let mut c = self.sistema(empresa).await?;
            pedidos::api::avisar(&mut c, empresa).await?;
            c.confirmar().await.map_err(a_error_persistencia)?;
        }
        if !estados_nuevos.is_empty() {
            self.avisar_estados_nuevos(empresa, &estados_nuevos).await?;
        }
        let resultado = resultado.map(|()| cortada);
        self.cerrar(&datos, ejecucion, conteos, resultado).await
    }

    /// Anota cómo terminó la vuelta en la ejecución y en la cuenta, y avisa si toca.
    async fn cerrar(
        &self,
        datos: &CuentaDeTrabajo,
        ejecucion: i64,
        conteos: Conteos,
        resultado: Result<bool, Corte>,
    ) -> Result<(), ErrorPersistencia> {
        let empresa = datos.empresa();
        let mut c = self.sistema(empresa).await?;
        let base = match resultado {
            Ok(cortada) => {
                let estado = if cortada {
                    EstadoEjecucion::Parcial
                } else {
                    EstadoEjecucion::Exitosa
                };
                postgres::terminar_ejecucion(&mut c, ejecucion, estado, &conteos, None).await?;
                postgres::anotar_exito(&mut c, datos.id).await?;
                None
            }
            Err(Corte::Dropi(ErrorDropi::TokenRechazado)) => {
                let error = ErrorDropi::TokenRechazado.to_string();
                postgres::terminar_ejecucion(
                    &mut c,
                    ejecucion,
                    EstadoEjecucion::Fallida,
                    &conteos,
                    Some(&error),
                )
                .await?;
                postgres::anotar_token_rechazado(&mut c, datos.id, &error).await?;
                let aviso = AvisoNuevo {
                    empresa: Some(empresa),
                    destinatarios: self.empresas.administradores(&mut c, empresa).await?,
                    tipo: TipoAviso::General,
                    titulo: format!("Dropi rechazó el token de la cuenta «{}»", datos.nombre),
                    detalle: Some(
                        "Genera un token nuevo en Dropi y pégalo en la cuenta. Mientras tanto, sus pedidos no se \
                         actualizan."
                            .into(),
                    ),
                    enlace: Some(ENLACE_CUENTAS.into()),
                    clave: Some(format!("dropi.token:{}:{}", datos.id, self.reloj.ahora().as_second())),
                };
                AvisosPg.avisar(&mut c, aviso).await?;
                None
            }
            Err(corte) => {
                let (error, base) = match corte {
                    Corte::Dropi(e) => (e.to_string(), None),
                    Corte::Recorrido(e) => (e.to_string(), None),
                    Corte::Base(e) => (format!("Falló la base de datos: {e}"), Some(e)),
                };
                tracing::warn!(cuenta = datos.id, error = %error, "vuelta de Dropi fallida");
                postgres::terminar_ejecucion(
                    &mut c,
                    ejecucion,
                    EstadoEjecucion::Fallida,
                    &conteos,
                    Some(&error),
                )
                .await?;
                let fallo = tras_fallar(u16::try_from(datos.fallos_seguidos).unwrap_or(0));
                let pausa = fallo
                    .pausar
                    .then(|| self.reloj.ahora().checked_add(PAUSA).ok())
                    .flatten();
                postgres::anotar_falla(&mut c, datos.id, fallo.fallos_seguidos, pausa, &error).await?;
                if let Some(hasta) = pausa {
                    let aviso = AvisoNuevo {
                        empresa: Some(empresa),
                        destinatarios: self.empresas.administradores(&mut c, empresa).await?,
                        tipo: TipoAviso::General,
                        titulo: format!("La cuenta de Dropi «{}» se pausó 15 minutos", datos.nombre),
                        detalle: Some(format!(
                            "Falló 5 veces seguidas. Último error: {error}. Se reanuda sola; si sigue fallando, \
                             revisa la cuenta."
                        )),
                        enlace: Some(ENLACE_CUENTAS.into()),
                        clave: Some(format!("dropi.pausa:{}:{}", datos.id, hasta.as_second())),
                    };
                    AvisosPg.avisar(&mut c, aviso).await?;
                }
                base
            }
        };
        EventosPg.publicar(&mut c, evento(empresa)).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        // Si falló la base, el trabajo se reintenta.
        base.map_or(Ok(()), Err)
    }

    async fn avisar_estados_nuevos(
        &self,
        empresa: IdEmpresa,
        estados: &[String],
    ) -> Result<(), ErrorPersistencia> {
        let mut c = self.sistema(empresa).await?;
        let lista = estados
            .iter()
            .map(|e| format!("«{e}»"))
            .collect::<Vec<_>>()
            .join(", ");
        let aviso = AvisoNuevo {
            empresa: Some(empresa),
            destinatarios: self.empresas.administradores(&mut c, empresa).await?,
            tipo: TipoAviso::General,
            titulo: "Llegaron estados nuevos de Dropi".into(),
            detalle: Some(format!("{lista}. Revisa a qué grupo pertenece cada uno.")),
            enlace: Some(ENLACE_ESTADOS.into()),
            clave: None,
        };
        AvisosPg.avisar(&mut c, aviso).await?;
        c.confirmar().await.map_err(a_error_persistencia)
    }

    /// DRO-14 · Prueba el token de la cuenta con la consulta del sistema actual y anota el resultado.
    pub(crate) async fn probar(&self, empresa: IdEmpresa, cuenta: i64) -> Result<(), ErrorPersistencia> {
        let ahora = self.reloj.ahora();
        let mut c = self.sistema(empresa).await?;
        let Some(datos) = postgres::cuenta_de_trabajo(&mut c, empresa, cuenta).await? else {
            return Ok(());
        };
        c.confirmar().await.map_err(a_error_persistencia)?;
        let resultado =
            match self
                .cifrador
                .descifrar(&datos.token_cifrado, datos.token_clave_version, empresa, cuenta)
            {
                Ok(token) => {
                    let mut conexion = self
                        .cliente
                        .conexion(&self.limitador, cuenta, &datos.url_api, token);
                    conexion.probar(datos.zona().to_datetime(ahora).date()).await
                }
                Err(e) => Err(ErrorDropi::SinRespuesta(format!(
                    "no se pudo leer el token guardado ({e})"
                ))),
            };
        let (ok, rechazado, detalle) = match &resultado {
            Ok(()) => (true, false, "Conexión correcta: Dropi respondió.".to_owned()),
            Err(ErrorDropi::TokenRechazado) => (
                false,
                true,
                "Dropi rechazó el token (401 Access denied): revisa que esté completo o genera uno nuevo."
                    .to_owned(),
            ),
            Err(e) => (false, false, format!("No se pudo comprobar: {e}")),
        };
        let mut c = self.sistema(empresa).await?;
        postgres::anotar_prueba(&mut c, cuenta, ok, rechazado, &detalle).await?;
        EventosPg.publicar(&mut c, evento(empresa)).await?;
        c.confirmar().await.map_err(a_error_persistencia)
    }
}

fn evento(empresa: IdEmpresa) -> Evento {
    Evento {
        empresa: Some(empresa.valor()),
        tema: TEMA,
    }
}

/// Lo que trajo un recorrido de un filtro.
#[derive(Debug, Default)]
struct Traido {
    /// Los números de todos los pedidos distintos que trajo Dropi.
    vistos: Vec<i64>,
    registro: Registro,
    retirados: u32,
}

/// Los pedidos que guardamos como pendientes y que no salieron en la lista de pendientes de Dropi: o cambiaron
/// de estado (los traerán los cambios) o se borraron. Al terminar la vuelta se pregunta uno por uno por los que
/// sigan pendientes.
#[derive(Debug)]
struct DejaronPendiente {
    /// Los días de la lista de pendientes.
    dias: (Date, Date),
    /// Los que trajo la lista.
    vistos: Vec<i64>,
    /// Los guardados como pendientes que no estaban en ella.
    ausentes: Vec<i64>,
}

/// Una vuelta en curso.
struct Vuelta<'a> {
    sinc: &'a Sincronizador,
    datos: &'a CuentaDeTrabajo,
    fuente: Fuente,
    lectura: Lectura,
    conexion: Conexion<'a>,
    /// Cuando empezó la vuelta: lo que se anota como hecho (lo que se pida después, queda para otra).
    ahora: Timestamp,
    hoy: Date,
    /// Los días de nuevos y cambios: hoy y, hasta la 01:00, también ayer.
    dias_recientes: Vec<Date>,
    inicio: Instant,
    paginas: u32,
    cortada: bool,
    conteos: Conteos,
    estados_nuevos: Vec<String>,
    /// DIN-03 · Llegó dinero de pedidos que no cambiaron: se avisa a las pantallas al terminar.
    dinero_sin_avisar: bool,
    dejaron_pendiente: Option<DejaronPendiente>,
}

impl Vuelta<'_> {
    fn empresa(&self) -> IdEmpresa {
        self.datos.empresa()
    }

    fn cuenta(&self) -> i64 {
        self.datos.id
    }

    /// Ya no hay presupuesto para empezar otro recorrido.
    fn agotada(&mut self) -> bool {
        let p = self.sinc.presupuesto;
        if self.paginas >= p.paginas || self.inicio.elapsed() >= p.tiempo {
            self.cortada = true;
        }
        self.cortada
    }

    async fn correr(&mut self, tareas: &[Estrategia]) -> Result<(), Corte> {
        for tarea in tareas {
            if self.agotada() {
                break;
            }
            match tarea {
                Estrategia::Pedidos => self.refrescos().await?,
                Estrategia::Pendientes => {
                    let (desde, hasta) = rango_de_pendientes(self.hoy);
                    let filtro = Filtro {
                        desde,
                        hasta,
                        fecha_de: FechaDe::Creacion,
                        estado: Some(PENDIENTE_CONFIRMACION),
                    };
                    let vistos = self.recorrer(&filtro, None).await?.vistos;
                    // Antes de los nuevos: un pedido que llegue después en esta vuelta no está aquí.
                    let ausentes = self
                        .ausentes((desde, hasta), Some(PENDIENTE_CONFIRMACION), &vistos)
                        .await?;
                    self.dejaron_pendiente = Some(DejaronPendiente {
                        dias: (desde, hasta),
                        vistos,
                        ausentes,
                    });
                    self.anotar(Estrategia::Pendientes).await?;
                }
                Estrategia::Nuevos => {
                    for dia in self.dias_recientes.clone() {
                        self.recorrer(&Filtro::creados(dia), Some(dia)).await?;
                    }
                    self.anotar(Estrategia::Nuevos).await?;
                }
                Estrategia::Cambios => {
                    for dia in self.dias_recientes.clone() {
                        self.recorrer(&Filtro::con_cambio_de_estado(dia), None).await?;
                    }
                    self.anotar(Estrategia::Cambios).await?;
                }
                Estrategia::Conciliacion => self.conciliar().await?,
                Estrategia::Historial => self.historial().await?,
                Estrategia::Detalle => self.detalles().await?,
            }
        }
        self.verificar_los_que_dejaron_pendiente().await?;
        self.contar_detalles().await?;
        Ok(())
    }

    /// Los que dejaron la lista de pendientes y siguen pendientes aquí, después de los cambios de esta vuelta:
    /// se le pregunta a Dropi por cada uno en la siguiente.
    async fn verificar_los_que_dejaron_pendiente(&mut self) -> Result<(), ErrorPersistencia> {
        let Some(p) = self.dejaron_pendiente.take() else {
            return Ok(());
        };
        if p.ausentes.is_empty() {
            return Ok(());
        }
        let siguen = self
            .ausentes(p.dias, Some(PENDIENTE_CONFIRMACION), &p.vistos)
            .await?;
        let por_verificar: Vec<i64> = siguen
            .into_iter()
            .filter(|id| p.ausentes.binary_search(id).is_ok())
            .collect();
        if !por_verificar.is_empty() {
            tracing::info!(
                cuenta = self.cuenta(),
                pedidos = por_verificar.len(),
                "pendientes que Dropi ya no trae como pendientes: se preguntan uno por uno"
            );
        }
        self.verificar(&por_verificar).await
    }

    /// Los pedidos guardados de la cuenta, creados en esos días, que Dropi no trajo (ver `pedidos::api::ausentes`).
    async fn ausentes(
        &self,
        dias: (Date, Date),
        estado: Option<&str>,
        vistos: &[i64],
    ) -> Result<Vec<i64>, ErrorPersistencia> {
        let mut c = self.sinc.sistema(self.empresa()).await?;
        let ausentes =
            pedidos::api::ausentes(&mut c, self.empresa(), self.fuente.id, dias, estado, vistos).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(ausentes)
    }

    /// Deja los pedidos para preguntarlos a Dropi uno por uno en las siguientes vueltas.
    async fn verificar(&self, ids: &[i64]) -> Result<(), ErrorPersistencia> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut c = self.sinc.sistema(self.empresa()).await?;
        postgres::verificar(&mut c, self.empresa(), self.cuenta(), ids).await?;
        c.confirmar().await.map_err(a_error_persistencia)
    }

    /// DIN-03 · Pide el pedido completo (la ganancia exacta y el costo del día del pedido) de los que lo necesitan, con
    /// lo que sobra del límite. Si Dropi ya no tiene un pedido, se retira; si responde algo raro, queda anotado sin
    /// dinero exacto y no se vuelve a pedir hasta que el pedido termine en otro grupo; sin token o sin Dropi, se corta
    /// la vuelta.
    async fn detalles(&mut self) -> Result<(), Corte> {
        let mut c = self.sinc.sistema(self.empresa()).await?;
        let ids =
            pedidos::api::sin_detalle(&mut c, self.empresa(), self.fuente.id, DETALLES_POR_VUELTA).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        let inicio = Instant::now();
        for id in ids {
            if self.agotada()
                || inicio.elapsed() >= TIEMPO_DE_DETALLE
                || self.sinc.limitador.disponibles(self.cuenta()).await <= RESERVA_DEL_LIMITE
            {
                break;
            }
            match self.conexion.pedido(id).await {
                Ok(Some(pedido)) => {
                    self.conteos.pedidos_recibidos += 1;
                    let pedidos = self.traducir(std::slice::from_ref(&pedido), &[0]);
                    if pedidos.is_empty() {
                        self.sin_detalle(id).await?;
                    } else {
                        self.registrar(&pedidos).await?;
                    }
                }
                // Dropi lo borró (p. ej. al cambiarle la transportadora): se retira, como en los refrescos.
                Ok(None) => {
                    tracing::info!(
                        cuenta = self.cuenta(),
                        pedido = id,
                        "Dropi no tiene el pedido: se retira"
                    );
                    let mut c = self.sinc.sistema(self.empresa()).await?;
                    self.conteos.pedidos_retirados +=
                        pedidos::api::retirar(&mut c, self.empresa(), self.fuente.id, &[id]).await?;
                    c.confirmar().await.map_err(a_error_persistencia)?;
                }
                Err(ErrorDropi::Respuesta { estado, mensaje }) => {
                    tracing::warn!(cuenta = self.cuenta(), pedido = id, estado, mensaje = %mensaje, "Dropi no devolvió el pedido completo");
                    self.sin_detalle(id).await?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        self.anotar(Estrategia::Detalle).await?;
        Ok(())
    }

    async fn sin_detalle(&self, id: i64) -> Result<(), ErrorPersistencia> {
        let mut c = self.sinc.sistema(self.empresa()).await?;
        pedidos::api::detalle_no_disponible(
            &mut c,
            self.empresa(),
            self.fuente.id,
            id,
            self.sinc.reloj.ahora(),
        )
        .await?;
        c.confirmar().await.map_err(a_error_persistencia)
    }

    /// DIN-03 · Anota cuántos pedidos siguen necesitando el pedido completo: con más de cero, el planificador programa
    /// la estrategia «detalle».
    async fn contar_detalles(&self) -> Result<(), ErrorPersistencia> {
        let mut c = self.sinc.sistema(self.empresa()).await?;
        let pendientes = pedidos::api::cuantos_sin_detalle(&mut c, self.empresa(), self.fuente.id).await?;
        postgres::anotar_detalles_pendientes(&mut c, self.cuenta(), pendientes).await?;
        c.confirmar().await.map_err(a_error_persistencia)
    }

    async fn anotar(&self, estrategia: Estrategia) -> Result<(), ErrorPersistencia> {
        let mut c = self.sinc.sistema(self.empresa()).await?;
        postgres::anotar_estrategia(&mut c, self.cuenta(), estrategia, self.ahora).await?;
        c.confirmar().await.map_err(a_error_persistencia)
    }

    /// Registra en `pedidos` lo que se pudo leer de una página, en su propia transacción.
    async fn registrar(&mut self, pedidos: &[PedidoRecibido]) -> Result<Registro, ErrorPersistencia> {
        if pedidos.is_empty() {
            return Ok(Registro::default());
        }
        let mut c = self.sinc.sistema(self.empresa()).await?;
        let registro = pedidos::api::registrar(
            &mut c,
            &self.fuente,
            pedidos,
            self.sinc.reloj.ahora(),
            self.sinc.al_cambiar.as_ref(),
        )
        .await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        self.conteos.pedidos_nuevos += registro.nuevos;
        self.conteos.pedidos_actualizados += registro.actualizados;
        self.conteos.cambios_de_grupo += registro.cambios_de_grupo;
        self.dinero_sin_avisar |= registro.dinero_sin_avisar;
        for estado in &registro.estados_nuevos {
            if !self.estados_nuevos.contains(estado) {
                self.estados_nuevos.push(estado.clone());
            }
        }
        Ok(registro)
    }

    /// Los que se pueden leer de una página; los demás se anotan en el log solo con su número.
    fn traducir(&self, pagina: &[serde_json::Value], posiciones: &[usize]) -> Vec<PedidoRecibido> {
        posiciones
            .iter()
            .filter_map(|i| match traducir(&pagina[*i], &self.lectura) {
                Ok(p) => Some(p),
                Err(e) => {
                    tracing::warn!(
                        cuenta = self.cuenta(),
                        pedido = e.id,
                        motivo = e.motivo,
                        "pedido de Dropi sin registrar"
                    );
                    None
                }
            })
            .collect()
    }

    /// Recorre un filtro entero y registra cada página. Con `retirar`, al terminar retira los pedidos de ese
    /// día de creación que Dropi ya no trae; los que la regla del 70 % no deja retirar se preguntan uno por uno
    /// (salvo que el día llegue vacío: eso nunca toca nada).
    async fn recorrer(&mut self, filtro: &Filtro, retirar: Option<Date>) -> Result<Traido, Corte> {
        let mut recorrido = Recorrido::default();
        let mut traido = Traido::default();
        while !recorrido.terminado() {
            let pagina = self.conexion.pagina(filtro, recorrido.inicio()).await?;
            self.paginas += 1;
            // Sin el número de cada pedido no se sabe si la página vino llena: mejor no seguir.
            let ids: Vec<i64> = pagina.iter().map(id_de).collect::<Option<_>>().ok_or_else(|| {
                Corte::Dropi(ErrorDropi::Respuesta {
                    estado: 200,
                    mensaje: "un pedido de la lista no trae número".into(),
                })
            })?;
            let nuevos = recorrido.recibir(&ids).map_err(Corte::Recorrido)?;
            let pedidos = self.traducir(&pagina, &nuevos);
            self.conteos.pedidos_recibidos += u32::try_from(nuevos.len()).unwrap_or(u32::MAX);
            let registro = self.registrar(&pedidos).await?;
            traido.registro.nuevos += registro.nuevos;
            traido.registro.actualizados += registro.actualizados;
            traido.registro.cambios_de_grupo += registro.cambios_de_grupo;
        }
        traido.vistos = recorrido.vistos().to_vec();
        if let Some(dia) = retirar {
            let mut c = self.sinc.sistema(self.empresa()).await?;
            let retiro =
                pedidos::api::retirar_ausentes(&mut c, self.empresa(), self.fuente.id, dia, &traido.vistos)
                    .await?;
            c.confirmar().await.map_err(a_error_persistencia)?;
            self.conteos.pedidos_retirados += retiro.retirados;
            traido.retirados = retiro.retirados;
            if retiro.retirados == 0 && !traido.vistos.is_empty() {
                let quedan = self.ausentes((dia, dia), None, &traido.vistos).await?;
                if !quedan.is_empty() {
                    tracing::info!(
                        cuenta = self.cuenta(),
                        %dia,
                        guardados = retiro.guardados,
                        en_dropi = traido.vistos.len(),
                        pedidos = quedan.len(),
                        "la regla del 70 % no deja retirar los ausentes del día: se preguntan uno por uno"
                    );
                    self.verificar(&quedan).await?;
                }
            }
        }
        Ok(traido)
    }

    /// DRO-07 · Los pedidos por traer uno por uno con su historial (hasta [`REFRESCOS_POR_VUELTA`]): los que
    /// alguien pidió y los que el sistema dejó para verificar. El que Dropi dice que no existe se retira.
    async fn refrescos(&mut self) -> Result<(), Corte> {
        let mut c = self.sinc.sistema(self.empresa()).await?;
        let ids = postgres::refrescos(&mut c, self.cuenta(), REFRESCOS_POR_VUELTA).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        for id in ids {
            let mut borrado = false;
            match self.conexion.pedido(id).await {
                Ok(Some(pedido)) => {
                    self.conteos.pedidos_recibidos += 1;
                    let pedidos = self.traducir(std::slice::from_ref(&pedido), &[0]);
                    self.registrar(&pedidos).await?;
                }
                Ok(None) => {
                    tracing::info!(
                        cuenta = self.cuenta(),
                        pedido = id,
                        "Dropi no tiene el pedido: se retira"
                    );
                    borrado = true;
                }
                // Una respuesta rara de un pedido no detiene a los demás.
                Err(ErrorDropi::Respuesta { estado, mensaje }) => {
                    tracing::warn!(cuenta = self.cuenta(), pedido = id, estado, mensaje = %mensaje, "Dropi no devolvió el pedido");
                }
                // Sin token o sin Dropi, el pedido sigue en la lista para la siguiente vuelta.
                Err(e) => return Err(e.into()),
            }
            let mut c = self.sinc.sistema(self.empresa()).await?;
            if borrado {
                self.conteos.pedidos_retirados +=
                    pedidos::api::retirar(&mut c, self.empresa(), self.fuente.id, &[id]).await?;
            }
            postgres::quitar_refresco(&mut c, self.cuenta(), id).await?;
            c.confirmar().await.map_err(a_error_persistencia)?;
        }
        Ok(())
    }

    /// DRO-04 y DRO-08 · Recorre cada día de la conciliación en curso (o la empieza), compara lo que tiene
    /// Dropi con lo guardado, trae lo que falta, retira lo que sobra y deja el resultado por día.
    async fn conciliar(&mut self) -> Result<(), Corte> {
        let mut dias = self.datos.conciliacion_dias();
        if dias.is_empty() {
            let (nuevos, cursor) = dias_de_conciliacion(self.hoy, self.datos.conciliacion_cursor());
            let mut c = self.sinc.sistema(self.empresa()).await?;
            postgres::fijar_conciliacion(&mut c, self.cuenta(), &nuevos, Some(cursor)).await?;
            c.confirmar().await.map_err(a_error_persistencia)?;
            dias = nuevos;
        }
        while let Some(dia) = dias.first().copied() {
            if self.agotada() {
                return Ok(());
            }
            let mut c = self.sinc.sistema(self.empresa()).await?;
            let guardados = pedidos::api::guardados_por_dia(&mut c, self.empresa(), self.fuente.id, dia, dia)
                .await?
                .get(&dia)
                .copied()
                .unwrap_or(0);
            c.confirmar().await.map_err(a_error_persistencia)?;
            let traido = self.recorrer(&Filtro::creados(dia), Some(dia)).await?;
            dias.remove(0);
            let conciliacion = Conciliacion {
                cuenta: self.cuenta(),
                dia,
                en_dropi: u32::try_from(traido.vistos.len()).unwrap_or(u32::MAX),
                guardados,
                nuevos: traido.registro.nuevos,
                actualizados: traido.registro.actualizados,
                retirados: traido.retirados,
                revisado_en: self.sinc.reloj.ahora(),
            };
            let mut c = self.sinc.sistema(self.empresa()).await?;
            postgres::guardar_conciliacion(&mut c, self.empresa(), &conciliacion).await?;
            postgres::fijar_conciliacion(&mut c, self.cuenta(), &dias, None).await?;
            if dias.is_empty() {
                postgres::anotar_estrategia(&mut c, self.cuenta(), Estrategia::Conciliacion, self.ahora)
                    .await?;
            }
            c.confirmar().await.map_err(a_error_persistencia)?;
        }
        Ok(())
    }

    /// DRO-05 · Trae el historial día por día hacia atrás, hasta su fecha.
    async fn historial(&mut self) -> Result<(), Corte> {
        let (Some(desde), cursor) = self.datos.historial() else {
            return Ok(());
        };
        let mut dia = cursor.unwrap_or(self.hoy);
        while dia >= desde {
            if self.agotada() {
                return Ok(());
            }
            self.recorrer(&Filtro::creados(dia), Some(dia)).await?;
            dia = dia.saturating_sub(1.day());
            let mut c = self.sinc.sistema(self.empresa()).await?;
            postgres::avanzar_historial(&mut c, self.cuenta(), dia, dia < desde).await?;
            c.confirmar().await.map_err(a_error_persistencia)?;
        }
        Ok(())
    }
}
