//! Lo de la gestión en la ficha de un pedido (GES-11, GES-13, GES-14, GES-17, el seguimiento de GES-18 y GES-19 y
//! las oficinas de su ciudad, ENV-08) y el WhatsApp (NOT-02, NOT-03, NOT-10; también el de novedades y oficina).
//!
//! La línea de tiempo junta, de lo más nuevo a lo más viejo: las gestiones vigentes (también las de seguimiento),
//! las notas, los cambios de grupo que trajo Dropi (con a quién se atribuyó cada salida de pendiente) y los
//! anticipos.

use std::collections::HashMap;

use contratos::acceso::ActorDeEmpresa;
use jiff::Timestamp;
use jiff::civil::Date;
use nucleo::IdUsuario;
use nucleo::texto::normalizar;

use super::atribucion::salida_sin_marcar;
use super::mi_dia::por_pedido;
use super::puertos::{
    Anticipo, Atribucion, CambioDeEstado, Comprobante, Nota, OficinaSugerida, ProductoDelPedido,
};
use super::seguimiento::desde_cuando;
use super::{CasosDeUso, ErrorGestion, Vista};
use crate::dominio::alertas::Alertas;
use crate::dominio::asignacion::Asignacion;
use crate::dominio::precio::AlertaDePrecio;
use crate::dominio::recomendada::RecomendacionDelPedido;
use crate::dominio::seguimiento::{EstadoDeSeguimiento, GestionDeSeguimiento, Proceso, Turno};
use crate::dominio::whatsapp::{
    ContextoDelMensaje, lleva_precios, numero_con_prefijo, para_el_pedido, precios_del_pedido, sugerida,
    unica, variables, variables_de,
};
use crate::dominio::{Color, EstadoDeGestion, Gestion, Pedido};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Suceso {
    Gestion(Gestion),
    /// GES-18 y GES-19 · Una gestión de novedad u oficina.
    Seguimiento(GestionDeSeguimiento),
    /// Con el nombre del estado del pedido en Dropi cuando se escribió.
    Nota(Nota, Option<String>),
    Cambio(CambioDeEstado, Option<Atribucion>),
    AnticipoRegistrado(Anticipo),
    AnticipoAnulado(Anticipo),
}

impl Suceso {
    pub(crate) fn en(&self) -> Timestamp {
        match self {
            Self::Gestion(g) => g.registrada_en,
            Self::Seguimiento(g) => g.registrada_en,
            Self::Nota(n, _) => n.creada_en,
            Self::Cambio(c, _) => c.ocurrido_en,
            Self::AnticipoRegistrado(a) => a.registrado_en,
            Self::AnticipoAnulado(a) => a.anulado.map_or(a.registrado_en, |(_, en)| en),
        }
    }
}

