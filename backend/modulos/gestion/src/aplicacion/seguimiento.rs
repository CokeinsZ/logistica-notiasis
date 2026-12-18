//! GES-18 y GES-19 · El seguimiento de lo que ya salió: los pedidos en novedad y en oficina, sus gestiones y su
//! WhatsApp (en `ficha.rs`, con las plantillas de cada proceso).
//!
//! - La lista es de la empresa, hasta 300 por proceso, en el turno de cada pedido (ver `dominio/seguimiento.rs`):
//!   primero lo que falta seguir hoy, del que lleva más tiempo en el grupo al más nuevo.
//! - Quien tiene cartera (las cuentas o los países que atiende, ver `reparto`) ve lo de sus cuentas; quien no la
//!   tiene ve todo: el seguimiento no se reparte entre quienes no confirman.
//! - Registrar pide que el pedido siga en el grupo del proceso (`409 pedido_sin_seguimiento` si Dropi ya lo
//!   cambió). Se anula como cualquier gestión (`gestiones.rs`).

use std::collections::HashMap;
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use jiff::Timestamp;
use jiff::civil::Date;
use nucleo::IdUsuario;
use nucleo::texto::normalizar;

use super::puertos::{CambioDeEstado, NuevoSeguimiento};
use super::{CasosDeUso, ErrorGestion, MODULO, TEMA, Vista};
use crate::dominio::asignacion::Cuenta;
use crate::dominio::seguimiento::{
    DatosSeguimiento, EstadoDeSeguimiento, GestionDeSeguimiento, Proceso, ResultadoDeSeguimiento, Turno,
};
use crate::dominio::{Busqueda, Color, Pedido};

/// Hasta cuántos pedidos de un proceso llegan a la lista (los conteos son de todos).
pub(crate) const MAXIMO_EN_SEGUIMIENTO: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConsultaSeguimiento {
    pub(crate) proceso: Proceso,
    /// Número, nombre, ciudad, producto, dirección, guía, novedad o parte del celular.
    pub(crate) texto: String,
}

/// Un pedido en novedad o en oficina, con su seguimiento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnSeguimiento {
    pub(crate) pedido: Pedido,
    pub(crate) proceso: Proceso,
    /// La última vez que entró a su grupo.
    pub(crate) desde: Timestamp,
    /// El semáforo por los días en el grupo: entró hoy (día 1), ayer (día 2) o antes (día 3 o más).
    pub(crate) color: (Color, i32),
    pub(crate) estado: EstadoDeSeguimiento,
    pub(crate) turno: Turno,
}

/// Cuántos pedidos de un proceso hay en cada turno.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ConteoDeSeguimiento {
    pub(crate) por_seguir: u32,
    pub(crate) seguidos_hoy: u32,
    pub(crate) programados: u32,
    pub(crate) cerrados: u32,
}

