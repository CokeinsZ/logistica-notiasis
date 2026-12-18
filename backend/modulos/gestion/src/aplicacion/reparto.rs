//! Quién trabaja cada pedido pendiente (fase 8). Las reglas están en `dominio::asignacion`.
//!
//! - **Cartera** (pedido del usuario, 09/12/2026): un administrador elige los países o las cuentas que atiende cada
//!   persona que confirma.
//! - **Toma** (GES-15): al abrir un pedido, quien gestiona lo toma por 15 minutos; registrar una gestión lo suelta.
//! - **Reparto** (GES-16): un administrador reparte los pendientes libres de la ruta entre quienes confirman.
//! - **A mano**: un administrador le da un pedido a alguien, o se lo quita.
//!
//! Es un reparto del trabajo, no un permiso: la búsqueda y la ficha siguen siendo de toda la empresa, y quien gestiona
//! puede registrar una gestión en un pedido de otra persona (la pantalla le dice de quién es).
//!
//! Con una tienda de trabajo elegida, la pantalla cuenta solo los pendientes de esa tienda y «Repartir» y «Quitar el
//! reparto» tocan solo los suyos. Las carteras son de la empresa: se ven y se editan con todas las cuentas.

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;

use auditoria::api::EntradaAuditoria;
use contratos::acceso::ActorDeEmpresa;
use jiff::Timestamp;
use nucleo::{IdEmpresa, IdUsuario};
use serde_json::json;

use super::{CasosDeUso, ErrorGestion, MODULO, TEMA};
use crate::dominio::Pedido;
use crate::dominio::asignacion::{
    Asignacion, Cartera, Carteras, Cuenta, DURACION_DE_LA_TOMA, Origen, ParaLaPersona, PorRepartir, Toma,
    para_la_persona, repartir, tomar,
};
use crate::dominio::mi_dia::{Criterios, Lugar, seleccionar};

/// Quién atiende y quién tiene cada pedido: lo que hace falta para saber qué le toca a cada persona.
#[derive(Debug, Clone)]
pub(crate) struct Asignados {
    /// Quienes confirman hoy, por nombre.
    pub(crate) personas: Vec<(IdUsuario, String)>,
    /// Solo las de quienes confirman: la de alguien que ya no confirma no le quita las cuentas a nadie.
    pub(crate) carteras: Carteras,
    /// Las cuentas de la empresa, por id. Solo se cargan si hay carteras: sin ellas, la cuenta no importa.
    pub(crate) cuentas: HashMap<i64, Cuenta>,
    /// Las vigentes, por pedido: las tomas de cualquiera y lo repartido o asignado a quienes confirman (lo de alguien
    /// que ya no confirma vuelve a estar libre).
    pub(crate) asignaciones: HashMap<i64, Asignacion>,
    pub(crate) ahora: Timestamp,
}

impl Asignados {
    pub(crate) fn cuenta(&self, pedido: &Pedido) -> Option<&Cuenta> {
        self.cuentas.get(&pedido.fuente)
    }

    pub(crate) fn para(&self, persona: IdUsuario, pedido: &Pedido) -> ParaLaPersona {
        para_la_persona(
            persona,
            self.cuenta(pedido),
            self.asignaciones.get(&pedido.id),
            &self.carteras,
            self.ahora,
        )
    }

    /// Si la persona ve el pedido en su Mi día y en «Por pasar a Dropi»: lo que le toca, más lo que marcó ella.
    pub(crate) fn lo_ve(&self, persona: IdUsuario, pedido: &Pedido, marco: Option<IdUsuario>) -> bool {
        marco == Some(persona) || self.para(persona, pedido) != ParaLaPersona::NoEsSuyo
    }

    /// Las cuentas que atiende una persona, por país y nombre. `None` si no hay carteras (atiende todo).
    pub(crate) fn cuentas_de(&self, persona: IdUsuario) -> Option<Vec<Cuenta>> {
        if !self.carteras.hay() {
            return None;
        }
        let mut cuentas: Vec<Cuenta> = self.cuentas.values().cloned().collect();
        ordenar(&mut cuentas);
        Some(
            self.carteras
                .cuentas_de(persona, &cuentas)
                .into_iter()
                .cloned()
                .collect(),
        )
    }