/// GES-18 y GES-19 · En qué va el seguimiento de un pedido en novedad o en oficina.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SeguimientoDeLaFicha {
    pub(crate) proceso: Proceso,
    pub(crate) desde: Timestamp,
    pub(crate) color: (Color, i32),
    pub(crate) estado: EstadoDeSeguimiento,
    pub(crate) turno: Turno,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FichaDeGestion {
    pub(crate) pedido: Pedido,
    pub(crate) vista: Vista,
    pub(crate) hoy: Date,
    pub(crate) estado: EstadoDeGestion,
    /// El semáforo, si está pendiente.
    pub(crate) color: Option<(Color, i32)>,
    /// Se le pueden registrar avisos y marcas (está pendiente y quien pregunta gestiona pedidos).
    pub(crate) se_puede_gestionar: bool,
    /// Dropi lo sacó de pendiente hace poco sin marca: todavía se puede marcar (marca tardía).
    pub(crate) se_puede_marcar_tarde: bool,
    pub(crate) alerta_precio: Option<AlertaDePrecio>,
    /// GES-14 · Las demás alertas (vacías si no hay). Las del cliente, solo si quien pregunta lo ve.
    pub(crate) alertas: Alertas,
    pub(crate) productos: Vec<ProductoDelPedido>,
    pub(crate) anticipo: Option<(Anticipo, Option<Comprobante>)>,
    /// De lo más nuevo a lo más viejo.
    pub(crate) linea_de_tiempo: Vec<Suceso>,
    pub(crate) nombres: HashMap<IdUsuario, String>,
    /// Quién lo tiene, si está pendiente: tomado, repartido o asignado a mano (ver `reparto`).
    pub(crate) asignacion: Option<Asignacion>,
    /// A quiénes se lo puede dar el administrador (quienes confirman), si está pendiente. Vacío para los demás.
    pub(crate) asignables: Vec<(IdUsuario, String)>,
    pub(crate) monto_anticipo: i64,
    /// GES-18 y GES-19 · Si está en novedad o en oficina (y no se retiró).
    pub(crate) seguimiento: Option<SeguimientoDeLaFicha>,
    /// Se le pueden registrar gestiones de seguimiento (está en novedad u oficina y quien pregunta lo sigue).
    pub(crate) se_puede_seguir: bool,
    /// ENV-08 · Las oficinas de la empresa en la ciudad del cliente.
    pub(crate) oficinas: Vec<OficinaSugerida>,
    /// ENV-12 · La transportadora que la empresa recomienda para el pedido, si recomienda alguna en su
    /// ciudad.
    pub(crate) recomendada: Option<RecomendacionDelPedido>,
}

/// Para qué se arma el WhatsApp de un pedido.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ConsultaWhatsApp {
    /// El aviso en que va (cambia el del estado del pedido, p. ej. justo antes de guardarlo).
    pub(crate) aviso: Option<u8>,
    /// Si se pide anticipo (cambia el del estado del pedido).
    pub(crate) anticipo: Option<bool>,
    /// GES-18 y GES-19 · Las plantillas de una novedad o de oficina; `None`: las de confirmación.
    pub(crate) proceso: Option<Proceso>,
    /// GES-19 · La oficina elegida para `{oficina}` (una de las de la ciudad del pedido).
    pub(crate) oficina: Option<i64>,
}

#[cfg(test)]
impl ConsultaWhatsApp {
    pub(crate) fn confirmacion(aviso: Option<u8>, anticipo: Option<bool>) -> Self {
        Self {
            aviso,
            anticipo,
            ..Self::default()
        }
    }
}

/// Una plantilla rellena con los datos del pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mensaje {
    pub(crate) plantilla: i64,
    pub(crate) nombre: String,
    /// Con las variables rellenas; `{datos}` queda para las líneas de los datos marcados.
    pub(crate) texto: String,
    /// Los datos que salen marcados.
    pub(crate) datos: Vec<String>,
    pub(crate) de_producto: bool,
}

/// NOT-10 · Un dato del pedido que se puede marcar para el mensaje (una línea de `{datos}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatoDelPedido {
    pub(crate) clave: &'static str,
    pub(crate) etiqueta: &'static str,
    /// Vacío si el pedido no lo tiene (p. ej. la guía antes de que Dropi la genere).
    pub(crate) valor: String,
    /// La línea que va en el mensaje («*Dirección:* Calle 10 # 20-30»); vacía si no hay valor.
    pub(crate) linea: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WhatsApp {
    /// El celular con el prefijo de su país (solo dígitos), si se pudo leer: el del cliente o, si es de otro
    /// país, el del pedido tal cual.
    pub(crate) numero: Option<String>,
    /// Como llegó en el pedido.
    pub(crate) telefono: String,
    pub(crate) nombre_cliente: String,
    /// Primero las del producto del pedido, luego las generales.
    pub(crate) mensajes: Vec<Mensaje>,
    /// NOT-03 · La que se abre sola: la única que sirve para el aviso en que va el pedido.
    pub(crate) sugerida: Option<i64>,
    /// NOT-10 · Los datos que se pueden marcar, en el orden de sus líneas.
    pub(crate) datos: Vec<DatoDelPedido>,
    /// GES-19 y ENV-08 · En oficina, las de la ciudad del pedido (para elegir otra) y la que va en `{oficina}`.
    pub(crate) oficinas: Vec<OficinaSugerida>,
    pub(crate) oficina: Option<i64>,
}