impl ConteoDeSeguimiento {
    fn contar(&mut self, turno: Turno) {
        match turno {
            Turno::PorSeguir => self.por_seguir += 1,
            Turno::SeguidoHoy => self.seguidos_hoy += 1,
            Turno::Programado => self.programados += 1,
            Turno::Cerrado => self.cerrados += 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seguimiento {
    pub(crate) hoy: Date,
    pub(crate) proceso: Proceso,
    pub(crate) novedades: ConteoDeSeguimiento,
    pub(crate) en_oficina: ConteoDeSeguimiento,
    /// Los del proceso pedido que coinciden con la búsqueda, en su turno (hasta 300).
    pub(crate) pedidos: Vec<EnSeguimiento>,
    /// Cuántos coinciden (los pedidos llegan hasta 300).
    pub(crate) coinciden: usize,
    /// Los nombres de quienes hicieron la última gestión de cada pedido.
    pub(crate) nombres: HashMap<IdUsuario, String>,
    pub(crate) vista: Vista,
    /// Las cuentas que atiende quien pregunta, si tiene cartera (`None`: ve todas).
    pub(crate) atiende: Option<Vec<Cuenta>>,
}

/// Lo que llega para registrar, sin validar contra el día de la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SeguimientoEscrito {
    /// El proceso en que está el pedido para quien lo registra (si Dropi ya lo cambió, `409`).
    pub(crate) proceso: Proceso,
    pub(crate) resultado: ResultadoDeSeguimiento,
    pub(crate) programada_para: Option<Date>,
    pub(crate) nota: Option<String>,
}

/// Una gestión de seguimiento recién registrada y cómo quedó el pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SeguimientoRegistrado {
    pub(crate) gestion: GestionDeSeguimiento,
    pub(crate) estado: EstadoDeSeguimiento,
    pub(crate) turno: Turno,
    pub(crate) nombres: HashMap<IdUsuario, String>,
}

/// Desde cuándo está el pedido en su grupo, según su historial (la última vez que entró); sin historial, desde
/// que se creó.
pub(crate) fn desde_cuando(pedido: &Pedido, historial: &[CambioDeEstado]) -> Timestamp {
    historial
        .iter()
        .filter(|h| h.grupo == pedido.grupo)
        .map(|h| h.ocurrido_en)
        .max()
        .unwrap_or(pedido.creado_en)
}

/// Si el pedido coincide con lo que se busca en el seguimiento: lo de Mi día (número, nombre, ciudad, producto,
/// dirección o celular), la guía o la novedad.
fn coincide(pedido: &Pedido, texto: &str, busqueda: &Busqueda) -> bool {
    if pedido.coincide(busqueda) {
        return true;
    }
    let buscado = normalizar(texto);
    !buscado.is_empty()
        && [pedido.guia.as_deref(), pedido.novedad_vigente()]
            .into_iter()
            .flatten()
            .any(|t| normalizar(t).contains(&buscado))
}

impl<C: Send> CasosDeUso<C> {
    /// GES-18 y GES-19 · Los pedidos en novedad o en oficina, con los conteos de los dos procesos.
    pub(crate) async fn seguimiento(
        &self,
        actor: &ActorDeEmpresa,
        consulta: ConsultaSeguimiento,
    ) -> Result<Seguimiento, ErrorGestion> {
        let vista = Self::exigir_seguimiento(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, ajustes) = self.momento(&mut c, empresa).await?;
        let hoy = momento.hoy;
        let mut todos = self.otros.en_seguimiento(&mut c, empresa).await?;
        todos.retain(|(p, _)| actor.ve_tienda(p.fuente));
        // La cartera reparte también el seguimiento, solo entre quienes la tienen.
        let mut atiende = None;
        if !actor.es_administrador() {
            let asignados = self.asignados(&mut c, empresa, &[], momento.ahora).await?;
            if asignados.carteras.de(actor.usuario).is_some() {
                todos.retain(|(p, _)| asignados.carteras.atiende(actor.usuario, asignados.cuenta(p)));
                atiende = asignados.cuentas_de(actor.usuario);
            }
        }
        let ids: Vec<i64> = todos.iter().map(|(p, _)| p.id).collect();
        let mut por_pedido: HashMap<i64, Vec<GestionDeSeguimiento>> = HashMap::new();
        for g in self.seguimientos.seguimientos(&mut c, empresa, &ids).await? {
            por_pedido.entry(g.pedido).or_default().push(g);
        }
        let mut novedades = ConteoDeSeguimiento::default();
        let mut en_oficina = ConteoDeSeguimiento::default();
        let busqueda = Busqueda::nueva(&consulta.texto);
        let mut pedidos: Vec<EnSeguimiento> = Vec::new();
        for (pedido, desde) in todos {
            let Some(proceso) = Proceso::del_grupo(&pedido.grupo) else {
                continue;
            };
            let gestiones: Vec<GestionDeSeguimiento> = por_pedido
                .remove(&pedido.id)
                .unwrap_or_default()
                .into_iter()
                .filter(|g| g.proceso == proceso)
                .collect();
            let estado = EstadoDeSeguimiento::de(&gestiones, desde, hoy);
            let turno = Turno::de(&estado, hoy);
            match proceso {
                Proceso::Novedad => novedades.contar(turno),
                Proceso::Oficina => en_oficina.contar(turno),
            }
            if proceso != consulta.proceso || !coincide(&pedido, &consulta.texto, &busqueda) {
                continue;
            }
            let entro = ajustes.zona.to_datetime(desde).date();
            pedidos.push(EnSeguimiento {
                color: (Color::de(entro, hoy), Color::dias(entro, hoy)),
                pedido,
                proceso,
                desde,
                estado,
                turno,
            });
        }
        pedidos.sort_by_key(|p| (p.turno, p.desde, p.pedido.id));
        let coinciden = pedidos.len();
        pedidos.truncate(MAXIMO_EN_SEGUIMIENTO);
        let mut usuarios: Vec<IdUsuario> = pedidos
            .iter()
            .filter_map(|p| p.estado.ultima.as_ref().map(|g| g.usuario))
            .collect();
        usuarios.sort_unstable();
        usuarios.dedup();
        let nombres = self.equipo.nombres(&mut c, empresa, &usuarios).await?;
        self.transacciones.confirmar(c).await?;
        Ok(Seguimiento {
            hoy,
            proceso: consulta.proceso,
            novedades,
            en_oficina,
            pedidos,
            coinciden,
            nombres,
            vista,
            atiende,
        })
    }

