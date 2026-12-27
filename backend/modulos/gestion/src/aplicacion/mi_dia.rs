//! Mi día (GES-01 a GES-04, GES-12 a GES-14) y la bandeja «Por pasar a Dropi» (GES-20).
//!
//! El servidor carga todos los pendientes de la empresa, calcula su estado de gestión, su color y su turno,
//! filtra y devuelve hasta 300 tarjetas con los conteos, la ruta, el progreso y el resultado de hoy (sin comparar
//! con ayer, a pedido del dueño el 09/12/2026).
//!
//! Con carteras o asignaciones (fase 8, ver `reparto`), cada persona ve lo que le toca: lo de sus cuentas que no es de
//! otra persona, lo que le asignaron y lo que marcó; lo que otra está gestionando va al final de su color. Sus
//! conteos, su ruta y su progreso son de eso. El equipo ve todo, con quién tiene cada pedido.
//!
//! Con una tienda de trabajo elegida (`ActorDeEmpresa::tienda`), todo es solo de esa tienda: los pendientes, los
//! resultados de hoy, el progreso y lo que está por pasar a Dropi.

use std::collections::{HashMap, HashSet};

use contratos::acceso::ActorDeEmpresa;
use jiff::civil::Date;
use nucleo::{IdEmpresa, IdUsuario};

use super::puertos::{NotasDelPedido, Resultados};
use super::reparto::Asignados;
use super::{CasosDeUso, ErrorGestion, Vista};
use crate::dominio::alertas::{Alertas, PedidoDelCliente, ReglasDeAlertas};
use crate::dominio::asignacion::{Asignacion, Cuenta, ParaLaPersona};
use crate::dominio::mi_dia::{
    Conteos, Criterios, Lugar, MAXIMO_DE_TARJETAS, Paso, Pendiente, ProductoEnRuta, conteos, productos, ruta,
    seleccionar,
};
use crate::dominio::precio::{AlertaDePrecio, LineaConPrecio, alerta_de_precio};
use crate::dominio::{EstadoDeGestion, Gestion, Pedido};