    fn ids_de_personas(&self) -> Vec<IdUsuario> {
        self.personas.iter().map(|(u, _)| *u).collect()
    }
}

fn ordenar(cuentas: &mut [Cuenta]) {
    cuentas.sort_by_key(|c| (c.pais.clone(), nucleo::texto::normalizar(&c.nombre), c.id));
}

/// Una cuenta en la pantalla del reparto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CuentaEnReparto {
    pub(crate) cuenta: Cuenta,
    /// Sus pendientes en la ruta (sin lo programado para otro día ni lo ya marcado).
    pub(crate) pendientes: usize,
    /// Quienes la tienen en su cartera (directamente o por su país). Vacío: la atienden quienes no tienen cartera.
    pub(crate) la_tienen: Vec<IdUsuario>,
    /// Nadie de quienes confirman la atiende: sus pedidos no salen en el Mi día de nadie.
    pub(crate) sin_quien: bool,
}

/// Una persona que confirma, en la pantalla del reparto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PersonaEnReparto {
    pub(crate) usuario: IdUsuario,
    pub(crate) nombre: String,
    /// Vacía: atiende las cuentas que nadie tiene.
    pub(crate) cartera: Cartera,
    /// Las cuentas que atiende, en el orden de `cuentas`.
    pub(crate) atiende: Vec<i64>,
    /// Los pendientes de la ruta en su Mi día (los suyos, los libres de sus cuentas y los que otra está gestionando).
    pub(crate) en_su_dia: usize,
    /// De esos, los que le repartieron o le dieron a mano.
    pub(crate) asignados: usize,
    /// Los que está gestionando ahora (tomados).
    pub(crate) tomados: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VistaDelReparto {
    /// Por país y nombre.
    pub(crate) cuentas: Vec<CuentaEnReparto>,
    /// Los países de las cuentas, sin repetir.
    pub(crate) paises: Vec<String>,
    /// Quienes confirman, por nombre.
    pub(crate) personas: Vec<PersonaEnReparto>,
    /// Los pendientes de la ruta sin nadie (los que reparte «Repartir»).
    pub(crate) libres: usize,
    /// De esos, los de cuentas que nadie atiende: no se pueden repartir.
    pub(crate) sin_quien: usize,
    /// Los repartidos que siguen pendientes (los que quita «Quitar el reparto»).
    pub(crate) repartidos: usize,
    /// La de todas las carteras: para guardar una sin pisar el cambio de otro administrador.
    pub(crate) version: String,
}

/// Cómo quedó un reparto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Repartido {
    pub(crate) repartidos: u64,
    /// Los libres que nadie atiende.
    pub(crate) sin_quien: usize,
}

/// Lo que llega para cambiar la cartera de una persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CarteraEscrita {
    pub(crate) paises: Vec<String>,
    pub(crate) cuentas: Vec<i64>,
    /// La de [`VistaDelReparto::version`].
    pub(crate) version: String,
}

/// Lo que se audita de una cartera (países y cuentas: sin datos personales).
fn cartera_para_auditoria(cartera: Option<&Cartera>) -> serde_json::Value {
    let vacia = Cartera::default();
    let cartera = cartera.unwrap_or(&vacia);
    json!({
        "paises": cartera.paises,
        "cuentas": cartera.cuentas,
    })
}

fn asignacion_para_auditoria(asignacion: &Asignacion) -> serde_json::Value {
    json!({
        "usuario_id": asignacion.usuario.valor(),
        "origen": asignacion.origen.clave(),
    })
}

impl<C: Send> CasosDeUso<C> {
    /// Las carteras de quienes confirman, las cuentas (si hay carteras) y las asignaciones vigentes de `pedidos`.
    pub(super) async fn asignados(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedidos: &[i64],
        ahora: Timestamp,
    ) -> Result<Asignados, ErrorGestion> {
        let personas = self.equipo.quienes_gestionan(c, empresa).await?;
        let ids: Vec<IdUsuario> = personas.iter().map(|(u, _)| *u).collect();
        let carteras = self.asignaciones.carteras(c, empresa).await?.solo_de(&ids);
        let cuentas = if carteras.hay() {
            self.otros
                .cuentas(c, empresa)
                .await?
                .into_iter()
                .map(|cuenta| (cuenta.id, cuenta))
                .collect()
        } else {
            HashMap::new()
        };
        let asignaciones = self
            .asignaciones
            .asignaciones(c, empresa, pedidos)
            .await?
            .into_iter()
            .filter(|a| a.vigente(ahora) && (a.origen == Origen::Toma || ids.contains(&a.usuario)))
            .map(|a| (a.pedido, a))
            .collect();
        Ok(Asignados {
            personas,
            carteras,
            cuentas,
            asignaciones,
            ahora,
        })
    }