/// El contexto de las plantillas de un proceso (`notificaciones`).
pub(crate) fn contexto_de(proceso: Option<Proceso>) -> notificaciones::api::Contexto {
    match proceso {
        None => notificaciones::api::Contexto::Confirmacion,
        Some(Proceso::Novedad) => notificaciones::api::Contexto::Novedad,
        Some(Proceso::Oficina) => notificaciones::api::Contexto::Oficina,
    }
}

impl<C: Send> CasosDeUso<C> {
    /// GES-11 · Lo de la gestión de un pedido, con su línea de tiempo.
    pub(crate) async fn ficha(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
    ) -> Result<FichaDeGestion, ErrorGestion> {
        let vista = Self::exigir_ver(actor)?;
        let gestiona = Self::exigir_gestion(actor).is_ok();
        let sigue = Self::exigir_seguimiento(actor).is_ok();
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, ajustes) = self.momento(&mut c, empresa).await?;
        let el_pedido = self
            .otros
            .pedidos(&mut c, empresa, &[pedido])
            .await?
            .into_iter()
            .next()
            .ok_or(ErrorGestion::PedidoNoEncontrado)?;
        let gestiones = self.repositorio.gestiones(&mut c, empresa, &[pedido]).await?;
        let estado = EstadoDeGestion::de(&gestiones, momento.hoy);
        let pendiente = el_pedido.pendiente();
        let (asignacion, asignables) = if pendiente {
            let mut asignados = self.asignados(&mut c, empresa, &[pedido], momento.ahora).await?;
            let asignables = if actor.es_administrador() {
                asignados.personas
            } else {
                Vec::new()
            };
            (asignados.asignaciones.remove(&pedido), asignables)
        } else {
            (None, Vec::new())
        };
        let se_puede_marcar_tarde = gestiona
            && !pendiente
            && !el_pedido.retirado
            && salida_sin_marcar(
                self.repositorio.as_ref(),
                self.otros.as_ref(),
                &mut c,
                empresa,
                &el_pedido,
                momento.ahora,
            )
            .await?
            .is_some();
        let alerta_precio = if ajustes.alerta_precio && vista.valores {
            self.alertas_de_precio(&mut c, empresa, &[&el_pedido])
                .await?
                .remove(&pedido)
        } else {
            None
        };
        let alertas = self
            .alertas(&mut c, empresa, ajustes.alertas, vista.clientes, &[&el_pedido])
            .await?
            .remove(&pedido)
            .unwrap_or_default();
        let mut catalogados: Vec<i64> = el_pedido.lineas.iter().filter_map(|l| l.producto).collect();
        catalogados.sort_unstable();
        catalogados.dedup();
        let productos = self
            .otros
            .productos(&mut c, empresa, &catalogados, momento.hoy)
            .await?;