/// De quién son el progreso y el resultado de Mi día (GES-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ver {
    Persona(IdUsuario),
    Equipo,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ConsultaMiDia {
    /// `None`: el administrador ve al equipo; quien confirma, a sí misma.
    pub(crate) ver: Option<Ver>,
    pub(crate) criterios: Criterios,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tarjeta {
    pub(crate) pendiente: Pendiente,
    pub(crate) alerta_precio: Option<AlertaDePrecio>,
    /// GES-14 · Las demás alertas (vacías si no hay).
    pub(crate) alertas: Alertas,
    pub(crate) notas: Option<NotasDelPedido>,
    /// Quién lo tiene (vigente): tomado, repartido o asignado a mano.
    pub(crate) asignacion: Option<Asignacion>,
}

/// «Trabajados hoy X de N».
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Progreso {
    /// Pedidos con un resultado hoy (de la persona o del equipo).
    pub(crate) hechos: u32,
    /// Los de la ruta más los que el equipo marcó hoy.
    pub(crate) total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MiDia {
    pub(crate) hoy: Date,
    pub(crate) ver: Ver,
    /// A quiénes puede ver un administrador (vacío para los demás).
    pub(crate) personas: Vec<(IdUsuario, String)>,
    /// Los nombres de quienes aparecen en las tarjetas.
    pub(crate) nombres: HashMap<IdUsuario, String>,
    pub(crate) conteos: Conteos,
    pub(crate) ruta: [Paso; 3],
    pub(crate) productos: Vec<ProductoEnRuta>,
    pub(crate) progreso: Progreso,
    pub(crate) hoy_resultados: Resultados,
    pub(crate) tarjetas: Vec<Tarjeta>,
    /// Cuántos pedidos cumplen los filtros (las tarjetas llegan hasta 300).
    pub(crate) coinciden: usize,
    pub(crate) vista: Vista,
    /// El anticipo que se pide (ajustes).
    pub(crate) monto_anticipo: i64,
    /// Las cuentas que atiende la persona, si hay carteras (`None`: atiende todas).
    pub(crate) atiende: Option<Vec<Cuenta>>,
}

/// Un pedido marcado que Dropi aún muestra pendiente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PorPasar {
    pub(crate) pedido: Pedido,
    pub(crate) marca: Gestion,
    /// Minutos desde la marca.
    pub(crate) minutos: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BandejaPorPasar {
    /// De la marca más vieja a la más nueva.
    pub(crate) pedidos: Vec<PorPasar>,
    pub(crate) nombres: HashMap<IdUsuario, String>,
    pub(crate) vista: Vista,
    /// La espera de los ajustes: pasado ese tiempo se avisa a quien marcó.
    pub(crate) minutos_espera: u16,
}

/// Agrupa gestiones (en orden) por pedido.
pub(crate) fn por_pedido(gestiones: Vec<Gestion>) -> HashMap<i64, Vec<Gestion>> {
    let mut mapa: HashMap<i64, Vec<Gestion>> = HashMap::new();
    for g in gestiones {
        mapa.entry(g.pedido).or_default().push(g);
    }
    mapa
}

impl<C: Send> CasosDeUso<C> {
    /// Los pendientes de la empresa (o solo los de una tienda) con su estado de gestión, del más viejo al más nuevo.
    pub(super) async fn pendientes(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        tienda: Option<i64>,
        hoy: Date,
    ) -> Result<Vec<Pendiente>, ErrorGestion> {
        let mut pedidos = self.otros.pendientes(c, empresa).await?;
        if let Some(tienda) = tienda {
            pedidos.retain(|p| p.fuente == tienda);
        }
        let ids: Vec<i64> = pedidos.iter().map(|p| p.id).collect();
        let mut gestiones = por_pedido(self.repositorio.gestiones(c, empresa, &ids).await?);
        Ok(pedidos
            .into_iter()
            .map(|p| {
                let estado = EstadoDeGestion::de(&gestiones.remove(&p.id).unwrap_or_default(), hoy);
                Pendiente::nuevo(p, estado, hoy)
            })
            .collect())
    }

    /// GES-13 · La alerta de precio de cada pedido que la tiene.
    pub(crate) async fn alertas_de_precio(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedidos: &[&Pedido],
    ) -> Result<HashMap<i64, AlertaDePrecio>, ErrorGestion> {
        let consultas: Vec<(i64, u32, Date)> = pedidos
            .iter()
            .flat_map(|p| {
                p.lineas.iter().filter_map(|l| {
                    l.producto
                        .map(|producto| (producto, l.cantidad, p.fecha_creacion))
                })
            })
            .collect();
        if consultas.is_empty() {
            return Ok(HashMap::new());
        }
        let mut precios = self.otros.precios(c, empresa, &consultas).await?.into_iter();
        let mut alertas = HashMap::new();
        for p in pedidos {
            let lineas: Vec<LineaConPrecio> = p
                .lineas
                .iter()
                .map(|l| LineaConPrecio {
                    nombre: l.nombre.clone(),
                    cantidad: l.cantidad,
                    precio: l.producto.and_then(|_| precios.next().flatten()),
                })
                .collect();
            if let Some(alerta) = alerta_de_precio(&lineas, p.total) {
                alertas.insert(p.id, alerta);
            }
        }
        Ok(alertas)
    }

    /// GES-14 · Las alertas de unos pedidos que tienen alguna: las encendidas en los ajustes y las marcas de sus
    /// clientes. `con_cliente`: quien pregunta ve los datos del cliente; si no, solo las del pedido (dirección y
    /// cantidad).
    pub(crate) async fn alertas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        mut reglas: ReglasDeAlertas,
        con_cliente: bool,
        pedidos: &[&Pedido],
    ) -> Result<HashMap<i64, Alertas>, ErrorGestion> {
        if !con_cliente {
            reglas.otro_pedido = false;
            reglas.historial = false;
        }
        let mut clientes: Vec<i64> = if con_cliente {
            pedidos.iter().filter_map(|p| p.cliente_id).collect()
        } else {
            Vec::new()
        };
        clientes.sort_unstable();
        clientes.dedup();
        let mut por_cliente: HashMap<i64, Vec<PedidoDelCliente>> = HashMap::new();
        if reglas.miran_otros_pedidos() && !clientes.is_empty() {
            for p in self.otros.pedidos_de_clientes(c, empresa, &clientes).await? {
                por_cliente.entry(p.cliente).or_default().push(p);
            }
        }
        let marcas = if clientes.is_empty() {
            HashMap::new()
        } else {
            self.otros.marcas_de_clientes(c, empresa, &clientes).await?
        };
        Ok(pedidos
            .iter()
            .filter_map(|p| {
                let del_cliente = p
                    .cliente_id
                    .and_then(|cliente| por_cliente.get(&cliente))
                    .map_or(&[][..], Vec::as_slice);
                let sus_marcas = p
                    .cliente_id
                    .and_then(|cliente| marcas.get(&cliente))
                    .cloned()
                    .unwrap_or_default();
                let alertas = Alertas::de(p, reglas, del_cliente, sus_marcas);
                alertas.alguna().then_some((p.id, alertas))
            })
            .collect())
    }

    /// GES-01 a GES-04 · Mi día.
    pub(crate) async fn mi_dia(
        &self,
        actor: &ActorDeEmpresa,
        consulta: ConsultaMiDia,
    ) -> Result<MiDia, ErrorGestion> {
        let vista = Self::exigir_gestion(actor)?;
        let ver = a_quien_ve(actor, consulta.ver)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, ajustes) = self.momento(&mut c, empresa).await?;
        let hoy = momento.hoy;
        let todos = self.pendientes(&mut c, empresa, actor.tienda(), hoy).await?;
        let ids_pendientes: HashSet<i64> = todos.iter().map(|p| p.pedido.id).collect();
        let ids: Vec<i64> = ids_pendientes.iter().copied().collect();
        let asignados = self.asignados(&mut c, empresa, &ids, momento.ahora).await?;
        let pendientes = los_que_ve(todos, ver, &asignados);
        let (elegidos, coinciden) = seleccionar(&pendientes, &consulta.criterios, hoy, MAXIMO_DE_TARJETAS);
        let ids: Vec<i64> = elegidos.iter().map(|p| p.pedido.id).collect();

        let pedidos: Vec<&Pedido> = elegidos.iter().map(|p| &p.pedido).collect();
        let mut alertas = if ajustes.alerta_precio && vista.valores {
            self.alertas_de_precio(&mut c, empresa, &pedidos).await?
        } else {
            HashMap::new()
        };
        let mut otras_alertas = self
            .alertas(&mut c, empresa, ajustes.alertas, vista.clientes, &pedidos)
            .await?;
        let mut notas = self.repositorio.notas_de(&mut c, empresa, &ids).await?;
        let de_hoy = PendientesDeHoy {
            hoy,
            visibles: &pendientes,
            todos: &ids_pendientes,
        };
        let (hoy_resultados, progreso) = self
            .progreso_de_hoy(&mut c, actor, ver, de_hoy, &asignados)
            .await?;

        let usuarios: Vec<IdUsuario> = elegidos
            .iter()
            .flat_map(|p| {
                p.estado
                    .ultima
                    .iter()
                    .chain(p.estado.marca.iter())
                    .map(|g| g.usuario)
            })
            .chain(notas.values().map(|n| n.ultima.usuario))
            .chain(
                elegidos
                    .iter()
                    .filter_map(|p| asignados.asignaciones.get(&p.pedido.id).map(|a| a.usuario)),
            )
            .collect();
        let atiende = match ver {
            Ver::Persona(persona) => asignados.cuentas_de(persona),
            Ver::Equipo => None,
        };
        let Asignados {
            personas: quienes_confirman,
            mut asignaciones,
            ..
        } = asignados;
        let (personas, nombres) = self
            .personas_y_nombres(&mut c, actor, ver, hoy, usuarios, quienes_confirman)
            .await?;
        self.transacciones.confirmar(c).await?;

        let tarjetas = elegidos
            .into_iter()
            .map(|p| Tarjeta {
                alerta_precio: alertas.remove(&p.pedido.id),
                alertas: otras_alertas.remove(&p.pedido.id).unwrap_or_default(),
                notas: notas.remove(&p.pedido.id),
                asignacion: asignaciones.remove(&p.pedido.id),
                pendiente: p.clone(),
            })
            .collect();
        Ok(MiDia {
            hoy,
            ver,
            personas,
            nombres,
            conteos: conteos(&pendientes, hoy),
            ruta: ruta(&pendientes, hoy),
            productos: productos(&pendientes, hoy),
            progreso,
            hoy_resultados,
            tarjetas,
            coinciden,
            vista,
            monto_anticipo: ajustes.monto_anticipo,
            atiende,
        })
    }

    /// GES-04 · Lo de hoy de quien se ve: sus resultados (con una tienda, solo los de sus pedidos) y el avance: lo hecho
    /// de lo que hay en ruta más lo que se marcó hoy. Quien confirma cuenta lo marcado que sigue pendiente si lo ve, y
    /// lo que ya salió si es de sus cuentas.
    async fn progreso_de_hoy(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        ver: Ver,
        de_hoy: PendientesDeHoy<'_>,
        asignados: &Asignados,
    ) -> Result<(Resultados, Progreso), ErrorGestion> {
        let PendientesDeHoy {
            hoy,
            visibles: pendientes,
            todos: ids_pendientes,
        } = de_hoy;
        let empresa = actor.empresa;
        let usuario = match ver {
            Ver::Persona(u) => Some(u),
            Ver::Equipo => None,
        };
        let mut resultados = self.repositorio.resultados(c, empresa, hoy, usuario).await?;
        let mut marcados = self.repositorio.marcados_el_dia(c, empresa, hoy).await?;
        if let Some(tienda) = actor.tienda() {
            let ids: Vec<i64> = resultados
                .iter()
                .map(|(id, _)| *id)
                .chain(marcados.iter().copied())
                .collect();
            let de_la_tienda: HashSet<i64> = self
                .otros
                .de_la_cuenta(c, empresa, tienda, &ids)
                .await?
                .into_iter()
                .collect();
            resultados.retain(|(id, _)| de_la_tienda.contains(id));
            marcados.retain(|id| de_la_tienda.contains(id));
        }
        let hoy_resultados = Resultados::de(resultados.into_iter().map(|(_, r)| r));
        let en_ruta: HashSet<i64> = pendientes
            .iter()
            .filter(|p| p.lugar(hoy) == Lugar::Ruta)
            .map(|p| p.pedido.id)
            .collect();
        marcados.retain(|id| !en_ruta.contains(id));
        let marcados_hoy = match ver {
            Ver::Equipo => marcados.len(),
            Ver::Persona(persona) => {
                let visibles: HashSet<i64> = pendientes.iter().map(|p| p.pedido.id).collect();
                let salieron: Vec<i64> = marcados
                    .iter()
                    .copied()
                    .filter(|id| !ids_pendientes.contains(id))
                    .collect();
                let siguen = marcados.iter().filter(|id| visibles.contains(id)).count();
                let de_sus_cuentas = if asignados.carteras.hay() && !salieron.is_empty() {
                    self.otros
                        .pedidos(c, empresa, &salieron)
                        .await?
                        .iter()
                        .filter(|p| asignados.carteras.atiende(persona, asignados.cuenta(p)))
                        .count()
                } else {
                    salieron.len()
                };
                siguen + de_sus_cuentas
            }
        };
        let progreso = Progreso {
            hechos: hoy_resultados.total(),
            total: u32::try_from(en_ruta.len() + marcados_hoy).unwrap_or(u32::MAX),
        };
        Ok((hoy_resultados, progreso))
    }

    /// Los nombres de las personas de las tarjetas y, para un administrador, a quién puede ver: quienes confirman, quienes
    /// gestionaron hoy y la persona que está viendo, por nombre.
    async fn personas_y_nombres(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
        ver: Ver,
        hoy: Date,
        mut usuarios: Vec<IdUsuario>,
        quienes_confirman: Vec<(IdUsuario, String)>,
    ) -> Result<(Vec<(IdUsuario, String)>, HashMap<IdUsuario, String>), ErrorGestion> {
        let empresa = actor.empresa;
        let personas = if actor.es_administrador() {
            let mut personas = quienes_confirman;
            let ademas = self
                .repositorio
                .quienes_gestionaron(c, empresa, hoy)
                .await?
                .into_iter()
                .chain(match ver {
                    Ver::Persona(u) => Some(u),
                    Ver::Equipo => None,
                });
            for u in ademas {
                if !personas.iter().any(|(p, _)| *p == u) {
                    usuarios.push(u);
                    personas.push((u, String::new()));
                }
            }
            personas
        } else {
            Vec::new()
        };
        usuarios.sort_unstable();
        usuarios.dedup();
        let nombres = self.equipo.nombres(c, empresa, &usuarios).await?;
        let mut personas: Vec<(IdUsuario, String)> = personas
            .into_iter()
            .map(|(u, nombre)| {
                let nombre = if nombre.is_empty() {
                    nombres.get(&u).cloned().unwrap_or_default()
                } else {
                    nombre
                };
                (u, nombre)
            })
            .filter(|(_, nombre)| !nombre.is_empty())
            .collect();
        personas.sort_by_key(|(_, nombre)| nucleo::texto::normalizar(nombre));
        Ok((personas, nombres))
    }

    /// GES-20 · Lo marcado que Dropi aún muestra pendiente, de la marca más vieja a la más nueva, con el número
    /// para copiar. Sale solo cuando la sincronización trae el cambio. Quien confirma ve lo que le toca (ver
    /// `reparto`) y lo que marcó; el administrador, todo. Con una tienda elegida, solo lo de esa tienda.
    pub(crate) async fn por_pasar(&self, actor: &ActorDeEmpresa) -> Result<BandejaPorPasar, ErrorGestion> {
        let vista = Self::exigir_gestion(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, ajustes) = self.momento(&mut c, empresa).await?;
        let marcados = self.repositorio.marcados(&mut c, empresa).await?;
        let pedidos: Vec<Pedido> = self
            .otros
            .pedidos(&mut c, empresa, &marcados)
            .await?
            .into_iter()
            .filter(|p| p.pendiente() && actor.ve_tienda(p.fuente))
            .collect();
        let ids: Vec<i64> = pedidos.iter().map(|p| p.id).collect();
        let mut gestiones = por_pedido(self.repositorio.gestiones(&mut c, empresa, &ids).await?);
        let asignados = if actor.es_administrador() {
            None
        } else {
            Some(self.asignados(&mut c, empresa, &ids, momento.ahora).await?)
        };
        let mut lista: Vec<PorPasar> = pedidos
            .into_iter()
            .filter_map(|pedido| {
                let estado =
                    EstadoDeGestion::de(&gestiones.remove(&pedido.id).unwrap_or_default(), momento.hoy);
                estado.marca.map(|marca| PorPasar {
                    minutos: (momento.ahora.as_second() - marca.registrada_en.as_second()) / 60,
                    pedido,
                    marca,
                })
            })
            .filter(|p| {
                asignados
                    .as_ref()
                    .is_none_or(|a| a.lo_ve(actor.usuario, &p.pedido, Some(p.marca.usuario)))
            })
            .collect();
        lista.sort_by_key(|p| (p.marca.registrada_en, p.marca.id));
        let mut usuarios: Vec<IdUsuario> = lista.iter().map(|p| p.marca.usuario).collect();
        usuarios.sort_unstable();
        usuarios.dedup();
        let nombres = self.equipo.nombres(&mut c, empresa, &usuarios).await?;
        self.transacciones.confirmar(c).await?;
        Ok(BandejaPorPasar {
            pedidos: lista,
            nombres,
            vista,
            minutos_espera: ajustes.minutos_espera_reflejo,
        })
    }
}