    /// La pantalla del reparto: las cuentas con quién las atiende, quienes confirman con su cartera y su carga, y
    /// cuántos pendientes hay sin nadie.
    pub(crate) async fn reparto(&self, actor: &ActorDeEmpresa) -> Result<VistaDelReparto, ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, _) = self.momento(&mut c, empresa).await?;
        let pendientes = self
            .pendientes(&mut c, empresa, actor.tienda(), momento.hoy)
            .await?;
        let ids: Vec<i64> = pendientes.iter().map(|p| p.pedido.id).collect();
        let todas = self.asignaciones.carteras(&mut c, empresa).await?;
        let mut cuentas = self.otros.cuentas(&mut c, empresa).await?;
        let mut asignados = self.asignados(&mut c, empresa, &ids, momento.ahora).await?;
        self.transacciones.confirmar(c).await?;
        ordenar(&mut cuentas);
        // La pantalla muestra las cuentas aunque no haya carteras.
        asignados.cuentas = cuentas.iter().map(|c| (c.id, c.clone())).collect();
        let quienes = asignados.ids_de_personas();

        let en_ruta: Vec<&Pedido> = pendientes
            .iter()
            .filter(|p| p.lugar(momento.hoy) == Lugar::Ruta)
            .map(|p| &p.pedido)
            .collect();
        let alguien_atiende =
            |cuenta: Option<&Cuenta>| quienes.iter().any(|p| asignados.carteras.atiende(*p, cuenta));
        let libres: Vec<&&Pedido> = en_ruta
            .iter()
            .filter(|p| !asignados.asignaciones.contains_key(&p.id))
            .collect();
        let sin_quien = libres
            .iter()
            .filter(|p| !alguien_atiende(asignados.cuenta(p)))
            .count();
        let repartidos = pendientes
            .iter()
            .filter(|p| {
                asignados
                    .asignaciones
                    .get(&p.pedido.id)
                    .is_some_and(|a| a.origen == Origen::Reparto)
            })
            .count();

        let mut paises: Vec<String> = cuentas.iter().map(|c| c.pais.clone()).collect();
        paises.dedup();
        let personas = asignados
            .personas
            .iter()
            .map(|(usuario, nombre)| {
                let usuario = *usuario;
                let de_ella = |p: &&&Pedido| {
                    asignados
                        .asignaciones
                        .get(&p.id)
                        .filter(|a| a.usuario == usuario)
                        .map(|a| a.origen)
                };
                PersonaEnReparto {
                    usuario,
                    nombre: nombre.clone(),
                    cartera: todas.de(usuario).cloned().unwrap_or_default(),
                    atiende: asignados
                        .carteras
                        .cuentas_de(usuario, &cuentas)
                        .into_iter()
                        .map(|c| c.id)
                        .collect(),
                    en_su_dia: en_ruta
                        .iter()
                        .filter(|p| asignados.para(usuario, p) != ParaLaPersona::NoEsSuyo)
                        .count(),
                    asignados: en_ruta
                        .iter()
                        .filter(|p| de_ella(p).is_some_and(|o| o != Origen::Toma))
                        .count(),
                    tomados: en_ruta
                        .iter()
                        .filter(|p| de_ella(p) == Some(Origen::Toma))
                        .count(),
                }
            })
            .collect();
        let cuentas = cuentas
            .into_iter()
            .map(|cuenta| CuentaEnReparto {
                pendientes: en_ruta.iter().filter(|p| p.fuente == cuenta.id).count(),
                la_tienen: asignados.carteras.la_tienen(&cuenta),
                sin_quien: !alguien_atiende(Some(&cuenta)),
                cuenta,
            })
            .collect();
        Ok(VistaDelReparto {
            cuentas,
            paises,
            personas,
            libres: libres.len(),
            sin_quien,
            repartidos,
            version: todas.version(),
        })
    }

    /// Cambia la cartera entera de una persona que confirma (vacía: atiende lo que nadie tiene).
    pub(crate) async fn guardar_cartera(
        &self,
        actor: &ActorDeEmpresa,
        persona: IdUsuario,
        escrita: CarteraEscrita,
        ip: IpAddr,
    ) -> Result<(), ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let personas = self.equipo.quienes_gestionan(&mut c, empresa).await?;
        if !personas.iter().any(|(u, _)| *u == persona) {
            return Err(ErrorGestion::de_campo(
                "usuario_id",
                "Solo tienen cartera quienes confirman: personas activas con «Gestionar pedidos» que no son \
                 administradoras.",
            ));
        }
        let todas = self.asignaciones.carteras(&mut c, empresa).await?;
        if todas.version() != escrita.version {
            return Err(ErrorGestion::Cambiado);
        }
        let cuentas = self.otros.cuentas(&mut c, empresa).await?;
        let paises: BTreeSet<String> = escrita.paises.iter().map(|p| p.trim().to_uppercase()).collect();
        if paises.iter().any(|p| !cuentas.iter().any(|c| c.pais == *p)) {
            return Err(ErrorGestion::de_campo(
                "paises",
                "La empresa no tiene cuentas de ese país.",
            ));
        }
        if escrita
            .cuentas
            .iter()
            .any(|id| !cuentas.iter().any(|c| c.id == *id))
        {
            return Err(ErrorGestion::de_campo("cuentas", "Esa cuenta no existe."));
        }
        // Una cuenta de un país que ya tiene entero sobra.
        let nueva = Cartera {
            cuentas: escrita
                .cuentas
                .iter()
                .copied()
                .filter(|id| {
                    cuentas
                        .iter()
                        .find(|c| c.id == *id)
                        .is_some_and(|c| !paises.contains(&c.pais))
                })
                .collect(),
            paises,
        };
        let antes = todas.de(persona);
        if antes.cloned().unwrap_or_default() == nueva {
            self.transacciones.confirmar(c).await?;
            return Ok(());
        }
        self.asignaciones
            .guardar_cartera(&mut c, empresa, persona, &nueva)
            .await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "cartera.cambiada", "cartera", persona.valor())
            .en_empresa(empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(cartera_para_auditoria(antes))
            .despues(cartera_para_auditoria(Some(&nueva)));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// GES-16 · Reparte los pendientes libres de la ruta entre quienes confirman: cada uno vuelve a quien lo gestionó
    /// por última vez (si lo atiende) y los demás van a quien menos tiene.
    pub(crate) async fn repartir(
        &self,
        actor: &ActorDeEmpresa,
        ip: IpAddr,
    ) -> Result<Repartido, ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, _) = self.momento(&mut c, empresa).await?;
        let pendientes = self
            .pendientes(&mut c, empresa, actor.tienda(), momento.hoy)
            .await?;
        let ids: Vec<i64> = pendientes.iter().map(|p| p.pedido.id).collect();
        let asignados = self.asignados(&mut c, empresa, &ids, momento.ahora).await?;
        // En el orden de la ruta: por color, primero lo que no tiene gestión.
        // Con una tienda, se reparte solo lo suyo y se equilibra con lo que cada persona ya tiene de ella.
        let (en_orden, _) = seleccionar(&pendientes, &Criterios::default(), momento.hoy, usize::MAX);
        let mut ya_tienen: HashMap<IdUsuario, usize> = HashMap::new();
        let mut por_repartir: Vec<PorRepartir<'_>> = Vec::new();
        for p in &en_orden {
            match asignados.asignaciones.get(&p.pedido.id) {
                Some(a) if a.origen != Origen::Toma => *ya_tienen.entry(a.usuario).or_default() += 1,
                Some(_) => {}
                None => por_repartir.push(PorRepartir {
                    pedido: p.pedido.id,
                    cuenta: asignados.cuenta(&p.pedido),
                    ultima: p.estado.ultima.as_ref().map(|g| g.usuario),
                }),
            }
        }
        let reparto = repartir(
            &por_repartir,
            &asignados.ids_de_personas(),
            &asignados.carteras,
            &ya_tienen,
        );
        let repartidos = self
            .asignaciones
            .asignar(
                &mut c,
                empresa,
                &reparto.asignaciones,
                Origen::Reparto,
                actor.usuario,
                momento.ahora,
            )
            .await?;
        let mut por_persona: HashMap<i64, usize> = HashMap::new();
        for (_, persona) in &reparto.asignaciones {
            *por_persona.entry(persona.valor()).or_default() += 1;
        }
        let entrada = EntradaAuditoria::nueva(MODULO, "pedidos.repartidos", "empresa", empresa.valor())
            .en_empresa(empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(json!({
                "repartidos": repartidos,
                "sin_quien": reparto.sin_quien,
                "por_persona": por_persona,
                "tienda": actor.tienda(),
            }));
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(Repartido {
            repartidos,
            sin_quien: reparto.sin_quien,
        })
    }

    /// Quita lo repartido: esos pedidos vuelven a ser de quienes atienden su cuenta. Lo asignado a mano y las tomas
    /// siguen. Con una tienda elegida, solo lo de sus pendientes. Devuelve cuántos quitó.
    pub(crate) async fn quitar_reparto(
        &self,
        actor: &ActorDeEmpresa,
        ip: IpAddr,
    ) -> Result<u64, ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let de_la_tienda = match actor.tienda() {
            Some(tienda) => {
                let (momento, _) = self.momento(&mut c, empresa).await?;
                let pendientes = self
                    .pendientes(&mut c, empresa, Some(tienda), momento.hoy)
                    .await?;
                Some(pendientes.iter().map(|p| p.pedido.id).collect::<Vec<i64>>())
            }
            None => None,
        };
        let quitados = self
            .asignaciones
            .quitar_reparto(&mut c, empresa, de_la_tienda.as_deref())
            .await?;
        if quitados > 0 {
            let entrada = EntradaAuditoria::nueva(MODULO, "reparto.quitado", "empresa", empresa.valor())
                .en_empresa(empresa)
                .por(actor.usuario)
                .desde(ip)
                .antes(json!({ "repartidos": quitados, "tienda": actor.tienda() }));
            self.auditar(&mut c, entrada).await?;
            self.avisar_cambio(&mut c, empresa, TEMA).await?;
        }
        self.transacciones.confirmar(c).await?;
        Ok(quitados)
    }

    /// GES-15 · «Lo estoy gestionando»: quien abre un pedido pendiente lo toma por 15 minutos (o renueva su toma), si
    /// no lo tiene otra persona. Si ya se lo asignaron, sigue igual. Devuelve cómo quedó.
    pub(crate) async fn tomar(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
    ) -> Result<Asignacion, ErrorGestion> {
        Self::exigir_gestion(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let ahora = self.reloj.ahora();
        let el_pedido = self
            .otros
            .pedidos(&mut c, empresa, &[pedido])
            .await?
            .into_iter()
            .next()
            .ok_or(ErrorGestion::PedidoNoEncontrado)?;
        if !el_pedido.pendiente() {
            return Err(ErrorGestion::PedidoNoPendiente);
        }
        let personas = self.equipo.quienes_gestionan(&mut c, empresa).await?;
        let actual = match self
            .asignaciones
            .asignaciones(&mut c, empresa, &[pedido])
            .await?
            .into_iter()
            .find(|a| a.vigente(ahora))
        {
            Some(a) if a.origen != Origen::Toma && !personas.iter().any(|(u, _)| *u == a.usuario) => {
                // Lo de alguien que ya no confirma: queda libre.
                self.asignaciones
                    .quitar_de(&mut c, empresa, pedido, a.usuario)
                    .await?;
                None
            }
            otra => otra,
        };
        let actual = actual.as_ref();
        match tomar(actor.usuario, actual, ahora) {
            Ok(Toma::YaEsSuyo) => {
                let suya = actual.cloned().ok_or(ErrorGestion::PedidoNoEncontrado)?;
                self.transacciones.confirmar(c).await?;
                Ok(suya)
            }
            Ok(Toma::Tomar) => {
                let vence_en = ahora + DURACION_DE_LA_TOMA;
                if !self
                    .asignaciones
                    .tomar(&mut c, empresa, pedido, actor.usuario, ahora, vence_en)
                    .await?
                {
                    // Otra persona lo tomó al mismo tiempo.
                    let otra = self
                        .asignaciones
                        .asignaciones(&mut c, empresa, &[pedido])
                        .await?
                        .into_iter()
                        .next();
                    return Err(self.de_otra(&mut c, empresa, otra.as_ref()).await?);
                }
                self.avisar_cambio(&mut c, empresa, TEMA).await?;
                self.transacciones.confirmar(c).await?;
                Ok(Asignacion {
                    pedido,
                    usuario: actor.usuario,
                    origen: Origen::Toma,
                    asignada_en: ahora,
                    vence_en: Some(vence_en),
                })
            }
            Err(_) => Err(self.de_otra(&mut c, empresa, actual).await?),
        }
    }

    /// El error de un pedido que tiene otra persona, con su nombre.
    async fn de_otra(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        asignacion: Option<&Asignacion>,
    ) -> Result<ErrorGestion, ErrorGestion> {
        let Some(a) = asignacion else {
            return Ok(ErrorGestion::PedidoTomado("otra persona".into()));
        };
        let nombre = self
            .equipo
            .nombres(c, empresa, &[a.usuario])
            .await?
            .remove(&a.usuario)
            .unwrap_or_else(|| "otra persona".into());
        Ok(if a.origen == Origen::Toma {
            ErrorGestion::PedidoTomado(nombre)
        } else {
            ErrorGestion::PedidoAsignado(nombre)
        })
    }

    /// GES-15 · Suelta la toma de quien pregunta (cerró el pedido sin registrar nada).
    pub(crate) async fn soltar(&self, actor: &ActorDeEmpresa, pedido: i64) -> Result<(), ErrorGestion> {
        Self::exigir_gestion(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        if self
            .asignaciones
            .soltar(&mut c, empresa, pedido, actor.usuario)
            .await?
        {
            self.avisar_cambio(&mut c, empresa, TEMA).await?;
        }
        self.transacciones.confirmar(c).await?;
        Ok(())
    }

    /// Un administrador le da un pedido pendiente a una persona que confirma, o se lo quita (`None`: queda libre).
    pub(crate) async fn asignar_pedido(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
        persona: Option<IdUsuario>,
        ip: IpAddr,
    ) -> Result<(), ErrorGestion> {
        Self::exigir_administrador(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let ahora = self.reloj.ahora();
        let el_pedido = self
            .otros
            .pedidos(&mut c, empresa, &[pedido])
            .await?
            .into_iter()
            .next()
            .ok_or(ErrorGestion::PedidoNoEncontrado)?;
        if !el_pedido.pendiente() {
            return Err(ErrorGestion::PedidoNoPendiente);
        }
        let antes = self
            .asignaciones
            .asignaciones(&mut c, empresa, &[pedido])
            .await?
            .into_iter()
            .find(|a| a.vigente(ahora));
        match persona {
            Some(persona) => {
                let personas = self.equipo.quienes_gestionan(&mut c, empresa).await?;
                if !personas.iter().any(|(u, _)| *u == persona) {
                    return Err(ErrorGestion::de_campo(
                        "usuario_id",
                        "Solo se le puede dar un pedido a quien confirma.",
                    ));
                }
                if antes
                    .as_ref()
                    .is_some_and(|a| a.usuario == persona && a.origen == Origen::Manual)
                {
                    self.transacciones.confirmar(c).await?;
                    return Ok(());
                }
                self.asignaciones
                    .asignar(
                        &mut c,
                        empresa,
                        &[(pedido, persona)],
                        Origen::Manual,
                        actor.usuario,
                        ahora,
                    )
                    .await?;
            }
            None => {
                if antes.is_none() {
                    self.transacciones.confirmar(c).await?;
                    return Ok(());
                }
                self.asignaciones.quitar(&mut c, empresa, &[pedido]).await?;
            }
        }
        let mut entrada = EntradaAuditoria::nueva(MODULO, "pedido.asignado", "pedido", pedido)
            .en_empresa(empresa)
            .por(actor.usuario)
            .desde(ip);
        if let Some(a) = &antes {
            entrada = entrada.antes(asignacion_para_auditoria(a));
        }
        if let Some(persona) = persona {
            entrada =
                entrada.despues(json!({ "usuario_id": persona.valor(), "origen": Origen::Manual.clave() }));
        }
        self.auditar(&mut c, entrada).await?;
        self.avisar_cambio(&mut c, empresa, TEMA).await?;
        self.transacciones.confirmar(c).await?;
        Ok(())
    }
}