        let historial = self.otros.historial(&mut c, empresa, pedido).await?;
        let seguimientos = self.seguimientos.seguimientos(&mut c, empresa, &[pedido]).await?;
        let seguimiento = Proceso::del_grupo(&el_pedido.grupo)
            .filter(|_| !el_pedido.retirado)
            .map(|proceso| {
                let desde = desde_cuando(&el_pedido, &historial);
                let gestiones: Vec<GestionDeSeguimiento> = seguimientos
                    .iter()
                    .filter(|g| g.proceso == proceso)
                    .cloned()
                    .collect();
                let estado = EstadoDeSeguimiento::de(&gestiones, desde, momento.hoy);
                let entro = ajustes.zona.to_datetime(desde).date();
                SeguimientoDeLaFicha {
                    proceso,
                    desde,
                    color: (Color::de(entro, momento.hoy), Color::dias(entro, momento.hoy)),
                    turno: Turno::de(&estado, momento.hoy),
                    estado,
                }
            });
        let oficinas = self.otros.oficinas(&mut c, empresa, &el_pedido).await?;
        let nombres_de_productos: HashMap<i64, String> =
            productos.iter().map(|p| (p.id, p.nombre.clone())).collect();
        let recomendada = self
            .otros
            .recomendacion(&mut c, empresa, &el_pedido)
            .await?
            .and_then(|r| RecomendacionDelPedido::de(r, &el_pedido, &nombres_de_productos));
        let mut atribuciones: HashMap<i64, Atribucion> = self
            .repositorio
            .atribuciones_del_pedido(&mut c, empresa, pedido)
            .await?
            .into_iter()
            .map(|a| (a.historial, a))
            .collect();
        let mut estados: HashMap<i64, String> = historial
            .iter()
            .map(|h| (h.estado_externo_id, h.estado.clone()))
            .collect();
        estados.insert(el_pedido.estado_externo_id, el_pedido.estado.clone());
        let notas = self.repositorio.notas(&mut c, empresa, pedido).await?;
        let anticipos = self.repositorio.anticipos(&mut c, empresa, pedido).await?;
        let vigente = anticipos.iter().find(|a| a.anulado.is_none()).cloned();
        let anticipo = match vigente {
            Some(a) => {
                let comprobante = match a.datos.comprobante {
                    Some(archivo) => {
                        self.comprobantes
                            .ver(&mut c, empresa, archivo, momento.ahora)
                            .await?
                    }
                    None => None,
                };
                Some((a, comprobante))
            }
            None => None,
        };

        let mut linea: Vec<Suceso> = gestiones.iter().cloned().map(Suceso::Gestion).collect();
        linea.extend(seguimientos.into_iter().map(Suceso::Seguimiento));
        linea.extend(notas.into_iter().map(|n| {
            let estado = estados.get(&n.estado_externo_id).cloned();
            Suceso::Nota(n, estado)
        }));
        linea.extend(historial.into_iter().map(|h| {
            let atribucion = atribuciones.remove(&h.historial);
            Suceso::Cambio(h, atribucion)
        }));
        for a in anticipos {
            if a.anulado.is_some() {
                linea.push(Suceso::AnticipoAnulado(a.clone()));
            }
            linea.push(Suceso::AnticipoRegistrado(a));
        }
        linea.sort_by_key(|s| std::cmp::Reverse(s.en()));