    /// GES-18 y GES-19 · Registra una gestión de seguimiento del pedido.
    pub(crate) async fn registrar_seguimiento(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
        escrito: SeguimientoEscrito,
    ) -> Result<SeguimientoRegistrado, ErrorGestion> {
        Self::exigir_seguimiento(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, _) = self.momento(&mut c, empresa).await?;
        let datos = DatosSeguimiento::nuevos(
            escrito.proceso,
            escrito.resultado,
            escrito.programada_para,
            escrito.nota.as_deref(),
            momento.hoy,
        )
        .map_err(ErrorGestion::Datos)?;
        // Bloqueado hasta el final: si la sincronización lo está cambiando, espera y ve el grupo nuevo.
        let el_pedido = self
            .otros
            .pedido_para_gestionar(&mut c, empresa, pedido)
            .await?
            .filter(|p| !p.retirado)
            .ok_or(ErrorGestion::PedidoNoEncontrado)?;
        if Proceso::del_grupo(&el_pedido.grupo) != Some(escrito.proceso) {
            return Err(ErrorGestion::PedidoSinSeguimiento(escrito.proceso.clave()));
        }
        let gestion = self
            .seguimientos
            .registrar(
                &mut c,
                empresa,
                &NuevoSeguimiento {
                    pedido,
                    datos,
                    usuario: actor.usuario,
                    registrada_en: momento.ahora,
                    fecha: momento.hoy,
                    hora: momento.hora,
                },
            )
            .await?;
        let historial = self.otros.historial(&mut c, empresa, pedido).await?;
        let desde = desde_cuando(&el_pedido, &historial);
        let gestiones: Vec<GestionDeSeguimiento> = self
            .seguimientos
            .seguimientos(&mut c, empresa, &[pedido])
            .await?
            .into_iter()
            .filter(|g| g.proceso == escrito.proceso)
            .collect();
        let estado = EstadoDeSeguimiento::de(&gestiones, desde, momento.hoy);
        let nombres = self.equipo.nombres(&mut c, empresa, &[actor.usuario]).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(SeguimientoRegistrado {
            turno: Turno::de(&estado, momento.hoy),
            gestion,
            estado,
            nombres,
        })
    }

    /// GES-07 para el seguimiento · Anula una gestión de novedad u oficina (la de quien la registró, o cualquiera
    /// si es un administrador). `None` si no es de seguimiento (la anula `anular_gestion`). La auditoría no guarda
    /// la nota (puede tener datos del cliente).
    pub(crate) async fn anular_seguimiento(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        id: i64,
        ip: IpAddr,
    ) -> Result<Option<()>, ErrorGestion> {
        let empresa = actor.empresa;
        let Some(gestion) = self.seguimientos.seguimiento(c, empresa, id).await? else {
            return Ok(None);
        };
        if !actor.puede(contratos::acceso::Permiso::GestionarSeguimiento) {
            return Err(ErrorGestion::SinPermiso);
        }
        if gestion.usuario != actor.usuario && !actor.es_administrador() {
            return Err(ErrorGestion::Ajena);
        }
        if !self
            .repositorio
            .anular(c, empresa, id, actor.usuario, self.reloj.ahora())
            .await?
        {
            return Err(ErrorGestion::GestionNoEncontrada);
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "gestion.anulada", "gestion", id)
            .en_empresa(empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(serde_json::json!({
                "pedido_id": gestion.pedido,
                "proceso": gestion.proceso.clave(),
                "resultado": gestion.resultado.clave(),
                "usuario_id": gestion.usuario.valor(),
                "registrada_en": gestion.registrada_en.to_string(),
                "programada_para": gestion.programada_para.map(|d| d.to_string()),
            }));
        self.auditar(c, entrada).await?;
        self.avisar_cambio(c, empresa, TEMA).await?;
        Ok(Some(()))
    }
}