/// Los pendientes de hoy: los que ve quien se ve y los números de todos (también los que no ve).
#[derive(Debug, Clone, Copy)]
struct PendientesDeHoy<'a> {
    hoy: Date,
    visibles: &'a [Pendiente],
    todos: &'a HashSet<i64>,
}

/// GES-01 · A quién se ve: lo pedido (otra persona o el equipo, solo un administrador) o, sin pedirlo, el equipo para un
/// administrador y la propia persona para quien confirma.
fn a_quien_ve(actor: &ActorDeEmpresa, pedido: Option<Ver>) -> Result<Ver, ErrorGestion> {
    match pedido {
        Some(ver) if !actor.es_administrador() && ver != Ver::Persona(actor.usuario) => {
            Err(ErrorGestion::SinPermiso)
        }
        Some(ver) => Ok(ver),
        None if actor.es_administrador() => Ok(Ver::Equipo),
        None => Ok(Ver::Persona(actor.usuario)),
    }
}

/// GES-15 y GES-16 · Los pendientes que ve: el equipo, todos; una persona, los que le tocan (ver `reparto`), marcando los
/// que tomó otra.
fn los_que_ve(todos: Vec<Pendiente>, ver: Ver, asignados: &Asignados) -> Vec<Pendiente> {
    match ver {
        Ver::Equipo => todos,
        Ver::Persona(persona) => todos
            .into_iter()
            .filter_map(|mut p| {
                let marco = p.estado.marca.as_ref().map(|m| m.usuario);
                if !asignados.lo_ve(persona, &p.pedido, marco) {
                    return None;
                }
                p.tomado_por_otra = matches!(
                    asignados.para(persona, &p.pedido),
                    ParaLaPersona::TomadoPorOtra(_)
                );
                Some(p)
            })
            .collect(),
    }
}