        let mut usuarios: Vec<IdUsuario> = linea
            .iter()
            .flat_map(|s| match s {
                Suceso::Gestion(g) => vec![g.usuario],
                Suceso::Seguimiento(g) => vec![g.usuario],
                Suceso::Nota(n, _) => vec![n.usuario],
                Suceso::Cambio(_, a) => a.iter().filter_map(|a| a.marca.map(|(u, _)| u)).collect(),
                Suceso::AnticipoRegistrado(a) => vec![a.registrado_por],
                Suceso::AnticipoAnulado(a) => a.anulado.iter().map(|(u, _)| *u).collect(),
            })
            .chain(asignacion.as_ref().map(|a| a.usuario))
            .collect();
        usuarios.sort_unstable();
        usuarios.dedup();
        let nombres = self.equipo.nombres(&mut c, empresa, &usuarios).await?;
        self.transacciones.confirmar(c).await?;
        Ok(FichaDeGestion {
            color: pendiente.then(|| {
                (
                    Color::de(el_pedido.fecha_creacion, momento.hoy),
                    Color::dias(el_pedido.fecha_creacion, momento.hoy),
                )
            }),
            se_puede_gestionar: gestiona && pendiente && !el_pedido.retirado,
            se_puede_seguir: sigue && seguimiento.is_some(),
            seguimiento,
            oficinas,
            recomendada,
            se_puede_marcar_tarde,
            pedido: el_pedido,
            vista,
            hoy: momento.hoy,
            estado,
            alerta_precio,
            alertas,
            productos,
            anticipo,
            linea_de_tiempo: linea,
            nombres,
            monto_anticipo: ajustes.monto_anticipo,
            asignacion,
            asignables,
        })
    }

    /// NOT-02, NOT-03 y NOT-10 · Las plantillas rellenas con los datos del pedido, la que se abre sola y los
    /// datos que se pueden marcar. Las de confirmación piden `gestionar_pedidos`; las de una novedad o de oficina
    /// (GES-18, GES-19), `gestionar_seguimiento`. En oficina, `{oficina}` es la dirección de la oficina elegida (o
    /// la primera de la ciudad, o la del pedido si ya dice que reclama en oficina). NOT-11 · `{precio_2}`… y
    /// `{precios}` son los precios por cantidad de hoy de sus productos (en una plantilla de productos, de los suyos).
    pub(crate) async fn whatsapp(
        &self,
        actor: &ActorDeEmpresa,
        pedido: i64,
        consulta: ConsultaWhatsApp,
    ) -> Result<WhatsApp, ErrorGestion> {
        match consulta.proceso {
            None => Self::exigir_gestion(actor)?,
            Some(_) => Self::exigir_seguimiento(actor)?,
        };
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (momento, ajustes) = self.momento(&mut c, empresa).await?;
        let el_pedido = self
            .otros
            .pedidos(&mut c, empresa, &[pedido])
            .await?
            .into_iter()
            .next()
            .ok_or(ErrorGestion::PedidoNoEncontrado)?;
        // El aviso en que va y si espera anticipo: los de sus gestiones de confirmación o, en el seguimiento, el
        // aviso de su proceso desde que entró.
        let (aviso_actual, esperando_anticipo) = match consulta.proceso {
            None => {
                let estado = EstadoDeGestion::de(
                    &por_pedido(self.repositorio.gestiones(&mut c, empresa, &[pedido]).await?)
                        .remove(&pedido)
                        .unwrap_or_default(),
                    momento.hoy,
                );
                (estado.aviso, estado.esperando_anticipo)
            }
            Some(proceso) => {
                let historial = self.otros.historial(&mut c, empresa, pedido).await?;
                let desde = desde_cuando(&el_pedido, &historial);
                let gestiones: Vec<GestionDeSeguimiento> = self
                    .seguimientos
                    .seguimientos(&mut c, empresa, &[pedido])
                    .await?
                    .into_iter()
                    .filter(|g| g.proceso == proceso)
                    .collect();
                (
                    EstadoDeSeguimiento::de(&gestiones, desde, momento.hoy).aviso,
                    false,
                )
            }
        };
        let monto = self
            .repositorio
            .anticipos(&mut c, empresa, pedido)
            .await?
            .into_iter()
            .find(|a| a.anulado.is_none())
            .map_or(ajustes.monto_anticipo, |a| a.datos.monto);
        let plantillas = self.otros.plantillas(&mut c, empresa, consulta.proceso).await?;
        // El del cliente reconocido; si no lo hay (un celular de otro país), el que trae el pedido con su prefijo.
        let numero = match el_pedido.cliente_id {
            Some(cliente) => self.otros.celular(&mut c, empresa, cliente).await?,
            None => None,
        }
        .or_else(|| numero_con_prefijo(&el_pedido.telefono));
        let transportadora = match el_pedido.transportadora_id {
            Some(id) => self.otros.transportadora(&mut c, id).await?,
            None => None,
        };
        // En oficina: las de la ciudad del pedido y la elegida (si no, la primera; si no hay, la dirección del pedido
        // si ya dice que reclama en oficina).
        let (oficinas, elegida, oficina) = if consulta.proceso == Some(Proceso::Oficina) {
            let oficinas = self.otros.oficinas(&mut c, empresa, &el_pedido).await?;
            let elegida = match consulta.oficina {
                Some(id) => Some(oficinas.iter().find(|o| o.id == id).ok_or_else(|| {
                    ErrorGestion::de_campo("oficina", "Elige una de las oficinas de la ciudad del pedido.")
                })?),
                None => oficinas.first(),
            };
            let direccion = elegida.map(|o| o.direccion.clone()).or_else(|| {
                normalizar(&el_pedido.direccion)
                    .contains("oficina")
                    .then(|| el_pedido.direccion.clone())
            });
            let elegida = elegida.map(|o| o.id);
            (oficinas, elegida, direccion)
        } else {
            (Vec::new(), None, None)
        };
        let quien_envia = self
            .equipo
            .nombres(&mut c, empresa, &[actor.usuario])
            .await?
            .remove(&actor.usuario)
            .unwrap_or_default();
        let nombre_empresa = self.equipo.nombre_de_la_empresa(&mut c, empresa).await?;
        // NOT-11 · Los precios por cantidad de hoy de sus productos, solo si alguna de sus plantillas los lleva.
        let productos = el_pedido.productos_del_catalogo();
        let con_precios = para_el_pedido(&plantillas, &productos)
            .iter()
            .any(|p| lleva_precios(&p.mensaje));
        let precios = if con_precios && !productos.is_empty() {
            let de_hoy: HashMap<i64, Vec<(u32, i64)>> = self
                .otros
                .productos(&mut c, empresa, &productos, momento.hoy)
                .await?
                .into_iter()
                .map(|p| (p.id, p.precios))
                .collect();
            precios_del_pedido(&el_pedido, &de_hoy)
        } else {
            Vec::new()
        };
        self.transacciones.confirmar(c).await?;

        let del_mensaje = ContextoDelMensaje {
            anticipo: monto,
            hoy: momento.hoy,
            quien_envia,
            empresa: nombre_empresa,
            transportadora,
            oficina,
            precios,
        };
        let valores = variables(&el_pedido, &del_mensaje);
        let mensajes = para_el_pedido(&plantillas, &productos)
            .into_iter()
            .map(|p| Mensaje {
                plantilla: p.id,
                nombre: p.nombre.clone(),
                texto: notificaciones::api::rellenar(
                    &p.mensaje,
                    &variables_de(p, &el_pedido, &del_mensaje, &valores),
                ),
                datos: p.datos.clone(),
                de_producto: p.de_producto(),
            })
            .collect();
        let contexto = contexto_de(consulta.proceso);
        let datos = notificaciones::api::de_datos()
            .filter(|v| v.va_en(contexto))
            .map(|v| {
                let etiqueta = v.etiqueta.unwrap_or(v.clave);
                let valor = valores
                    .iter()
                    .find(|(clave, _)| *clave == v.clave)
                    .map(|(_, valor)| valor.trim().to_owned())
                    .unwrap_or_default();
                let linea = if valor.is_empty() {
                    String::new()
                } else {
                    notificaciones::api::linea_de_dato(etiqueta, &valor)
                };
                DatoDelPedido {
                    clave: v.clave,
                    etiqueta,
                    valor,
                    linea,
                }
            })
            .collect();
        let sugerida = if consulta.proceso == Some(Proceso::Novedad) {
            // Las de novedades no son de un aviso: se abre sola si es la única (o la única de su producto).
            unica(&plantillas, &productos).map(|p| p.id)
        } else {
            let aviso = consulta.aviso.or((aviso_actual > 0).then_some(aviso_actual));
            aviso.and_then(|aviso| {
                sugerida(
                    &plantillas,
                    &productos,
                    aviso,
                    consulta.anticipo.unwrap_or(esperando_anticipo),
                )
                .map(|p| p.id)
            })
        };
        Ok(WhatsApp {
            numero,
            telefono: el_pedido.telefono.clone(),
            nombre_cliente: el_pedido.nombre_cliente.clone(),
            mensajes,
            sugerida,
            datos,
            oficinas,
            oficina: elegida,
        })
    }
}
