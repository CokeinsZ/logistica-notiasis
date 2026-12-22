//! Casos de uso con dobles en memoria (`C = ()`): una empresa con sus pedidos, gestiones, atribuciones, notas,
//! etiquetas, motivos y anticipos. Las reglas finas están en `dominio`; aquí, permisos, flujos y efectos (eventos,
//! auditoría, atribución).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::civil::{Date, date, time};
use jiff::{Timestamp, ToSpan};
use notificaciones::api::{NotificacionesEnMemoria, TipoAviso};
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, RelojFijo, SinTransaccion};

use super::atribucion::atribuir_salidas;
use super::avisos::avisar;
use super::ficha::{ConsultaWhatsApp, WhatsApp};
use super::gestiones::GestionEscrita;
use super::mi_dia::{ConsultaMiDia, Ver};
use super::puertos::{
    Ajustes, Anticipo, Atribucion, CambioDeEstado, Comprobante, Comprobantes, Equipo, Etiqueta, Motivo, Nota,
    NotasDelPedido, NuevaGestion, NuevaNota, NuevoSeguimiento, OficinaSugerida, OtrosModulos,
    ProductoDelPedido, RepositorioAsignacion, RepositorioGestion, RepositorioSeguimiento, ResultadoDelDia,
    Salida,
};
use super::reparto::CarteraEscrita;
use super::{CasosDeUso, ErrorGestion};
use crate::dominio::alertas::{Alertas, Historial, MarcaDelCliente, PedidoDelCliente, ReglasDeAlertas};
use crate::dominio::anticipo::{DatosAnticipo, MedioDePago};
use crate::dominio::asignacion::{Asignacion, Cartera, Carteras, Cuenta, Origen};
use crate::dominio::motivo::DatosMotivo;
use crate::dominio::nota::{DatosEtiqueta, DatosNota};
use crate::dominio::pedido::pruebas::pedido;
use crate::dominio::recomendada::{RecomendacionDeLaCiudad, Recomendada, TransportadoraRecomendada};
use crate::dominio::seguimiento::{GestionDeSeguimiento, Proceso};
use crate::dominio::whatsapp::{Plantilla, Transportadora};
use crate::dominio::{EstadoDeGestion, Gestion, Pedido, Resultado};

const HOY: Date = date(2026, 12, 4);
const EMPRESA: IdEmpresa = IdEmpresa::nuevo(1);
const DALIA: IdUsuario = IdUsuario::nuevo(7);
const EVA: IdUsuario = IdUsuario::nuevo(8);
const ADMIN: IdUsuario = IdUsuario::nuevo(1);
const IP: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// Las 10:00 en Bogotá.
fn ahora() -> Timestamp {
    "2026-12-04T15:00:00Z".parse().unwrap()
}

fn hace(horas: i64) -> Timestamp {
    ahora().checked_sub(horas.hours()).unwrap()
}

#[derive(Debug)]
struct Datos {
    ajustes: Ajustes,
    pedidos: Vec<Pedido>,
    salidas: Vec<Salida>,
    /// Con la marca de anulada.
    gestiones: Vec<(Gestion, bool)>,
    atribuciones: Vec<Atribucion>,
    notas: Vec<(Nota, bool)>,
    etiquetas: Vec<(i64, DatosEtiqueta, i32)>,
    nota_etiquetas: Vec<(i64, i64)>,
    motivos: Vec<(i64, DatosMotivo, i32)>,
    anticipos: Vec<Anticipo>,
    plantillas: Vec<Plantilla>,
    /// Las de novedades y oficina.
    plantillas_de: HashMap<Proceso, Vec<Plantilla>>,
    /// GES-18 y GES-19 · Con la marca de anulada.
    seguimientos: Vec<(GestionDeSeguimiento, bool)>,
    /// ENV-08 · Las de la ciudad de cualquier pedido.
    oficinas: Vec<OficinaSugerida>,
    /// ENV-12 · La de la ciudad de cualquier pedido.
    recomendacion: Option<RecomendacionDeLaCiudad>,
    precios: HashMap<(i64, u32), i64>,
    /// Los del catálogo, con sus precios de hoy (NOT-11).
    productos: Vec<ProductoDelPedido>,
    cuentas: Vec<Cuenta>,
    carteras: HashMap<IdUsuario, Cartera>,
    asignaciones: Vec<Asignacion>,
    /// Las marcas vigentes de cada cliente (`clientes`).
    marcas: HashMap<i64, Vec<MarcaDelCliente>>,
}

#[derive(Debug, Clone)]
struct Doble(Arc<Mutex<Datos>>);

impl Doble {
    fn nuevo() -> Self {
        Self(Arc::new(Mutex::new(Datos {
            ajustes: Ajustes {
                zona: nucleo::ZONA_HORARIA.clone(),
                horario_dia_inicio: time(8, 0, 0, 0),
                monto_anticipo: 20_000,
                minutos_espera_reflejo: 30,
                alerta_precio: true,
                alertas: ReglasDeAlertas::default(),
            },
            pedidos: Vec::new(),
            salidas: Vec::new(),
            gestiones: Vec::new(),
            atribuciones: Vec::new(),
            notas: Vec::new(),
            etiquetas: Vec::new(),
            nota_etiquetas: Vec::new(),
            motivos: Vec::new(),
            anticipos: Vec::new(),
            plantillas: Vec::new(),
            plantillas_de: HashMap::new(),
            seguimientos: Vec::new(),
            oficinas: Vec::new(),
            recomendacion: None,
            precios: HashMap::new(),
            productos: Vec::new(),
            cuentas: vec![
                Cuenta {
                    id: 1,
                    nombre: "Tienda Colombia".into(),
                    pais: "CO".into(),
                },
                Cuenta {
                    id: 2,
                    nombre: "Tienda Guatemala".into(),
                    pais: "GT".into(),
                },
            ],
            carteras: HashMap::new(),
            asignaciones: Vec::new(),
            marcas: HashMap::new(),
        })))
    }

    fn datos(&self) -> MutexGuard<'_, Datos> {
        self.0.lock().unwrap()
    }

    fn con_pedido(&self, p: Pedido) {
        self.datos().pedidos.push(p);
    }

    /// Un pedido de la cuenta `fuente` (1: Colombia; 2: Guatemala).
    fn con_pedido_de(&self, id: i64, fuente: i64) {
        let mut p = pedido(id, HOY);
        p.fuente = fuente;
        self.con_pedido(p);
    }

    fn con_cartera(&self, persona: IdUsuario, paises: &[&str], cuentas: &[i64]) {
        self.datos().carteras.insert(
            persona,
            Cartera {
                paises: paises.iter().map(|p| (*p).to_owned()).collect(),
                cuentas: cuentas.iter().copied().collect(),
            },
        );
    }

    fn asignacion(&self, pedido: i64) -> Option<Asignacion> {
        self.datos()
            .asignaciones
            .iter()
            .find(|a| a.pedido == pedido)
            .cloned()
    }

    /// Una gestión ya registrada (por `usuario`, hace `horas`).
    fn con_gestion(&self, pedido: i64, resultado: Resultado, usuario: IdUsuario, horas: i64) -> i64 {
        let mut d = self.datos();
        let id = i64::try_from(d.gestiones.len()).unwrap() + 1;
        let en = hace(horas);
        let local = nucleo::ZONA_HORARIA.to_datetime(en);
        d.gestiones.push((
            Gestion {
                id,
                pedido,
                resultado,
                usuario,
                registrada_en: en,
                fecha: local.date(),
                hora: local.time(),
                programada_para: None,
                esperando_anticipo: false,
                nota: None,
                motivo: None,
            },
            false,
        ));
        id
    }

    /// Dropi saca el pedido de pendiente hace `horas` (como la sincronización: cambia el pedido y registra la
    /// salida). Devuelve la salida para atribuirla.
    fn sale_de_pendiente(&self, pedido: i64, grupo: &str, horas: i64) -> Salida {
        let mut d = self.datos();
        let historial = 100 + i64::try_from(d.salidas.len()).unwrap();
        let salida = Salida {
            historial,
            pedido,
            grupo: grupo.into(),
            ocurrido_en: hace(horas),
        };
        d.salidas.push(salida.clone());
        if let Some(p) = d.pedidos.iter_mut().find(|p| p.id == pedido) {
            grupo.clone_into(&mut p.grupo);
        }
        salida
    }

    fn atribucion(&self, historial: i64) -> Option<Atribucion> {
        self.datos()
            .atribuciones
            .iter()
            .find(|a| a.historial == historial)
            .cloned()
    }
}

fn vigentes(d: &Datos, pedido: i64) -> Vec<Gestion> {
    let mut lista: Vec<Gestion> = d
        .gestiones
        .iter()
        .filter(|(g, anulada)| !anulada && g.pedido == pedido)
        .map(|(g, _)| g.clone())
        .collect();
    lista.sort_by_key(|g| (g.registrada_en, g.id));
    lista
}

fn ultima_vigente(d: &Datos, pedido: i64) -> Option<Gestion> {
    vigentes(d, pedido).pop()
}

fn nota_completa(d: &Datos, n: &Nota) -> Nota {
    let mut n = n.clone();
    n.etiquetas = d
        .nota_etiquetas
        .iter()
        .filter(|(nota, _)| *nota == n.id)
        .filter_map(|(_, e)| d.etiquetas.iter().find(|(id, _, _)| id == e))
        .map(|(id, datos, _)| (*id, datos.nombre.clone()))
        .collect();
    n
}

fn motivo_de(d: &Datos, id: i64) -> Option<Motivo> {
    d.motivos
        .iter()
        .find(|(m, _, _)| *m == id)
        .map(|(id, datos, version)| Motivo {
            id: *id,
            datos: datos.clone(),
            version: *version,
            gestiones: u32::try_from(
                d.gestiones
                    .iter()
                    .filter(|(g, _)| g.motivo.as_ref().is_some_and(|(m, _)| m == id))
                    .count(),
            )
            .unwrap(),
        })
}

fn etiqueta_de(d: &Datos, id: i64) -> Option<Etiqueta> {
    d.etiquetas
        .iter()
        .find(|(e, _, _)| *e == id)
        .map(|(id, datos, version)| Etiqueta {
            id: *id,
            datos: datos.clone(),
            version: *version,
            notas: u32::try_from(d.nota_etiquetas.iter().filter(|(_, e)| e == id).count()).unwrap(),
        })
}

#[async_trait]
impl RepositorioGestion<()> for Doble {
    async fn gestiones(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<Gestion>, ErrorPersistencia> {
        let d = self.datos();
        let mut lista: Vec<Gestion> = pedidos.iter().flat_map(|p| vigentes(&d, *p)).collect();
        lista.sort_by_key(|g| (g.registrada_en, g.id));
        Ok(lista)
    }

    async fn registrar(
        &self,
        _: &mut (),
        _: IdEmpresa,
        n: &NuevaGestion,
    ) -> Result<Gestion, ErrorPersistencia> {
        let mut d = self.datos();
        let motivo = match n.datos.motivo {
            None => None,
            // Como la llave `gestion_motivo_fk`: el motivo tiene que existir.
            Some(id) => Some(
                d.motivos
                    .iter()
                    .find(|(m, _, _)| *m == id)
                    .map(|(m, datos, _)| (*m, datos.nombre.clone()))
                    .ok_or_else(|| ErrorPersistencia::Restriccion {
                        restriccion: "gestion_motivo_fk".into(),
                    })?,
            ),
        };
        let g = Gestion {
            id: i64::try_from(d.gestiones.len()).unwrap() + 1,
            pedido: n.pedido,
            resultado: n.datos.resultado,
            usuario: n.usuario,
            registrada_en: n.registrada_en,
            fecha: n.fecha,
            hora: n.hora,
            programada_para: n.datos.programada_para,
            esperando_anticipo: n.datos.esperando_anticipo,
            nota: n.datos.nota.clone(),
            motivo,
        };
        d.gestiones.push((g.clone(), false));
        Ok(g)
    }

    async fn gestion(&self, _: &mut (), _: IdEmpresa, id: i64) -> Result<Option<Gestion>, ErrorPersistencia> {
        Ok(self
            .datos()
            .gestiones
            .iter()
            .find(|(g, anulada)| g.id == id && !anulada)
            .map(|(g, _)| g.clone()))
    }

    async fn anular(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
        _: IdUsuario,
        _: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let mut d = self.datos();
        if let Some((_, anulada)) = d
            .seguimientos
            .iter_mut()
            .find(|(g, anulada)| g.id == id && !*anulada)
        {
            *anulada = true;
            return Ok(true);
        }
        let Some((_, anulada)) = d
            .gestiones
            .iter_mut()
            .find(|(g, anulada)| g.id == id && !*anulada)
        else {
            return Ok(false);
        };
        *anulada = true;
        Ok(true)
    }

    async fn marcados(&self, _: &mut (), _: IdEmpresa) -> Result<Vec<i64>, ErrorPersistencia> {
        let d = self.datos();
        let mut pedidos: Vec<i64> = d.gestiones.iter().map(|(g, _)| g.pedido).collect();
        pedidos.sort_unstable();
        pedidos.dedup();
        Ok(pedidos
            .into_iter()
            .filter(|p| ultima_vigente(&d, *p).is_some_and(|g| g.resultado.es_marca()))
            .collect())
    }

    async fn programados_para(
        &self,
        _: &mut (),
        _: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<(i64, IdUsuario)>, ErrorPersistencia> {
        let d = self.datos();
        let mut pedidos: Vec<i64> = d.gestiones.iter().map(|(g, _)| g.pedido).collect();
        pedidos.sort_unstable();
        pedidos.dedup();
        Ok(pedidos
            .into_iter()
            .filter_map(|p| ultima_vigente(&d, p))
            .filter(|g| g.resultado == Resultado::Programado && g.programada_para == Some(fecha))
            .map(|g| (g.pedido, g.usuario))
            .collect())
    }

    async fn resultados(
        &self,
        _: &mut (),
        _: IdEmpresa,
        fecha: Date,
        usuario: Option<IdUsuario>,
    ) -> Result<Vec<(i64, ResultadoDelDia)>, ErrorPersistencia> {
        let d = self.datos();
        let mut mejor: BTreeMap<i64, u8> = BTreeMap::new();
        for (g, anulada) in &d.gestiones {
            if *anulada || g.fecha != fecha || usuario.is_some_and(|u| u != g.usuario) {
                continue;
            }
            let valor = match g.resultado {
                Resultado::Confirmado => 3,
                Resultado::Cancelado => 2,
                _ => 1,
            };
            let actual = mejor.entry(g.pedido).or_default();
            *actual = (*actual).max(valor);
        }
        Ok(mejor
            .into_iter()
            .map(|(pedido, valor)| {
                let resultado = match valor {
                    3 => ResultadoDelDia::Confirmado,
                    2 => ResultadoDelDia::Cancelado,
                    _ => ResultadoDelDia::Gestionado,
                };
                (pedido, resultado)
            })
            .collect())
    }

    async fn marcados_el_dia(
        &self,
        _: &mut (),
        _: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<i64>, ErrorPersistencia> {
        let d = self.datos();
        let mut pedidos: Vec<i64> = d
            .gestiones
            .iter()
            .filter(|(g, anulada)| !anulada && g.fecha == fecha && g.resultado.es_marca())
            .map(|(g, _)| g.pedido)
            .collect();
        pedidos.sort_unstable();
        pedidos.dedup();
        Ok(pedidos)
    }

    async fn quienes_gestionaron(
        &self,
        _: &mut (),
        _: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<IdUsuario>, ErrorPersistencia> {
        let d = self.datos();
        let mut usuarios: Vec<IdUsuario> = d
            .gestiones
            .iter()
            .filter(|(g, anulada)| !anulada && g.fecha == fecha)
            .map(|(g, _)| g.usuario)
            .collect();
        usuarios.sort_unstable();
        usuarios.dedup();
        Ok(usuarios)
    }

    async fn atribuir(
        &self,
        _: &mut (),
        _: IdEmpresa,
        atribuciones: &[Atribucion],
    ) -> Result<(), ErrorPersistencia> {
        let mut d = self.datos();
        for a in atribuciones {
            if !d.atribuciones.iter().any(|x| x.historial == a.historial) {
                d.atribuciones.push(a.clone());
            }
        }
        Ok(())
    }

    async fn atribucion(
        &self,
        _: &mut (),
        _: IdEmpresa,
        historial: i64,
    ) -> Result<Option<Atribucion>, ErrorPersistencia> {
        Ok(self.atribucion(historial))
    }

    async fn atribuciones_de(
        &self,
        _: &mut (),
        _: IdEmpresa,
        gestion: i64,
    ) -> Result<Vec<Atribucion>, ErrorPersistencia> {
        Ok(self
            .datos()
            .atribuciones
            .iter()
            .filter(|a| a.marca.is_some_and(|(_, g)| g == gestion))
            .cloned()
            .collect())
    }

    async fn atribuciones_del_pedido(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<Atribucion>, ErrorPersistencia> {
        Ok(self
            .datos()
            .atribuciones
            .iter()
            .filter(|a| a.pedido == pedido)
            .cloned()
            .collect())
    }

    async fn reatribuir(
        &self,
        _: &mut (),
        _: IdEmpresa,
        historial: i64,
        marca: Option<(IdUsuario, i64)>,
        solo_sin_marcar: bool,
    ) -> Result<bool, ErrorPersistencia> {
        let mut d = self.datos();
        match d
            .atribuciones
            .iter_mut()
            .find(|a| a.historial == historial && (!solo_sin_marcar || a.marca.is_none()))
        {
            Some(a) => {
                a.marca = marca;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn notas(&self, _: &mut (), _: IdEmpresa, pedido: i64) -> Result<Vec<Nota>, ErrorPersistencia> {
        let d = self.datos();
        Ok(d.notas
            .iter()
            .filter(|(n, borrada)| !borrada && n.pedido == pedido)
            .map(|(n, _)| nota_completa(&d, n))
            .collect())
    }

    async fn notas_de(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<HashMap<i64, NotasDelPedido>, ErrorPersistencia> {
        let d = self.datos();
        let mut mapa: HashMap<i64, NotasDelPedido> = HashMap::new();
        for (n, borrada) in &d.notas {
            if *borrada || !pedidos.contains(&n.pedido) {
                continue;
            }
            let completa = nota_completa(&d, n);
            mapa.entry(n.pedido)
                .and_modify(|e| {
                    e.cuantas += 1;
                    e.ultima = completa.clone();
                })
                .or_insert(NotasDelPedido {
                    cuantas: 1,
                    ultima: completa,
                });
        }
        Ok(mapa)
    }

    async fn nota(&self, _: &mut (), _: IdEmpresa, id: i64) -> Result<Option<Nota>, ErrorPersistencia> {
        let d = self.datos();
        Ok(d.notas
            .iter()
            .find(|(n, borrada)| !borrada && n.id == id)
            .map(|(n, _)| nota_completa(&d, n)))
    }

    async fn agregar_nota(
        &self,
        _: &mut (),
        _: IdEmpresa,
        nueva: &NuevaNota,
    ) -> Result<Nota, ErrorPersistencia> {
        let mut d = self.datos();
        let id = i64::try_from(d.notas.len()).unwrap() + 1;
        let nota = Nota {
            id,
            pedido: nueva.pedido,
            usuario: nueva.usuario,
            texto: nueva.datos.texto.clone(),
            etiquetas: Vec::new(),
            estado_externo_id: nueva.estado_externo_id,
            creada_en: nueva.creada_en,
        };
        d.notas.push((nota.clone(), false));
        for e in &nueva.datos.etiquetas {
            d.nota_etiquetas.push((id, *e));
        }
        Ok(nota_completa(&d, &nota))
    }

    async fn borrar_nota(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
        _: IdUsuario,
        _: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let mut d = self.datos();
        let Some((_, borrada)) = d.notas.iter_mut().find(|(n, borrada)| n.id == id && !*borrada) else {
            return Ok(false);
        };
        *borrada = true;
        Ok(true)
    }

    async fn etiquetas(
        &self,
        _: &mut (),
        _: IdEmpresa,
        solo_activas: bool,
    ) -> Result<Vec<Etiqueta>, ErrorPersistencia> {
        let d = self.datos();
        Ok(d.etiquetas
            .iter()
            .filter(|(_, datos, _)| datos.activa || !solo_activas)
            .filter_map(|(id, _, _)| etiqueta_de(&d, *id))
            .collect())
    }

    async fn etiqueta(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
    ) -> Result<Option<Etiqueta>, ErrorPersistencia> {
        Ok(etiqueta_de(&self.datos(), id))
    }

    async fn crear_etiqueta(
        &self,
        _: &mut (),
        _: IdEmpresa,
        datos: &DatosEtiqueta,
    ) -> Result<Etiqueta, ErrorPersistencia> {
        let mut d = self.datos();
        if d.etiquetas.iter().any(|(_, e, _)| e.nombre == datos.nombre) {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "etiqueta_nombre_uk".into(),
            });
        }
        let id = i64::try_from(d.etiquetas.len()).unwrap() + 1;
        d.etiquetas.push((id, datos.clone(), 1));
        Ok(etiqueta_de(&d, id).unwrap())
    }

    async fn editar_etiqueta(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosEtiqueta,
    ) -> Result<Option<Etiqueta>, ErrorPersistencia> {
        let mut d = self.datos();
        let Some((_, actuales, v)) = d.etiquetas.iter_mut().find(|(e, _, v)| *e == id && *v == version)
        else {
            return Ok(None);
        };
        *actuales = datos.clone();
        *v += 1;
        Ok(etiqueta_de(&d, id))
    }

    async fn borrar_etiqueta(&self, _: &mut (), _: IdEmpresa, id: i64) -> Result<bool, ErrorPersistencia> {
        let mut d = self.datos();
        let antes = d.etiquetas.len();
        d.etiquetas.retain(|(e, _, _)| *e != id);
        Ok(d.etiquetas.len() < antes)
    }

    async fn motivos(
        &self,
        _: &mut (),
        _: IdEmpresa,
        solo_activos: bool,
    ) -> Result<Vec<Motivo>, ErrorPersistencia> {
        let d = self.datos();
        let mut lista: Vec<Motivo> = d
            .motivos
            .iter()
            .filter(|(_, datos, _)| datos.activo || !solo_activos)
            .filter_map(|(id, _, _)| motivo_de(&d, *id))
            .collect();
        lista.sort_by(|a, b| (a.datos.orden, &a.datos.nombre).cmp(&(b.datos.orden, &b.datos.nombre)));
        Ok(lista)
    }

    async fn motivo(&self, _: &mut (), _: IdEmpresa, id: i64) -> Result<Option<Motivo>, ErrorPersistencia> {
        Ok(motivo_de(&self.datos(), id))
    }

    async fn motivos_activos(&self, _: &mut (), _: IdEmpresa) -> Result<Vec<i64>, ErrorPersistencia> {
        Ok(self
            .datos()
            .motivos
            .iter()
            .filter(|(_, datos, _)| datos.activo)
            .map(|(id, _, _)| *id)
            .collect())
    }

    async fn crear_motivo(
        &self,
        _: &mut (),
        _: IdEmpresa,
        datos: &DatosMotivo,
    ) -> Result<Motivo, ErrorPersistencia> {
        let mut d = self.datos();
        if d.motivos.iter().any(|(_, m, _)| m.nombre == datos.nombre) {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "motivo_nombre_uk".into(),
            });
        }
        let id = d.motivos.iter().map(|(id, _, _)| *id).max().unwrap_or(0) + 1;
        d.motivos.push((id, datos.clone(), 1));
        Ok(motivo_de(&d, id).unwrap())
    }

    async fn editar_motivo(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosMotivo,
    ) -> Result<Option<Motivo>, ErrorPersistencia> {
        let mut d = self.datos();
        if d.motivos
            .iter()
            .any(|(m, otro, _)| *m != id && otro.nombre == datos.nombre)
        {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "motivo_nombre_uk".into(),
            });
        }
        let Some((_, actuales, v)) = d.motivos.iter_mut().find(|(m, _, v)| *m == id && *v == version) else {
            return Ok(None);
        };
        *actuales = datos.clone();
        *v += 1;
        Ok(motivo_de(&d, id))
    }

    async fn borrar_motivo(&self, _: &mut (), _: IdEmpresa, id: i64) -> Result<bool, ErrorPersistencia> {
        let mut d = self.datos();
        let antes = d.motivos.len();
        d.motivos.retain(|(m, _, _)| *m != id);
        Ok(d.motivos.len() < antes)
    }

    async fn anticipos(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<Anticipo>, ErrorPersistencia> {
        Ok(self
            .datos()
            .anticipos
            .iter()
            .filter(|a| a.pedido == pedido)
            .cloned()
            .collect())
    }

    async fn anticipo(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
    ) -> Result<Option<Anticipo>, ErrorPersistencia> {
        Ok(self.datos().anticipos.iter().find(|a| a.id == id).cloned())
    }

    async fn registrar_anticipo(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedido: i64,
        datos: &DatosAnticipo,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Anticipo, ErrorPersistencia> {
        let mut d = self.datos();
        let a = Anticipo {
            id: i64::try_from(d.anticipos.len()).unwrap() + 1,
            pedido,
            datos: datos.clone(),
            registrado_por: por,
            registrado_en: ahora,
            anulado: None,
        };
        d.anticipos.push(a.clone());
        Ok(a)
    }

    async fn anular_anticipo(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let mut d = self.datos();
        let Some(a) = d.anticipos.iter_mut().find(|a| a.id == id && a.anulado.is_none()) else {
            return Ok(false);
        };
        a.anulado = Some((por, ahora));
        Ok(true)
    }
}

#[async_trait]
impl OtrosModulos<()> for Doble {
    async fn ajustes(&self, _: &mut (), _: IdEmpresa) -> Result<Ajustes, ErrorPersistencia> {
        Ok(self.datos().ajustes.clone())
    }

    async fn pendientes(&self, _: &mut (), _: IdEmpresa) -> Result<Vec<Pedido>, ErrorPersistencia> {
        Ok(self
            .datos()
            .pedidos
            .iter()
            .filter(|p| p.pendiente())
            .cloned()
            .collect())
    }

    async fn pedidos(&self, _: &mut (), _: IdEmpresa, ids: &[i64]) -> Result<Vec<Pedido>, ErrorPersistencia> {
        Ok(self
            .datos()
            .pedidos
            .iter()
            .filter(|p| ids.contains(&p.id))
            .cloned()
            .collect())
    }

    async fn pedido_para_gestionar(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
    ) -> Result<Option<Pedido>, ErrorPersistencia> {
        Ok(self.datos().pedidos.iter().find(|p| p.id == id).cloned())
    }

    async fn historial(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<CambioDeEstado>, ErrorPersistencia> {
        Ok(self
            .datos()
            .salidas
            .iter()
            .filter(|s| s.pedido == pedido)
            .map(|s| CambioDeEstado {
                historial: s.historial,
                estado_externo_id: 2,
                estado: s.grupo.to_uppercase(),
                grupo: s.grupo.clone(),
                grupo_anterior: Some("pendiente_confirmacion".into()),
                ocurrido_en: s.ocurrido_en,
            })
            .collect())
    }

    async fn ultima_salida(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedido: i64,
    ) -> Result<Option<Salida>, ErrorPersistencia> {
        Ok(self
            .datos()
            .salidas
            .iter()
            .rev()
            .find(|s| s.pedido == pedido)
            .cloned())
    }

    async fn precios(
        &self,
        _: &mut (),
        _: IdEmpresa,
        consultas: &[(i64, u32, Date)],
    ) -> Result<Vec<Option<i64>>, ErrorPersistencia> {
        let d = self.datos();
        Ok(consultas
            .iter()
            .map(|(producto, cantidad, _)| d.precios.get(&(*producto, *cantidad)).copied())
            .collect())
    }

    async fn productos(
        &self,
        _: &mut (),
        _: IdEmpresa,
        ids: &[i64],
        _: Date,
    ) -> Result<Vec<ProductoDelPedido>, ErrorPersistencia> {
        Ok(self
            .datos()
            .productos
            .iter()
            .filter(|p| ids.contains(&p.id))
            .cloned()
            .collect())
    }

    async fn celular(&self, _: &mut (), _: IdEmpresa, _: i64) -> Result<Option<String>, ErrorPersistencia> {
        Ok(Some("573001112233".into()))
    }

    async fn plantillas(
        &self,
        _: &mut (),
        _: IdEmpresa,
        proceso: Option<Proceso>,
    ) -> Result<Vec<Plantilla>, ErrorPersistencia> {
        let d = self.datos();
        Ok(match proceso {
            None => d.plantillas.clone(),
            Some(p) => d.plantillas_de.get(&p).cloned().unwrap_or_default(),
        })
    }

    /// Desde la última salida a su grupo (ver `salidas`) o desde que se creó.
    async fn en_seguimiento(
        &self,
        _: &mut (),
        _: IdEmpresa,
    ) -> Result<Vec<(Pedido, Timestamp)>, ErrorPersistencia> {
        let d = self.datos();
        let mut lista: Vec<(Pedido, Timestamp)> = d
            .pedidos
            .iter()
            .filter(|p| !p.retirado && Proceso::del_grupo(&p.grupo).is_some())
            .map(|p| {
                let desde = d
                    .salidas
                    .iter()
                    .filter(|s| s.pedido == p.id && s.grupo == p.grupo)
                    .map(|s| s.ocurrido_en)
                    .max()
                    .unwrap_or(p.creado_en);
                (p.clone(), desde)
            })
            .collect();
        lista.sort_by_key(|(p, desde)| (*desde, p.id));
        Ok(lista)
    }

    async fn oficinas(
        &self,
        _: &mut (),
        _: IdEmpresa,
        _: &Pedido,
    ) -> Result<Vec<OficinaSugerida>, ErrorPersistencia> {
        Ok(self.datos().oficinas.clone())
    }

    async fn recomendacion(
        &self,
        _: &mut (),
        _: IdEmpresa,
        _: &Pedido,
    ) -> Result<Option<RecomendacionDeLaCiudad>, ErrorPersistencia> {
        Ok(self.datos().recomendacion.clone())
    }

    /// La 1 es Coordinadora, con su página de rastreo.
    async fn transportadora(&self, _: &mut (), id: i16) -> Result<Option<Transportadora>, ErrorPersistencia> {
        Ok((id == 1).then(|| Transportadora {
            nombre: "Coordinadora".into(),
            url_rastreo: Some("https://rastreo.ejemplo.co/?guia={guia}".into()),
        }))
    }

    async fn cuentas(&self, _: &mut (), _: IdEmpresa) -> Result<Vec<Cuenta>, ErrorPersistencia> {
        Ok(self.datos().cuentas.clone())
    }

    async fn de_la_cuenta(
        &self,
        _: &mut (),
        _: IdEmpresa,
        cuenta: i64,
        ids: &[i64],
    ) -> Result<Vec<i64>, ErrorPersistencia> {
        let mut de_la_cuenta: Vec<i64> = self
            .datos()
            .pedidos
            .iter()
            .filter(|p| p.fuente == cuenta && ids.contains(&p.id))
            .map(|p| p.id)
            .collect();
        de_la_cuenta.sort_unstable();
        de_la_cuenta.dedup();
        Ok(de_la_cuenta)
    }

    async fn pedidos_de_clientes(
        &self,
        _: &mut (),
        _: IdEmpresa,
        clientes: &[i64],
    ) -> Result<Vec<PedidoDelCliente>, ErrorPersistencia> {
        let mut lista: Vec<&Pedido> = Vec::new();
        let datos = self.datos();
        for p in &datos.pedidos {
            if !p.retirado && p.cliente_id.is_some_and(|c| clientes.contains(&c)) {
                lista.push(p);
            }
        }
        lista.sort_by_key(|p| (p.cliente_id, std::cmp::Reverse((p.creado_en, p.id))));
        Ok(lista
            .into_iter()
            .map(|p| PedidoDelCliente {
                cliente: p.cliente_id.unwrap_or_default(),
                id: p.id,
                id_externo: p.id_externo,
                grupo: p.grupo.clone(),
            })
            .collect())
    }

    async fn marcas_de_clientes(
        &self,
        _: &mut (),
        _: IdEmpresa,
        clientes: &[i64],
    ) -> Result<HashMap<i64, Vec<MarcaDelCliente>>, ErrorPersistencia> {
        Ok(self
            .datos()
            .marcas
            .iter()
            .filter(|(c, _)| clientes.contains(c))
            .map(|(c, m)| (*c, m.clone()))
            .collect())
    }
}

/// Como `gestion.asignacion`: una por pedido; una toma vigente de otra persona no se pisa.
#[async_trait]
impl RepositorioAsignacion<()> for Doble {
    async fn carteras(&self, _: &mut (), _: IdEmpresa) -> Result<Carteras, ErrorPersistencia> {
        Ok(Carteras::nuevas(self.datos().carteras.clone()))
    }

    async fn guardar_cartera(
        &self,
        _: &mut (),
        _: IdEmpresa,
        persona: IdUsuario,
        cartera: &Cartera,
    ) -> Result<(), ErrorPersistencia> {
        self.datos().carteras.insert(persona, cartera.clone());
        Ok(())
    }

    async fn asignaciones(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<Asignacion>, ErrorPersistencia> {
        Ok(self
            .datos()
            .asignaciones
            .iter()
            .filter(|a| pedidos.contains(&a.pedido))
            .cloned()
            .collect())
    }

    async fn tomar(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
        ahora: Timestamp,
        vence_en: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let nueva = Asignacion {
            pedido,
            usuario: persona,
            origen: Origen::Toma,
            asignada_en: ahora,
            vence_en: Some(vence_en),
        };
        let mut d = self.datos();
        let Some(actual) = d.asignaciones.iter_mut().find(|a| a.pedido == pedido) else {
            d.asignaciones.push(nueva);
            return Ok(true);
        };
        if actual.origen == Origen::Toma
            && (actual.vence_en.is_some_and(|v| v <= ahora) || actual.usuario == persona)
        {
            *actual = nueva;
            return Ok(true);
        }
        Ok(false)
    }

    async fn soltar(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let mut d = self.datos();
        let antes = d.asignaciones.len();
        d.asignaciones
            .retain(|a| !(a.pedido == pedido && a.usuario == persona && a.origen == Origen::Toma));
        Ok(d.asignaciones.len() < antes)
    }

    async fn asignar(
        &self,
        _: &mut (),
        _: IdEmpresa,
        asignaciones: &[(i64, IdUsuario)],
        origen: Origen,
        _: IdUsuario,
        ahora: Timestamp,
    ) -> Result<u64, ErrorPersistencia> {
        let mut d = self.datos();
        let mut cuantas = 0;
        for (pedido, persona) in asignaciones {
            let nueva = Asignacion {
                pedido: *pedido,
                usuario: *persona,
                origen,
                asignada_en: ahora,
                vence_en: None,
            };
            match d.asignaciones.iter().position(|a| a.pedido == *pedido) {
                None => d.asignaciones.push(nueva),
                Some(i) => {
                    let actual = &d.asignaciones[i];
                    if origen != Origen::Manual && actual.origen == Origen::Toma && actual.vigente(ahora) {
                        continue;
                    }
                    d.asignaciones[i] = nueva;
                }
            }
            cuantas += 1;
        }
        Ok(cuantas)
    }

    async fn quitar_de(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let mut d = self.datos();
        let antes = d.asignaciones.len();
        d.asignaciones
            .retain(|a| !(a.pedido == pedido && a.usuario == persona && a.origen != Origen::Toma));
        Ok(d.asignaciones.len() < antes)
    }

    async fn quitar(&self, _: &mut (), _: IdEmpresa, pedidos: &[i64]) -> Result<u64, ErrorPersistencia> {
        let mut d = self.datos();
        let antes = d.asignaciones.len();
        d.asignaciones.retain(|a| !pedidos.contains(&a.pedido));
        Ok(u64::try_from(antes - d.asignaciones.len()).unwrap())
    }

    async fn quitar_reparto(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedidos: Option<&[i64]>,
    ) -> Result<u64, ErrorPersistencia> {
        let mut d = self.datos();
        let antes = d.asignaciones.len();
        d.asignaciones
            .retain(|a| a.origen != Origen::Reparto || pedidos.is_some_and(|p| !p.contains(&a.pedido)));
        Ok(u64::try_from(antes - d.asignaciones.len()).unwrap())
    }
}

#[async_trait]
impl RepositorioSeguimiento<()> for Doble {
    async fn seguimientos(
        &self,
        _: &mut (),
        _: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<GestionDeSeguimiento>, ErrorPersistencia> {
        Ok(self
            .datos()
            .seguimientos
            .iter()
            .filter(|(g, anulada)| !*anulada && pedidos.contains(&g.pedido))
            .map(|(g, _)| g.clone())
            .collect())
    }

    async fn registrar(
        &self,
        _: &mut (),
        _: IdEmpresa,
        nuevo: &NuevoSeguimiento,
    ) -> Result<GestionDeSeguimiento, ErrorPersistencia> {
        let mut d = self.datos();
        // Los ids no chocan con los de las gestiones de confirmación.
        let id = 1_000 + i64::try_from(d.seguimientos.len()).unwrap();
        let g = GestionDeSeguimiento {
            id,
            pedido: nuevo.pedido,
            proceso: nuevo.datos.proceso,
            resultado: nuevo.datos.resultado,
            usuario: nuevo.usuario,
            registrada_en: nuevo.registrada_en,
            fecha: nuevo.fecha,
            hora: nuevo.hora,
            programada_para: nuevo.datos.programada_para,
            nota: nuevo.datos.nota.clone(),
        };
        d.seguimientos.push((g.clone(), false));
        Ok(g)
    }

    async fn seguimiento(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
    ) -> Result<Option<GestionDeSeguimiento>, ErrorPersistencia> {
        Ok(self
            .datos()
            .seguimientos
            .iter()
            .find(|(g, anulada)| g.id == id && !*anulada)
            .map(|(g, _)| g.clone()))
    }
}

#[async_trait]
impl Equipo<()> for Doble {
    async fn nombres(
        &self,
        _: &mut (),
        _: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia> {
        let todos = HashMap::from([(DALIA, "Dalia"), (EVA, "Eva"), (ADMIN, "Ana")]);
        Ok(usuarios
            .iter()
            .filter_map(|u| todos.get(u).map(|n| (*u, (*n).to_owned())))
            .collect())
    }

    async fn quienes_gestionan(
        &self,
        _: &mut (),
        _: IdEmpresa,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia> {
        Ok(vec![(DALIA, "Dalia".into()), (EVA, "Eva".into())])
    }

    async fn nombre_de_la_empresa(&self, _: &mut (), _: IdEmpresa) -> Result<String, ErrorPersistencia> {
        Ok("Tienda de Ana".into())
    }
}

#[async_trait]
impl Comprobantes<()> for Doble {
    async fn ver(
        &self,
        _: &mut (),
        _: IdEmpresa,
        archivo: i64,
        _: Timestamp,
    ) -> Result<Option<Comprobante>, ErrorPersistencia> {
        Ok(Some(Comprobante {
            tipo: "image/jpeg".into(),
            nombre: Some("recibo.jpg".into()),
            url: format!("/api/v1/archivos/1/{archivo}?firma"),
        }))
    }
}

struct Entorno {
    doble: Doble,
    casos: CasosDeUso<()>,
    auditoria: Arc<AuditoriaEnMemoria>,
    notificaciones: Arc<NotificacionesEnMemoria>,
}

fn entorno() -> Entorno {
    let doble = Doble::nuevo();
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let notificaciones = Arc::new(NotificacionesEnMemoria::default());
    Entorno {
        casos: CasosDeUso {
            transacciones: Arc::new(SinTransaccion),
            repositorio: Arc::new(doble.clone()),
            asignaciones: Arc::new(doble.clone()),
            seguimientos: Arc::new(doble.clone()),
            otros: Arc::new(doble.clone()),
            equipo: Arc::new(doble.clone()),
            comprobantes: Arc::new(doble.clone()),
            auditoria: auditoria.clone(),
            eventos: notificaciones.clone(),
            reloj: Arc::new(RelojFijo(ahora())),
        },
        doble,
        auditoria,
        notificaciones,
    }
}

fn confirmador(usuario: IdUsuario) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        EMPRESA,
        usuario,
        Rol::Confirmador,
        false,
        [
            Permiso::GestionarPedidos,
            Permiso::VerPedidos,
            Permiso::VerClientes,
        ],
    )
}

fn administrador() -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(EMPRESA, ADMIN, Rol::Administrador, true, [])
}

fn lector() -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        EMPRESA,
        IdUsuario::nuevo(9),
        Rol::Confirmador,
        false,
        [Permiso::VerPedidos],
    )
}

fn escrita(resultado: Resultado) -> GestionEscrita {
    GestionEscrita {
        resultado,
        programada_para: None,
        esperando_anticipo: false,
        nota: None,
        motivo: None,
    }
}

fn cancelado_por(motivo: i64) -> GestionEscrita {
    GestionEscrita {
        motivo: Some(motivo),
        ..escrita(Resultado::Cancelado)
    }
}

// ---------------------------------------------------------------------------------------------------
// Mi día
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn mi_dia_muestra_la_ruta_y_deja_lo_marcado_por_pasar() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    e.doble.con_pedido(pedido(2, date(2026, 12, 1)));
    e.doble.con_pedido(pedido(3, date(2026, 12, 3)));
    e.doble.con_gestion(3, Resultado::Confirmado, DALIA, 1);

    let dia = e
        .casos
        .mi_dia(&confirmador(DALIA), ConsultaMiDia::default())
        .await
        .unwrap();
    assert_eq!(dia.ver, Ver::Persona(DALIA));
    assert!(dia.personas.is_empty(), "solo el administrador elige a quién ver");
    let ids: Vec<i64> = dia.tarjetas.iter().map(|t| t.pendiente.pedido.id).collect();
    assert_eq!(ids, [2, 1], "primero el más viejo; el marcado no está en la ruta");
    assert_eq!(dia.conteos.todos, 2);
    assert_eq!(dia.conteos.por_pasar_a_dropi, 1);
    assert_eq!(dia.hoy_resultados.confirmados, 1);
    assert_eq!(dia.progreso.hechos, 1);
    assert_eq!(dia.progreso.total, 3, "la ruta más lo que se marcó hoy");
}

#[tokio::test]
async fn solo_el_administrador_ve_a_otra_persona_o_al_equipo() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    let consulta = |ver| ConsultaMiDia {
        ver: Some(ver),
        criterios: Default::default(),
    };
    let error = e
        .casos
        .mi_dia(&confirmador(DALIA), consulta(Ver::Persona(EVA)))
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::SinPermiso));
    let error = e
        .casos
        .mi_dia(&confirmador(DALIA), consulta(Ver::Equipo))
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::SinPermiso));
    assert!(matches!(
        e.casos.mi_dia(&lector(), ConsultaMiDia::default()).await,
        Err(ErrorGestion::SinPermiso)
    ));

    let dia = e
        .casos
        .mi_dia(&administrador(), ConsultaMiDia::default())
        .await
        .unwrap();
    assert_eq!(dia.ver, Ver::Equipo);
    let personas: Vec<&str> = dia.personas.iter().map(|(_, n)| n.as_str()).collect();
    assert_eq!(personas, ["Dalia", "Eva"]);
}

#[tokio::test]
async fn mi_dia_cuenta_solo_los_resultados_de_hoy() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, date(2026, 12, 1)));
    e.doble.con_pedido(pedido(2, date(2026, 12, 1)));
    // Ayer a las 9:00 y hoy a las 8:00 (son las 10:00).
    e.doble.con_gestion(1, Resultado::Aviso1, DALIA, 25);
    e.doble.con_gestion(2, Resultado::Aviso1, DALIA, 2);
    let dia = e
        .casos
        .mi_dia(&confirmador(DALIA), ConsultaMiDia::default())
        .await
        .unwrap();
    assert_eq!(dia.hoy_resultados.gestionados, 1);
    assert_eq!(dia.hoy_resultados.total(), 1);
}

// ---------------------------------------------------------------------------------------------------
// Gestiones y atribución
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn un_aviso_se_registra_con_el_pedido_pendiente_y_avisa_el_cambio() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    let registrada = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 1, escrita(Resultado::Aviso1))
        .await
        .unwrap();
    assert_eq!(registrada.gestion.fecha, HOY);
    assert_eq!(registrada.gestion.hora, time(10, 0, 0, 0));
    assert_eq!(registrada.estado.aviso, 1);
    assert!(!registrada.tardia);
    assert_eq!(registrada.nombres.get(&DALIA).map(String::as_str), Some("Dalia"));
    assert_eq!(e.notificaciones.temas(), ["gestion"]);

    e.doble.sale_de_pendiente(1, "por_despachar", 0);
    let error = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 1, escrita(Resultado::Aviso2))
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::PedidoNoPendiente));
    let error = e
        .casos
        .registrar_gestion(&lector(), 1, escrita(Resultado::Aviso2))
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::SinPermiso));
}

#[tokio::test]
async fn cada_salida_de_pendiente_se_atribuye_a_la_ultima_marca_o_queda_sin_marcar() {
    let e = entorno();
    for id in 1..=3 {
        e.doble.con_pedido(pedido(id, HOY));
    }
    let marca = e.doble.con_gestion(1, Resultado::Confirmado, DALIA, 2);
    e.doble.con_gestion(1, Resultado::Aviso2, EVA, 1);
    e.doble.con_gestion(2, Resultado::Aviso1, EVA, 1);
    let salidas = [
        e.doble.sale_de_pendiente(1, "por_despachar", 0),
        e.doble.sale_de_pendiente(2, "cancelado", 0),
        e.doble.sale_de_pendiente(3, "en_camino", 0),
    ];
    atribuir_salidas(&e.doble, &e.doble, &mut (), EMPRESA, &salidas)
        .await
        .unwrap();

    let primera = e.doble.atribucion(salidas[0].historial).unwrap();
    assert_eq!(
        primera.marca,
        Some((DALIA, marca)),
        "la última marca, aunque después hubo un aviso"
    );
    assert_eq!(primera.resultado, Resultado::Confirmado);
    assert_eq!(primera.fecha, HOY);
    let segunda = e.doble.atribucion(salidas[1].historial).unwrap();
    assert_eq!((segunda.resultado, segunda.marca), (Resultado::Cancelado, None));
    assert_eq!(e.doble.atribucion(salidas[2].historial).unwrap().marca, None);
}

#[tokio::test]
async fn una_marca_tardia_toma_la_salida_sin_marcar_de_las_ultimas_24_horas() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    e.doble.con_pedido(pedido(2, HOY));
    let reciente = e.doble.sale_de_pendiente(1, "por_despachar", 2);
    let vieja = e.doble.sale_de_pendiente(2, "por_despachar", 25);
    atribuir_salidas(&e.doble, &e.doble, &mut (), EMPRESA, &[reciente.clone(), vieja])
        .await
        .unwrap();

    // Un aviso no va con el pedido fuera de pendiente.
    let error = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 1, escrita(Resultado::Aviso1))
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::PedidoNoPendiente));

    let ficha = e.casos.ficha(&confirmador(DALIA), 1).await.unwrap();
    assert!(ficha.se_puede_marcar_tarde);
    assert!(!ficha.se_puede_gestionar);
    let registrada = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 1, escrita(Resultado::Confirmado))
        .await
        .unwrap();
    assert!(registrada.tardia);
    assert_eq!(
        e.doble.atribucion(reciente.historial).unwrap().marca,
        Some((DALIA, registrada.gestion.id))
    );

    // Otra persona ya no puede tomarla.
    let error = e
        .casos
        .registrar_gestion(&confirmador(EVA), 1, escrita(Resultado::Confirmado))
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::PedidoNoPendiente));
    // Pasadas 24 horas, tampoco.
    let error = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 2, escrita(Resultado::Cancelado))
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::PedidoNoPendiente));
}

#[tokio::test]
async fn anular_una_marca_pasa_sus_salidas_a_la_marca_anterior() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    let anterior = e.doble.con_gestion(1, Resultado::Cancelado, EVA, 3);
    let marca = e.doble.con_gestion(1, Resultado::Confirmado, DALIA, 2);
    let salida = e.doble.sale_de_pendiente(1, "por_despachar", 1);
    atribuir_salidas(
        &e.doble,
        &e.doble,
        &mut (),
        EMPRESA,
        std::slice::from_ref(&salida),
    )
    .await
    .unwrap();
    assert_eq!(
        e.doble.atribucion(salida.historial).unwrap().marca,
        Some((DALIA, marca))
    );

    let error = e
        .casos
        .anular_gestion(&confirmador(EVA), marca, IP)
        .await
        .unwrap_err();
    assert!(
        matches!(error, ErrorGestion::Ajena),
        "solo quien la registró o un administrador"
    );
    e.casos
        .anular_gestion(&confirmador(DALIA), marca, IP)
        .await
        .unwrap();
    assert_eq!(
        e.doble.atribucion(salida.historial).unwrap().marca,
        Some((EVA, anterior))
    );
    assert_eq!(e.auditoria.acciones(), ["gestion.anulada"]);

    e.casos
        .anular_gestion(&administrador(), anterior, IP)
        .await
        .unwrap();
    assert_eq!(
        e.doble.atribucion(salida.historial).unwrap().marca,
        None,
        "queda sin marcar"
    );
    let error = e
        .casos
        .anular_gestion(&administrador(), anterior, IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::GestionNoEncontrada));
}

// ---------------------------------------------------------------------------------------------------
// «Por pasar a Dropi» y avisos
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn por_pasar_lista_lo_marcado_que_dropi_sigue_mostrando_pendiente() {
    let e = entorno();
    for id in 1..=3 {
        e.doble.con_pedido(pedido(id, HOY));
    }
    e.doble.con_gestion(2, Resultado::Cancelado, EVA, 2);
    e.doble.con_gestion(1, Resultado::Confirmado, DALIA, 1);
    e.doble.con_gestion(3, Resultado::Confirmado, DALIA, 3);
    e.doble.sale_de_pendiente(3, "por_despachar", 0);

    let bandeja = e.casos.por_pasar(&confirmador(DALIA)).await.unwrap();
    let ids: Vec<i64> = bandeja.pedidos.iter().map(|p| p.pedido.id).collect();
    assert_eq!(
        ids,
        [2, 1],
        "de la marca más vieja a la más nueva; el que Dropi movió ya salió"
    );
    assert_eq!(bandeja.pedidos[0].minutos, 120);
    assert_eq!(bandeja.nombres.get(&EVA).map(String::as_str), Some("Eva"));
    assert_eq!(bandeja.minutos_espera, 30);
}

#[tokio::test]
async fn avisa_las_marcas_sin_reflejar_y_los_programados_de_hoy() {
    let e = entorno();
    for id in 1..=3 {
        e.doble.con_pedido(pedido(id, HOY));
    }
    let vieja = e.doble.con_gestion(1, Resultado::Confirmado, DALIA, 1);
    // Hace 0 horas: todavía dentro de la espera.
    e.doble.con_gestion(2, Resultado::Cancelado, EVA, 0);
    let programado = e.doble.con_gestion(3, Resultado::Programado, EVA, 30);
    e.doble.datos().gestiones[usize::try_from(programado - 1).unwrap()]
        .0
        .programada_para = Some(HOY);

    let personas = avisar(
        &e.doble,
        &e.doble,
        e.notificaciones.as_ref(),
        &mut (),
        EMPRESA,
        ahora(),
    )
    .await
    .unwrap();
    assert_eq!(personas, 2);
    let avisos = e.notificaciones.avisos();
    assert_eq!(avisos[0].tipo, TipoAviso::MarcaSinReflejar);
    assert_eq!(avisos[0].destinatarios, [DALIA]);
    assert_eq!(
        avisos[0].clave.as_deref(),
        Some(format!("marca_sin_reflejar:{vieja}").as_str())
    );
    assert!(avisos[0].detalle.as_deref().unwrap().contains("hace 1 hora"));
    assert_eq!(avisos[1].tipo, TipoAviso::ProgramadosHoy);
    assert_eq!(avisos[1].destinatarios, [EVA]);
    assert_eq!(avisos[1].clave.as_deref(), Some("programados_hoy:2026-12-04:8"));

    // Antes del inicio del horario de día, solo las marcas.
    let madrugada = "2026-12-04T11:00:00Z".parse().unwrap();
    let antes = e.notificaciones.avisos().len();
    avisar(
        &e.doble,
        &e.doble,
        e.notificaciones.as_ref(),
        &mut (),
        EMPRESA,
        madrugada,
    )
    .await
    .unwrap();
    assert!(
        e.notificaciones.avisos()[antes..]
            .iter()
            .all(|a| a.tipo == TipoAviso::MarcaSinReflejar)
    );
}

// ---------------------------------------------------------------------------------------------------
// Notas y etiquetas
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn las_notas_llevan_etiquetas_activas_y_se_borran_con_permiso() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    let activa = e
        .casos
        .crear_etiqueta(
            &administrador(),
            DatosEtiqueta::nueva("No contesta", true, 0).unwrap(),
            IP,
        )
        .await
        .unwrap();
    let inactiva = e
        .casos
        .crear_etiqueta(
            &administrador(),
            DatosEtiqueta::nueva("Vieja", false, 0).unwrap(),
            IP,
        )
        .await
        .unwrap();

    let error = e
        .casos
        .agregar_nota(
            &confirmador(DALIA),
            1,
            DatosNota::nueva(None, &[inactiva.id]).unwrap(),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::Datos(_)));
    let (nota, nombre) = e
        .casos
        .agregar_nota(
            &confirmador(DALIA),
            1,
            DatosNota::nueva(Some("Llamar a las 3"), &[activa.id]).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(nombre, "Dalia");
    assert_eq!(nota.etiquetas, [(activa.id, "No contesta".to_owned())]);
    assert_eq!(nota.estado_externo_id, 1);

    let error = e
        .casos
        .borrar_nota(&confirmador(DALIA), nota.id, IP)
        .await
        .unwrap_err();
    assert!(
        matches!(error, ErrorGestion::SinPermiso),
        "borrar pide borrar_notas"
    );
    e.casos.borrar_nota(&administrador(), nota.id, IP).await.unwrap();
    assert!(e.auditoria.acciones().contains(&"nota.borrada"));

    // Ya está en una nota (borrada): no se borra, se desactiva.
    let error = e
        .casos
        .borrar_etiqueta(&administrador(), activa.id, IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::EtiquetaEnUso));
    e.casos
        .borrar_etiqueta(&administrador(), inactiva.id, IP)
        .await
        .unwrap();
}

#[tokio::test]
async fn las_etiquetas_las_administra_el_administrador_hasta_40_activas() {
    let e = entorno();
    let error = e
        .casos
        .crear_etiqueta(
            &confirmador(DALIA),
            DatosEtiqueta::nueva("X", true, 0).unwrap(),
            IP,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::SinPermiso));
    for i in 0..40 {
        e.casos
            .crear_etiqueta(
                &administrador(),
                DatosEtiqueta::nueva(&format!("E{i}"), true, 0).unwrap(),
                IP,
            )
            .await
            .unwrap();
    }
    let error = e
        .casos
        .crear_etiqueta(
            &administrador(),
            DatosEtiqueta::nueva("Otra", true, 0).unwrap(),
            IP,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::DemasiadasEtiquetas));
    // Inactiva sí se puede crear; activarla, no.
    let inactiva = e
        .casos
        .crear_etiqueta(
            &administrador(),
            DatosEtiqueta::nueva("Otra", false, 0).unwrap(),
            IP,
        )
        .await
        .unwrap();
    let error = e
        .casos
        .editar_etiqueta(
            &administrador(),
            inactiva.id,
            1,
            DatosEtiqueta::nueva("Otra", true, 0).unwrap(),
            IP,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::DemasiadasEtiquetas));
    let error = e
        .casos
        .editar_etiqueta(
            &administrador(),
            inactiva.id,
            7,
            DatosEtiqueta::nueva("Otra 2", false, 0).unwrap(),
            IP,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::Cambiado));
    let error = e
        .casos
        .crear_etiqueta(
            &administrador(),
            DatosEtiqueta::nueva("E1", false, 0).unwrap(),
            IP,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::EtiquetaRepetida));

    // Quien gestiona ve solo las activas.
    assert_eq!(e.casos.etiquetas(&confirmador(DALIA)).await.unwrap().len(), 40);
    assert_eq!(e.casos.etiquetas(&administrador()).await.unwrap().len(), 41);
    assert!(matches!(
        e.casos.etiquetas(&lector()).await,
        Err(ErrorGestion::SinPermiso)
    ));
}

// ---------------------------------------------------------------------------------------------------
// Motivos de cancelación (CFG-04, GES-06)
// ---------------------------------------------------------------------------------------------------

fn motivo(nombre: &str, activo: bool) -> DatosMotivo {
    DatosMotivo::nuevo(nombre, activo, 0).unwrap()
}

#[tokio::test]
async fn los_motivos_los_administra_el_administrador_hasta_30_activos() {
    let e = entorno();
    let error = e
        .casos
        .crear_motivo(&confirmador(DALIA), motivo("Ya no lo quiere", true), IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::SinPermiso));
    for i in 0..30 {
        e.casos
            .crear_motivo(&administrador(), motivo(&format!("Motivo {i}"), true), IP)
            .await
            .unwrap();
    }
    let error = e
        .casos
        .crear_motivo(&administrador(), motivo("Otro", true), IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::DemasiadosMotivos));
    // Inactivo sí se puede crear; activarlo, no.
    let inactivo = e
        .casos
        .crear_motivo(&administrador(), motivo("Otro", false), IP)
        .await
        .unwrap();
    let error = e
        .casos
        .editar_motivo(&administrador(), inactivo.id, 1, motivo("Otro", true), IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::DemasiadosMotivos));
    let error = e
        .casos
        .editar_motivo(&administrador(), inactivo.id, 7, motivo("Otro más", false), IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::Cambiado));
    let error = e
        .casos
        .crear_motivo(&administrador(), motivo("Motivo 1", false), IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::MotivoRepetido));
    assert_eq!(
        nucleo::ErrorDeAplicacion::errores_de_campo(&error)[0].campo,
        "nombre"
    );
    let editado = e
        .casos
        .editar_motivo(&administrador(), inactivo.id, 1, motivo("Otro más", false), IP)
        .await
        .unwrap();
    assert_eq!((editado.datos.nombre.as_str(), editado.version), ("Otro más", 2));
    let error = e
        .casos
        .editar_motivo(&administrador(), 999, 1, motivo("Nada", false), IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::MotivoNoEncontrado));

    // Quien gestiona ve solo los activos; quien solo ve pedidos, ninguno.
    assert_eq!(e.casos.motivos(&confirmador(DALIA)).await.unwrap().len(), 30);
    assert_eq!(e.casos.motivos(&administrador()).await.unwrap().len(), 31);
    assert!(matches!(
        e.casos.motivos(&lector()).await,
        Err(ErrorGestion::SinPermiso)
    ));

    e.casos
        .borrar_motivo(&administrador(), inactivo.id, IP)
        .await
        .unwrap();
    assert!(matches!(
        e.casos.borrar_motivo(&administrador(), inactivo.id, IP).await,
        Err(ErrorGestion::MotivoNoEncontrado)
    ));
    let acciones = e.auditoria.acciones();
    for accion in ["motivo.creado", "motivo.editado", "motivo.borrado"] {
        assert!(acciones.contains(&accion), "{accion}");
    }
    assert!(e.notificaciones.temas().iter().all(|t| *t == "motivos"));
}

#[tokio::test]
async fn con_motivos_activos_cancelar_pide_uno() {
    let e = entorno();
    for id in 1..=4 {
        e.doble.con_pedido(pedido(id, HOY));
    }
    // Sin motivos se cancela como antes.
    let sin = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 1, escrita(Resultado::Cancelado))
        .await
        .unwrap();
    assert_eq!(sin.gestion.motivo, None);

    let quiere = e
        .casos
        .crear_motivo(&administrador(), motivo("Ya no lo quiere", true), IP)
        .await
        .unwrap();
    let viejo = e
        .casos
        .crear_motivo(&administrador(), motivo("Viejo", false), IP)
        .await
        .unwrap();
    let campo = |error: ErrorGestion| match error {
        ErrorGestion::Datos(errores) => errores[0].campo.clone(),
        otro => panic!("se esperaba un error de datos: {otro:?}"),
    };
    let error = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 2, escrita(Resultado::Cancelado))
        .await
        .unwrap_err();
    assert_eq!(
        campo(error),
        "motivo_id",
        "con motivos activos hay que elegir uno"
    );
    let error = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 2, cancelado_por(viejo.id))
        .await
        .unwrap_err();
    assert_eq!(campo(error), "motivo_id", "uno desactivado ya no se elige");
    let error = e
        .casos
        .registrar_gestion(
            &confirmador(DALIA),
            2,
            GestionEscrita {
                motivo: Some(quiere.id),
                ..escrita(Resultado::Confirmado)
            },
        )
        .await
        .unwrap_err();
    assert_eq!(campo(error), "motivo_id", "solo los cancelados llevan motivo");
    // Un aviso no pide motivo.
    e.casos
        .registrar_gestion(&confirmador(DALIA), 3, escrita(Resultado::Aviso1))
        .await
        .unwrap();

    let cancelado = e
        .casos
        .registrar_gestion(&confirmador(DALIA), 2, cancelado_por(quiere.id))
        .await
        .unwrap();
    assert_eq!(
        cancelado.gestion.motivo,
        Some((quiere.id, "Ya no lo quiere".to_owned()))
    );
    assert_eq!(
        cancelado
            .estado
            .marca
            .and_then(|m| m.motivo)
            .map(|(_, n)| n)
            .as_deref(),
        Some("Ya no lo quiere")
    );

    // Ya está en un cancelado: no se borra (se desactiva) y la anulación guarda el motivo.
    let error = e
        .casos
        .borrar_motivo(&administrador(), quiere.id, IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::MotivoEnUso));
    e.casos
        .anular_gestion(&confirmador(DALIA), cancelado.gestion.id, IP)
        .await
        .unwrap();
    let anulada = e
        .auditoria
        .entradas()
        .into_iter()
        .find(|a| a.accion == "gestion.anulada")
        .unwrap();
    assert_eq!(anulada.antes.unwrap()["motivo"], "Ya no lo quiere");
    let error = e
        .casos
        .borrar_motivo(&administrador(), quiere.id, IP)
        .await
        .unwrap_err();
    assert!(
        matches!(error, ErrorGestion::MotivoEnUso),
        "también por las anuladas"
    );
}

// ---------------------------------------------------------------------------------------------------
// Anticipos, ficha y WhatsApp
// ---------------------------------------------------------------------------------------------------

fn anticipo(monto: i64) -> DatosAnticipo {
    DatosAnticipo::nuevos(monto, MedioDePago::Nequi, Some("M123"), Some(55)).unwrap()
}

#[tokio::test]
async fn un_anticipo_vigente_por_pedido_y_queda_en_la_auditoria() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    let (registrado, nombre) = e
        .casos
        .registrar_anticipo(&confirmador(DALIA), 1, anticipo(30_000), IP)
        .await
        .unwrap();
    assert_eq!(nombre, "Dalia");
    let error = e
        .casos
        .registrar_anticipo(&confirmador(EVA), 1, anticipo(10_000), IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::AnticipoVigente));
    let error = e
        .casos
        .anular_anticipo(&confirmador(EVA), registrado.id, IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::Ajena));
    e.casos
        .anular_anticipo(&confirmador(DALIA), registrado.id, IP)
        .await
        .unwrap();
    e.casos
        .registrar_anticipo(&confirmador(EVA), 1, anticipo(10_000), IP)
        .await
        .unwrap();
    assert_eq!(
        e.auditoria.acciones(),
        ["anticipo.registrado", "anticipo.anulado", "anticipo.registrado"]
    );
    let error = e
        .casos
        .registrar_anticipo(&confirmador(DALIA), 99, anticipo(1), IP)
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorGestion::PedidoNoEncontrado));
}

#[tokio::test]
async fn la_ficha_junta_la_linea_de_tiempo_de_lo_mas_nuevo_a_lo_mas_viejo() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    e.doble.con_gestion(1, Resultado::Aviso1, EVA, 3);
    e.casos
        .registrar_anticipo(&confirmador(DALIA), 1, anticipo(30_000), IP)
        .await
        .unwrap();
    e.casos
        .agregar_nota(
            &confirmador(DALIA),
            1,
            DatosNota::nueva(Some("Pagó por Nequi"), &[]).unwrap(),
        )
        .await
        .unwrap();

    // Quien solo ve pedidos ve la ficha, sin poder gestionar.
    let ficha = e.casos.ficha(&lector(), 1).await.unwrap();
    assert!(!ficha.se_puede_gestionar);
    assert!(!ficha.vista.clientes && !ficha.vista.valores);
    assert_eq!(ficha.linea_de_tiempo.len(), 3);
    assert!(matches!(
        ficha.linea_de_tiempo[2],
        super::ficha::Suceso::Gestion(_)
    ));
    let (vigente, comprobante) = ficha.anticipo.unwrap();
    assert_eq!(vigente.datos.monto, 30_000);
    assert_eq!(comprobante.unwrap().nombre.as_deref(), Some("recibo.jpg"));
    assert_eq!(ficha.nombres.get(&EVA).map(String::as_str), Some("Eva"));

    let ficha = e.casos.ficha(&confirmador(DALIA), 1).await.unwrap();
    assert!(ficha.se_puede_gestionar && ficha.vista.clientes && ficha.vista.valores);
    assert!(matches!(
        e.casos.ficha(&lector(), 99).await,
        Err(ErrorGestion::PedidoNoEncontrado)
    ));
}

#[tokio::test]
async fn las_alertas_salen_segun_los_ajustes_y_las_del_cliente_solo_para_quien_lo_ve() {
    let e = entorno();
    // Laura (cliente 1) tiene dos pendientes, uno en camino y una devolución. El 1 trae 5 unidades a una dirección
    // sin calle ni número.
    let mut uno = pedido(1, HOY);
    uno.direccion = "Barrio centro".into();
    uno.lineas[0].cantidad = 5;
    e.doble.con_pedido(uno);
    e.doble.con_pedido(pedido(2, HOY));
    let mut en_camino = pedido(3, date(2026, 11, 20));
    en_camino.grupo = "en_camino".into();
    e.doble.con_pedido(en_camino);
    let mut devuelto = pedido(4, date(2026, 11, 1));
    devuelto.grupo = "devolucion".into();
    e.doble.con_pedido(devuelto);
    let marcas = vec![MarcaDelCliente {
        tipo: "requiere_anticipo",
        motivo: "Devolvió uno".into(),
    }];
    e.doble.datos().marcas.insert(1, marcas.clone());
    let alertas = |dia: &super::mi_dia::MiDia, id: i64| {
        dia.tarjetas
            .iter()
            .find(|t| t.pendiente.pedido.id == id)
            .unwrap()
            .alertas
            .clone()
    };

    // Con los ajustes de omisión solo sale la marca, que no se apaga.
    let dia = e
        .casos
        .mi_dia(&confirmador(DALIA), ConsultaMiDia::default())
        .await
        .unwrap();
    assert_eq!(
        alertas(&dia, 1),
        Alertas {
            marcas: marcas.clone(),
            ..Alertas::default()
        }
    );

    e.doble.datos().ajustes.alertas = ReglasDeAlertas {
        direccion: true,
        otro_pedido: true,
        historial: true,
        cantidad: Some(4),
    };
    let dia = e
        .casos
        .mi_dia(&confirmador(DALIA), ConsultaMiDia::default())
        .await
        .unwrap();
    let del_uno = alertas(&dia, 1);
    assert!(del_uno.direccion_incompleta);
    let otros: Vec<i64> = del_uno.otros_activos.iter().map(|p| p.id).collect();
    assert_eq!(otros, [2, 3], "del más nuevo al más viejo");
    assert_eq!(
        del_uno.historial,
        Some(Historial {
            pedidos: 3,
            devoluciones: 1,
            cancelados: 0
        })
    );
    assert_eq!(del_uno.unidades, Some(5));
    assert_eq!(del_uno.marcas, marcas);
    let del_dos = alertas(&dia, 2);
    assert!(!del_dos.direccion_incompleta);
    assert_eq!(del_dos.unidades, None);
    let otros: Vec<i64> = del_dos.otros_activos.iter().map(|p| p.id).collect();
    assert_eq!(otros, [1, 3]);

    // La ficha trae las mismas; quien no ve clientes, solo las del pedido.
    let ficha = e.casos.ficha(&confirmador(DALIA), 1).await.unwrap();
    assert_eq!(ficha.alertas, del_uno);
    let ficha = e.casos.ficha(&lector(), 1).await.unwrap();
    assert_eq!(
        ficha.alertas,
        Alertas {
            direccion_incompleta: true,
            unidades: Some(5),
            ..Alertas::default()
        }
    );
}

#[tokio::test]
async fn el_whatsapp_sugiere_la_plantilla_del_aviso_con_el_anticipo_registrado() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    let plantilla = |id: i64, para_aviso: Option<u8>, mensaje: &str| Plantilla {
        id,
        nombre: format!("P{id}"),
        para_aviso,
        con_anticipo: None,
        productos: Vec::new(),
        mensaje: mensaje.into(),
        datos: Vec::new(),
    };
    e.doble.datos().plantillas = vec![
        plantilla(
            1,
            Some(1),
            "Hola {nombre}, tu pedido de {producto} va por {valor}. Anticipo: {anticipo}",
        ),
        plantilla(2, Some(2), "Segundo aviso"),
        plantilla(3, None, "Cualquiera"),
    ];
    let w = e
        .casos
        .whatsapp(
            &confirmador(DALIA),
            1,
            ConsultaWhatsApp::confirmacion(Some(1), None),
        )
        .await
        .unwrap();
    assert_eq!(w.numero.as_deref(), Some("573001112233"));
    assert_eq!(w.sugerida, Some(1));
    assert_eq!(w.mensajes.len(), 3);
    assert!(
        w.mensajes[0]
            .texto
            .starts_with("Hola Laura, tu pedido de Crema facial")
    );
    assert!(
        w.mensajes[0].texto.ends_with("$20.000"),
        "{}",
        w.mensajes[0].texto
    );

    e.casos
        .registrar_anticipo(&confirmador(DALIA), 1, anticipo(35_000), IP)
        .await
        .unwrap();
    let w = e
        .casos
        .whatsapp(
            &confirmador(DALIA),
            1,
            ConsultaWhatsApp::confirmacion(Some(1), None),
        )
        .await
        .unwrap();
    assert!(
        w.mensajes[0].texto.ends_with("$35.000"),
        "{}",
        w.mensajes[0].texto
    );
    // Sin aviso pedido ni gestiones, no se abre ninguna sola.
    assert_eq!(
        e.casos
            .whatsapp(&confirmador(DALIA), 1, ConsultaWhatsApp::confirmacion(None, None))
            .await
            .unwrap()
            .sugerida,
        None
    );
    assert!(matches!(
        e.casos
            .whatsapp(&lector(), 1, ConsultaWhatsApp::confirmacion(None, None))
            .await,
        Err(ErrorGestion::SinPermiso)
    ));
}

#[tokio::test]
async fn el_whatsapp_trae_los_datos_para_marcar_y_los_marcados_de_cada_plantilla() {
    let e = entorno();
    e.doble.con_pedido(Pedido {
        transportadora_id: Some(1),
        guia: Some("240012345678".into()),
        tienda: Some("Belleza Natural".into()),
        ..pedido(1, HOY)
    });
    e.doble.con_pedido(pedido(2, HOY));
    e.doble.datos().plantillas = vec![Plantilla {
        id: 1,
        nombre: "Confirmación".into(),
        para_aviso: Some(1),
        con_anticipo: None,
        productos: Vec::new(),
        mensaje: "Hola {nombre}, te escribe {mi_nombre} de {tienda}:\n{datos}\n¿Lo confirmas?".into(),
        datos: vec!["detalle".into(), "valor".into()],
    }];
    let w = e
        .casos
        .whatsapp(
            &confirmador(DALIA),
            1,
            ConsultaWhatsApp::confirmacion(Some(1), None),
        )
        .await
        .unwrap();
    // El texto queda con {datos}: las líneas las pone la pantalla con lo que se marque.
    assert_eq!(
        w.mensajes[0].texto,
        "Hola Laura, te escribe Dalia de Belleza Natural:\n{datos}\n¿Lo confirmas?"
    );
    assert_eq!(w.mensajes[0].datos, ["detalle", "valor"]);
    let claves: Vec<&str> = w.datos.iter().map(|d| d.clave).collect();
    assert_eq!(
        claves,
        [
            "pedido",
            "fecha",
            "detalle",
            "cantidad",
            "valor",
            "anticipo",
            "resto",
            "nombre_completo",
            "celular",
            "direccion",
            "ciudad",
            "departamento",
            "transportadora",
            "guia",
            "rastreo"
        ]
    );
    let dato = |w: &WhatsApp, clave: &str| {
        w.datos
            .iter()
            .find(|d| d.clave == clave)
            .map(|d| (d.valor.clone(), d.linea.clone()))
            .unwrap()
    };
    assert_eq!(
        dato(&w, "detalle"),
        ("2 x Crema facial".into(), "*Productos:* 2 x Crema facial".into())
    );
    assert_eq!(dato(&w, "fecha").0, "4 de diciembre");
    assert_eq!(dato(&w, "transportadora").0, "Coordinadora");
    assert_eq!(
        dato(&w, "rastreo").1,
        "*Rastreo:* https://rastreo.ejemplo.co/?guia=240012345678"
    );
    // Sin guía ni transportadora del catálogo: el dato está, vacío y sin línea; {tienda} es la empresa.
    let w = e
        .casos
        .whatsapp(
            &confirmador(EVA),
            2,
            ConsultaWhatsApp::confirmacion(Some(1), None),
        )
        .await
        .unwrap();
    assert_eq!(dato(&w, "guia"), (String::new(), String::new()));
    assert_eq!(dato(&w, "rastreo"), (String::new(), String::new()));
    assert_eq!(dato(&w, "transportadora").0, "COORDINADORA");
    assert!(
        w.mensajes[0]
            .texto
            .starts_with("Hola Laura, te escribe Eva de Tienda de Ana:"),
        "{}",
        w.mensajes[0].texto
    );
}

#[tokio::test]
async fn el_whatsapp_lleva_los_precios_por_cantidad_de_hoy_de_sus_productos() {
    let e = entorno();
    let mut con_serum = pedido(1, HOY);
    con_serum.lineas.push(crate::dominio::Linea {
        producto: Some(7),
        nombre: "Sérum".into(),
        cantidad: 1,
    });
    e.doble.con_pedido(con_serum);
    let producto = |id: i64, nombre: &str, precios: Vec<(u32, i64)>| ProductoDelPedido {
        id,
        nombre: nombre.into(),
        especificaciones: None,
        activo: true,
        proveedor: None,
        ciudad_bodega: None,
        precios,
    };
    e.doble.datos().productos = vec![
        producto(5, "CREMA (catálogo)", vec![(1, 59_000), (2, 99_000)]),
        producto(7, "SÉRUM (catálogo)", vec![(1, 45_000)]),
    ];
    let plantilla = |id: i64, productos: Vec<i64>, mensaje: &str| Plantilla {
        id,
        nombre: format!("Plantilla {id}"),
        para_aviso: None,
        con_anticipo: None,
        productos,
        mensaje: mensaje.into(),
        datos: Vec::new(),
    };
    e.doble.datos().plantillas = vec![
        plantilla(1, Vec::new(), "Hola {nombre}, nuestras promociones:\n{precios}"),
        plantilla(
            2,
            vec![5],
            "Lleva 1 por {precio_1} o 2 por solo {precio_2}. Sin combo de 3: {precio_3}.",
        ),
    ];
    let w = e
        .casos
        .whatsapp(&confirmador(DALIA), 1, ConsultaWhatsApp::confirmacion(None, None))
        .await
        .unwrap();
    let texto = |id: i64| {
        w.mensajes
            .iter()
            .find(|m| m.plantilla == id)
            .map(|m| m.texto.clone())
            .unwrap()
    };
    // La de la crema, primero (es de su producto), con cada precio donde lo escribió; no hay precio de 3.
    assert_eq!(
        texto(2),
        "Lleva 1 por $59.000 o 2 por solo $99.000. Sin combo de 3: ."
    );
    assert_eq!(
        texto(1),
        "Hola Laura, nuestras promociones:\n*Crema facial*\n• 1 unidad: $59.000\n\
         • 2 unidades: $99.000 (ahorras $19.000)\n\n*Sérum*\n• 1 unidad: $45.000"
    );
    assert_eq!(w.mensajes[0].plantilla, 2);
    // Sin precios en el catálogo, {precios} queda vacío.
    e.doble.datos().productos.clear();
    let w = e
        .casos
        .whatsapp(&confirmador(DALIA), 1, ConsultaWhatsApp::confirmacion(None, None))
        .await
        .unwrap();
    assert_eq!(w.mensajes[1].texto, "Hola Laura, nuestras promociones:\n");
}

#[tokio::test]
async fn sin_cliente_reconocido_el_whatsapp_usa_el_celular_con_el_prefijo_de_otro_pais() {
    let e = entorno();
    // Un cliente con su WhatsApp de Venezuela: la plataforma no lo reconoce como de Colombia (sin cliente).
    e.doble.con_pedido(Pedido {
        cliente_id: None,
        telefono: "+58 412 1234567".into(),
        ..pedido(1, HOY)
    });
    // A otro le falta un dígito: no hay enlace; se muestra para escribirle a mano.
    e.doble.con_pedido(Pedido {
        cliente_id: None,
        telefono: "312 345 678".into(),
        ..pedido(2, HOY)
    });
    let numero = |w: WhatsApp| (w.numero, w.telefono);
    assert_eq!(
        numero(
            e.casos
                .whatsapp(&confirmador(DALIA), 1, ConsultaWhatsApp::confirmacion(None, None))
                .await
                .unwrap()
        ),
        (Some("584121234567".into()), "+58 412 1234567".into())
    );
    assert_eq!(
        numero(
            e.casos
                .whatsapp(&confirmador(DALIA), 2, ConsultaWhatsApp::confirmacion(None, None))
                .await
                .unwrap()
        ),
        (None, "312 345 678".into())
    );
}

#[test]
fn el_estado_ignora_lo_anulado() {
    // Sanidad del doble: lo anulado no cuenta como vigente.
    let d = Doble::nuevo();
    d.con_pedido(pedido(1, HOY));
    let id = d.con_gestion(1, Resultado::Aviso1, DALIA, 1);
    d.datos().gestiones[usize::try_from(id - 1).unwrap()].1 = true;
    assert_eq!(EstadoDeGestion::de(&vigentes(&d.datos(), 1), HOY).gestiones, 0);
}

// ---------------------------------------------------------------------------------------------------
// Quién trabaja cada pedido (fase 8): cartera, toma, reparto y asignación a mano
// ---------------------------------------------------------------------------------------------------

fn ids_del_dia(dia: &super::mi_dia::MiDia) -> Vec<i64> {
    dia.tarjetas.iter().map(|t| t.pendiente.pedido.id).collect()
}

async fn dia_de(e: &Entorno, persona: IdUsuario) -> super::mi_dia::MiDia {
    e.casos
        .mi_dia(&confirmador(persona), ConsultaMiDia::default())
        .await
        .unwrap()
}

#[tokio::test]
async fn con_carteras_cada_quien_ve_lo_de_sus_cuentas_y_lo_que_marco() {
    let e = entorno();
    e.doble.con_pedido_de(1, 1);
    e.doble.con_pedido_de(2, 2);
    e.doble.con_pedido_de(3, 1);
    // El 4 es de Guatemala y lo marcó Dalia: espera en «Por pasar a Dropi».
    e.doble.con_pedido_de(4, 2);
    e.doble.con_gestion(4, Resultado::Confirmado, DALIA, 1);
    // Sin carteras, todas ven todo.
    assert_eq!(ids_del_dia(&dia_de(&e, EVA).await), [1, 2, 3]);
    assert_eq!(dia_de(&e, EVA).await.atiende, None);

    // Eva atiende Guatemala; Dalia, sin cartera, lo que nadie tiene (Colombia).
    e.doble.con_cartera(EVA, &["GT"], &[]);
    let dalia = dia_de(&e, DALIA).await;
    assert_eq!(ids_del_dia(&dalia), [1, 3]);
    assert_eq!(
        dalia.atiende.unwrap().iter().map(|c| c.id).collect::<Vec<_>>(),
        [1]
    );
    assert_eq!(dalia.conteos.por_pasar_a_dropi, 1, "lo que marcó ella");
    let eva = dia_de(&e, EVA).await;
    assert_eq!(ids_del_dia(&eva), [2]);
    assert_eq!((eva.conteos.todos, eva.conteos.por_pasar_a_dropi), (1, 1));
    assert_eq!(eva.progreso.total, 2, "su ruta más lo de sus cuentas marcado hoy");

    // El equipo ve todo.
    let equipo = e
        .casos
        .mi_dia(&administrador(), ConsultaMiDia::default())
        .await
        .unwrap();
    assert_eq!(ids_del_dia(&equipo), [1, 2, 3]);
    assert_eq!(equipo.atiende, None);

    // «Por pasar a Dropi»: lo ven quien lo marcó y quien atiende su cuenta.
    for persona in [DALIA, EVA] {
        let bandeja = e.casos.por_pasar(&confirmador(persona)).await.unwrap();
        assert_eq!(bandeja.pedidos.len(), 1, "{persona:?}");
    }
    e.doble.con_cartera(DALIA, &["CO"], &[]);
    let bandeja = e.casos.por_pasar(&confirmador(DALIA)).await.unwrap();
    assert_eq!(
        bandeja.pedidos.len(),
        1,
        "lo marcó ella, aunque ya no sea de su cartera"
    );
    e.doble.con_cartera(EVA, &["CO"], &[]);
    assert!(
        dia_de(&e, EVA)
            .await
            .tarjetas
            .iter()
            .all(|t| t.pendiente.pedido.fuente == 1),
        "Guatemala ya no la atiende nadie: no sale en ningún Mi día"
    );
}

#[tokio::test]
async fn la_toma_avisa_a_las_demas_y_se_suelta_al_gestionar() {
    let e = entorno();
    e.doble.con_pedido(pedido(1, HOY));
    e.doble.con_pedido(pedido(2, HOY));
    let tomada = e.casos.tomar(&confirmador(DALIA), 1).await.unwrap();
    assert_eq!(tomada.origen, Origen::Toma);
    assert_eq!(
        tomada.vence_en,
        Some(ahora() + crate::dominio::asignacion::DURACION_DE_LA_TOMA)
    );
    assert_eq!(
        e.notificaciones.temas(),
        ["gestion"],
        "las demás pantallas lo ven"
    );

    // Eva lo ve al final, con quién lo tiene, y no lo puede tomar.
    let eva = dia_de(&e, EVA).await;
    assert_eq!(ids_del_dia(&eva), [2, 1]);
    assert!(eva.tarjetas[1].pendiente.tomado_por_otra);
    assert_eq!(
        eva.tarjetas[1].asignacion.as_ref().map(|a| a.usuario),
        Some(DALIA)
    );
    assert_eq!(eva.nombres.get(&DALIA).map(String::as_str), Some("Dalia"));
    let error = e.casos.tomar(&confirmador(EVA), 1).await.unwrap_err();
    assert!(
        matches!(&error, ErrorGestion::PedidoTomado(nombre) if nombre == "Dalia"),
        "{error:?}"
    );
    // Dalia lo ve primero (es suyo) y puede renovar su toma.
    assert_eq!(ids_del_dia(&dia_de(&e, DALIA).await), [1, 2]);
    assert!(e.casos.tomar(&confirmador(DALIA), 1).await.is_ok());

    // Al registrar una gestión, queda libre.
    e.casos
        .registrar_gestion(&confirmador(DALIA), 1, escrita(Resultado::Aviso1))
        .await
        .unwrap();
    assert_eq!(e.doble.asignacion(1), None);
    assert!(e.casos.tomar(&confirmador(EVA), 1).await.is_ok());
    // Soltar sin registrar nada.
    e.casos.soltar(&confirmador(EVA), 1).await.unwrap();
    assert_eq!(e.doble.asignacion(1), None);

    // Una toma vencida no cuenta.
    e.doble.datos().asignaciones.push(Asignacion {
        pedido: 2,
        usuario: EVA,
        origen: Origen::Toma,
        asignada_en: hace(1),
        vence_en: Some(hace(1) + crate::dominio::asignacion::DURACION_DE_LA_TOMA),
    });
    assert!(
        !dia_de(&e, DALIA)
            .await
            .tarjetas
            .iter()
            .any(|t| t.asignacion.is_some())
    );
    assert!(e.casos.tomar(&confirmador(DALIA), 2).await.is_ok());

    // Lo que no está pendiente no se toma; quien solo ve pedidos, tampoco.
    e.doble.sale_de_pendiente(1, "por_despachar", 0);
    assert!(matches!(
        e.casos.tomar(&confirmador(EVA), 1).await,
        Err(ErrorGestion::PedidoNoPendiente)
    ));
    assert!(matches!(
        e.casos.tomar(&lector(), 2).await,
        Err(ErrorGestion::SinPermiso)
    ));
}

#[tokio::test]
async fn el_reparto_devuelve_cada_cliente_a_quien_lo_gestiono_y_equilibra_lo_demas() {
    let e = entorno();
    for id in 1..=5 {
        e.doble.con_pedido(pedido(id, HOY));
    }
    // Eva gestionó el 3 ayer; Dalia tiene tomado el 5.
    e.doble.con_gestion(3, Resultado::Aviso1, EVA, 26);
    e.casos.tomar(&confirmador(DALIA), 5).await.unwrap();
    assert!(matches!(
        e.casos.repartir(&confirmador(DALIA), IP).await,
        Err(ErrorGestion::SinPermiso)
    ));

    let vista = e.casos.reparto(&administrador()).await.unwrap();
    assert_eq!((vista.libres, vista.sin_quien, vista.repartidos), (4, 0, 0));
    let repartido = e.casos.repartir(&administrador(), IP).await.unwrap();
    assert_eq!((repartido.repartidos, repartido.sin_quien), (4, 0));
    // El 3 vuelve a Eva. Los demás, en el orden de la ruta (1, 2, 4), a quien menos tiene; en un empate, a quien va
    // primero (Dalia).
    let de = |pedido| e.doble.asignacion(pedido).map(|a| (a.usuario, a.origen));
    assert_eq!(de(3), Some((EVA, Origen::Reparto)));
    assert_eq!(de(1), Some((DALIA, Origen::Reparto)));
    assert_eq!(de(2), Some((DALIA, Origen::Reparto)));
    assert_eq!(de(4), Some((EVA, Origen::Reparto)));
    assert_eq!(de(5), Some((DALIA, Origen::Toma)), "la toma sigue");
    assert_eq!(ids_del_dia(&dia_de(&e, DALIA).await), [1, 2, 5]);
    assert_eq!(
        ids_del_dia(&dia_de(&e, EVA).await),
        [4, 3, 5],
        "lo suyo y, al final, lo que Dalia está gestionando"
    );
    assert_eq!(e.auditoria.acciones(), ["pedidos.repartidos"]);

    let vista = e.casos.reparto(&administrador()).await.unwrap();
    assert_eq!((vista.libres, vista.repartidos), (0, 4));
    let eva = vista.personas.iter().find(|p| p.usuario == EVA).unwrap();
    assert_eq!((eva.en_su_dia, eva.asignados, eva.tomados), (3, 2, 0));
    let dalia = vista.personas.iter().find(|p| p.usuario == DALIA).unwrap();
    assert_eq!((dalia.en_su_dia, dalia.asignados, dalia.tomados), (3, 2, 1));

    // A mano: el 1 a Eva. Solo a quien confirma.
    e.casos
        .asignar_pedido(&administrador(), 1, Some(EVA), IP)
        .await
        .unwrap();
    assert_eq!(de(1), Some((EVA, Origen::Manual)));
    assert!(matches!(
        e.casos.asignar_pedido(&administrador(), 1, Some(ADMIN), IP).await,
        Err(ErrorGestion::Datos(_))
    ));
    let error = e.casos.tomar(&confirmador(DALIA), 1).await.unwrap_err();
    assert!(
        matches!(&error, ErrorGestion::PedidoAsignado(nombre) if nombre == "Eva"),
        "{error:?}"
    );

    // Quitar el reparto deja lo asignado a mano y las tomas.
    assert_eq!(e.casos.quitar_reparto(&administrador(), IP).await.unwrap(), 3);
    assert_eq!(de(1), Some((EVA, Origen::Manual)));
    assert_eq!((de(2), de(3), de(4)), (None, None, None));
    assert_eq!(de(5), Some((DALIA, Origen::Toma)));
    e.casos
        .asignar_pedido(&administrador(), 1, None, IP)
        .await
        .unwrap();
    assert_eq!(de(1), None);
    assert_eq!(
        e.auditoria.acciones(),
        [
            "pedidos.repartidos",
            "pedido.asignado",
            "reparto.quitado",
            "pedido.asignado"
        ]
    );
}

#[tokio::test]
async fn el_reparto_respeta_las_carteras_y_lo_de_quien_ya_no_confirma_queda_libre() {
    let e = entorno();
    e.doble.con_pedido_de(1, 1);
    e.doble.con_pedido_de(2, 2);
    e.doble.con_pedido_de(3, 2);
    e.doble.con_cartera(EVA, &["GT"], &[]);
    // Uno repartido a alguien que ya no confirma: vuelve a estar libre.
    e.doble.datos().asignaciones.push(Asignacion {
        pedido: 1,
        usuario: IdUsuario::nuevo(99),
        origen: Origen::Reparto,
        asignada_en: hace(2),
        vence_en: None,
    });
    assert_eq!(ids_del_dia(&dia_de(&e, DALIA).await), [1]);
    let repartido = e.casos.repartir(&administrador(), IP).await.unwrap();
    assert_eq!(repartido.repartidos, 3);
    let de = |pedido| e.doble.asignacion(pedido).map(|a| a.usuario);
    assert_eq!((de(1), de(2), de(3)), (Some(DALIA), Some(EVA), Some(EVA)));

    // Si las dos atienden Colombia, Guatemala queda sin nadie: sus pendientes no se pueden repartir. (Con alguien sin
    // cartera, serían suyos.)
    e.casos.quitar_reparto(&administrador(), IP).await.unwrap();
    e.doble.con_cartera(EVA, &["CO"], &[]);
    e.doble.con_cartera(DALIA, &["CO"], &[]);
    let vista = e.casos.reparto(&administrador()).await.unwrap();
    assert_eq!((vista.libres, vista.sin_quien), (3, 2));
    let guatemala = vista.cuentas.iter().find(|c| c.cuenta.id == 2).unwrap();
    assert!(guatemala.sin_quien && guatemala.la_tienen.is_empty());
    assert_eq!(guatemala.pendientes, 2);
    let colombia = vista.cuentas.iter().find(|c| c.cuenta.id == 1).unwrap();
    assert_eq!(colombia.la_tienen, [DALIA, EVA]);
    assert_eq!(vista.paises, ["CO", "GT"]);
    assert_eq!(
        e.casos.repartir(&administrador(), IP).await.unwrap(),
        super::reparto::Repartido {
            repartidos: 1,
            sin_quien: 2
        }
    );
}

#[tokio::test]
async fn con_una_tienda_elegida_todo_es_solo_de_esa_tienda() {
    use super::seguimiento::ConsultaSeguimiento;

    let e = entorno();
    e.doble.con_pedido_de(1, 1);
    e.doble.con_pedido_de(2, 2);
    e.doble.con_pedido_de(3, 1);
    // El 4 (cuenta 2) lo confirmó Dalia y el 5 (cuenta 1) lo canceló Eva: esperan en «Por pasar a Dropi».
    e.doble.con_pedido_de(4, 2);
    e.doble.con_gestion(4, Resultado::Confirmado, DALIA, 1);
    e.doble.con_pedido_de(5, 1);
    e.doble.con_gestion(5, Resultado::Cancelado, EVA, 2);
    let en = |actor: ActorDeEmpresa, tienda| actor.con_tienda(Some(tienda));
    async fn dia(e: &Entorno, actor: ActorDeEmpresa) -> Result<super::mi_dia::MiDia, ErrorGestion> {
        e.casos.mi_dia(&actor, ConsultaMiDia::default()).await
    }
    async fn por_pasar(e: &Entorno, actor: ActorDeEmpresa) -> Vec<i64> {
        let bandeja = e.casos.por_pasar(&actor).await.unwrap();
        bandeja.pedidos.iter().map(|p| p.pedido.id).collect()
    }

    let todas = dia(&e, administrador()).await.unwrap();
    assert_eq!(ids_del_dia(&todas), [1, 2, 3]);
    assert_eq!(
        (todas.hoy_resultados.confirmados, todas.hoy_resultados.cancelados),
        (1, 1)
    );

    let uno = dia(&e, en(administrador(), 1)).await.unwrap();
    assert_eq!(ids_del_dia(&uno), [1, 3]);
    assert_eq!((uno.conteos.todos, uno.conteos.por_pasar_a_dropi), (2, 1));
    assert_eq!(
        (uno.hoy_resultados.confirmados, uno.hoy_resultados.cancelados),
        (0, 1)
    );
    assert_eq!(
        (uno.progreso.hechos, uno.progreso.total),
        (1, 3),
        "su ruta más lo suyo marcado hoy"
    );
    let dos = dia(&e, en(confirmador(DALIA), 2)).await.unwrap();
    assert_eq!(ids_del_dia(&dos), [2]);
    assert_eq!(dos.hoy_resultados.confirmados, 1);
    assert_eq!((dos.progreso.hechos, dos.progreso.total), (1, 2));
    let dalia_en_uno = dia(&e, en(confirmador(DALIA), 1)).await.unwrap();
    assert_eq!(
        dalia_en_uno.hoy_resultados.total(),
        0,
        "lo de Dalia hoy es de la otra tienda"
    );

    assert_eq!(por_pasar(&e, administrador()).await, [5, 4]);
    assert_eq!(por_pasar(&e, en(administrador(), 2)).await, [4]);
    assert_eq!(por_pasar(&e, en(confirmador(EVA), 1)).await, [5]);

    // El reparto cuenta y reparte solo lo de la tienda; las cuentas salen todas (para las carteras).
    let vista = e.casos.reparto(&en(administrador(), 2)).await.unwrap();
    assert_eq!((vista.libres, vista.repartidos), (1, 0));
    assert_eq!(vista.cuentas.len(), 2);
    let repartido = e.casos.repartir(&en(administrador(), 2), IP).await.unwrap();
    assert_eq!(repartido.repartidos, 1);
    assert!(e.doble.asignacion(2).is_some());
    assert!(e.doble.asignacion(1).is_none() && e.doble.asignacion(3).is_none());
    e.casos.repartir(&administrador(), IP).await.unwrap();
    assert_eq!(
        e.casos.quitar_reparto(&en(administrador(), 1), IP).await.unwrap(),
        2
    );
    assert!(
        e.doble.asignacion(2).is_some(),
        "lo de la otra tienda sigue repartido"
    );
    let auditadas: Vec<serde_json::Value> = e
        .auditoria
        .entradas()
        .iter()
        .map(|a| a.despues.clone().or(a.antes.clone()).unwrap()["tienda"].clone())
        .collect();
    assert_eq!(
        auditadas,
        [
            serde_json::json!(2),
            serde_json::Value::Null,
            serde_json::json!(1)
        ]
    );

    // «Novedades y oficina».
    en_grupo(&e, 6, "novedad", 5);
    en_grupo(&e, 7, "novedad", 5);
    e.doble
        .datos()
        .pedidos
        .iter_mut()
        .find(|p| p.id == 7)
        .unwrap()
        .fuente = 2;
    let consulta = || ConsultaSeguimiento {
        proceso: Proceso::Novedad,
        texto: String::new(),
    };
    let s = e
        .casos
        .seguimiento(&en(seguidor(DALIA), 2), consulta())
        .await
        .unwrap();
    let ids: Vec<i64> = s.pedidos.iter().map(|p| p.pedido.id).collect();
    assert_eq!(ids, [7]);
    assert_eq!(s.novedades.por_seguir, 1);
    let s = e.casos.seguimiento(&seguidor(DALIA), consulta()).await.unwrap();
    assert_eq!(s.pedidos.len(), 2);
}

#[tokio::test]
async fn la_cartera_se_valida_se_audita_y_no_pisa_el_cambio_de_otro() {
    let e = entorno();
    e.doble.con_pedido_de(1, 1);
    let version = e.casos.reparto(&administrador()).await.unwrap().version;
    let escrita = |paises: &[&str], cuentas: &[i64], version: &str| CarteraEscrita {
        paises: paises.iter().map(|p| (*p).to_owned()).collect(),
        cuentas: cuentas.to_vec(),
        version: version.to_owned(),
    };
    assert!(matches!(
        e.casos
            .guardar_cartera(&confirmador(DALIA), EVA, escrita(&["GT"], &[], &version), IP)
            .await,
        Err(ErrorGestion::SinPermiso)
    ));
    for (persona, paises, cuentas) in [
        (ADMIN, vec!["GT"], vec![]),
        (EVA, vec!["PE"], vec![]),
        (EVA, vec![], vec![99]),
    ] {
        let error = e
            .casos
            .guardar_cartera(
                &administrador(),
                persona,
                escrita(&paises, &cuentas, &version),
                IP,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(error, ErrorGestion::Datos(_)),
            "{persona:?} {paises:?} {cuentas:?}"
        );
    }

    // La cuenta 2 es de Guatemala, que ya tiene entera: sobra.
    e.casos
        .guardar_cartera(&administrador(), EVA, escrita(&["gt"], &[1, 2], &version), IP)
        .await
        .unwrap();
    let vista = e.casos.reparto(&administrador()).await.unwrap();
    let eva = vista.personas.iter().find(|p| p.usuario == EVA).unwrap();
    assert_eq!(
        (
            eva.cartera.paises.iter().map(String::as_str).collect::<Vec<_>>(),
            eva.cartera.cuentas.iter().copied().collect::<Vec<_>>()
        ),
        (vec!["GT"], vec![1])
    );
    assert_eq!(eva.atiende, [1, 2]);
    assert_eq!(e.auditoria.acciones(), ["cartera.cambiada"]);
    let entrada = &e.auditoria.entradas()[0];
    assert_eq!(
        entrada.despues,
        Some(serde_json::json!({ "paises": ["GT"], "cuentas": [1] }))
    );
    assert_eq!(e.notificaciones.temas(), ["gestion"]);

    // Con la versión de antes, no pisa el cambio.
    assert!(matches!(
        e.casos
            .guardar_cartera(&administrador(), DALIA, escrita(&["CO"], &[], &version), IP)
            .await,
        Err(ErrorGestion::Cambiado)
    ));
    // Vaciarla: vuelve a atender lo que nadie tiene.
    e.casos
        .guardar_cartera(&administrador(), EVA, escrita(&[], &[], &vista.version), IP)
        .await
        .unwrap();
    assert!(
        e.casos
            .reparto(&administrador())
            .await
            .unwrap()
            .personas
            .iter()
            .all(|p| p.cartera.vacia())
    );
}

// ---------------------------------------------------------------------------------------------------
// GES-18 y GES-19 · Seguimiento de novedades y oficina
// ---------------------------------------------------------------------------------------------------

/// Quien sigue novedades y oficinas (sin confirmar pedidos).
fn seguidor(usuario: IdUsuario) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        EMPRESA,
        usuario,
        Rol::Confirmador,
        false,
        [Permiso::GestionarSeguimiento],
    )
}

fn seguimiento_escrito(
    proceso: Proceso,
    resultado: crate::dominio::seguimiento::ResultadoDeSeguimiento,
) -> super::seguimiento::SeguimientoEscrito {
    super::seguimiento::SeguimientoEscrito {
        proceso,
        resultado,
        programada_para: None,
        nota: Some("Dice que mañana está en la casa".into()),
    }
}

/// Un pedido que entró a `grupo` hace `horas`.
fn en_grupo(e: &Entorno, id: i64, grupo: &str, horas: i64) {
    let mut p = pedido(id, date(2026, 11, 28));
    p.grupo = grupo.into();
    p.novedad = Some("No contesta Cliente".into());
    e.doble.con_pedido(p);
    e.doble.datos().salidas.push(Salida {
        historial: 500 + id,
        pedido: id,
        grupo: grupo.into(),
        ocurrido_en: hace(horas),
    });
}

#[tokio::test]
async fn el_seguimiento_lista_novedades_y_oficinas_en_su_turno() {
    use super::seguimiento::ConsultaSeguimiento;
    use crate::dominio::seguimiento::{ResultadoDeSeguimiento as R, Turno};

    let e = entorno();
    en_grupo(&e, 1, "novedad", 50);
    en_grupo(&e, 2, "novedad", 2);
    en_grupo(&e, 3, "en_oficina", 30);
    e.doble.con_pedido(pedido(4, HOY));
    let consulta = |proceso| ConsultaSeguimiento {
        proceso,
        texto: String::new(),
    };
    let ids =
        |s: &super::seguimiento::Seguimiento| -> Vec<i64> { s.pedidos.iter().map(|p| p.pedido.id).collect() };

    let s = e
        .casos
        .seguimiento(&seguidor(DALIA), consulta(Proceso::Novedad))
        .await
        .unwrap();
    assert_eq!(ids(&s), [1, 2], "el que lleva más tiempo en novedad primero");
    assert_eq!((s.novedades.por_seguir, s.en_oficina.por_seguir), (2, 1));
    assert_eq!(s.pedidos[0].color.1, 2, "entró antier: día 3");
    assert_eq!(s.pedidos[1].color.1, 0, "entró hoy: día 1");
    assert!(s.vista.clientes && s.vista.valores, "quien sigue llama y cobra");

    // Contactado deja el pedido al final de lo de hoy; solucionado lo cierra hasta que Dropi lo saque.
    let r = e
        .casos
        .registrar_seguimiento(
            &seguidor(DALIA),
            1,
            seguimiento_escrito(Proceso::Novedad, R::Contactado),
        )
        .await
        .unwrap();
    assert_eq!(r.turno, Turno::SeguidoHoy);
    assert_eq!(e.notificaciones.temas(), ["gestion"]);
    let s = e
        .casos
        .seguimiento(&seguidor(EVA), consulta(Proceso::Novedad))
        .await
        .unwrap();
    assert_eq!(ids(&s), [2, 1]);
    let solucionado = e
        .casos
        .registrar_seguimiento(
            &seguidor(EVA),
            2,
            seguimiento_escrito(Proceso::Novedad, R::Solucionado),
        )
        .await
        .unwrap();
    assert_eq!(solucionado.turno, Turno::Cerrado);
    let s = e
        .casos
        .seguimiento(&seguidor(EVA), consulta(Proceso::Novedad))
        .await
        .unwrap();
    assert_eq!(ids(&s), [1, 2]);
    assert_eq!(
        (
            s.novedades.por_seguir,
            s.novedades.seguidos_hoy,
            s.novedades.cerrados
        ),
        (0, 1, 1)
    );

    // Buscar por la novedad o la guía.
    let s = e
        .casos
        .seguimiento(
            &seguidor(DALIA),
            ConsultaSeguimiento {
                proceso: Proceso::Oficina,
                texto: "no contesta".into(),
            },
        )
        .await
        .unwrap();
    assert!(s.pedidos.is_empty(), "en oficina la novedad ya no cuenta");
    let s = e
        .casos
        .seguimiento(
            &seguidor(DALIA),
            ConsultaSeguimiento {
                proceso: Proceso::Novedad,
                texto: "NO CONTESTA".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(ids(&s), [1, 2]);

    // Cada proceso con sus resultados y solo si sigue en su grupo.
    assert!(matches!(
        e.casos
            .registrar_seguimiento(
                &seguidor(DALIA),
                3,
                seguimiento_escrito(Proceso::Novedad, R::Contactado)
            )
            .await,
        Err(ErrorGestion::PedidoSinSeguimiento("novedad"))
    ));
    let Err(ErrorGestion::Datos(errores)) = e
        .casos
        .registrar_seguimiento(
            &seguidor(DALIA),
            3,
            seguimiento_escrito(Proceso::Oficina, R::Solucionado),
        )
        .await
    else {
        panic!("solucionado no es de oficina");
    };
    assert_eq!(errores[0].campo, "resultado");
    assert!(matches!(
        e.casos
            .registrar_seguimiento(
                &seguidor(DALIA),
                4,
                seguimiento_escrito(Proceso::Novedad, R::Contactado)
            )
            .await,
        Err(ErrorGestion::PedidoSinSeguimiento(_))
    ));
    assert!(matches!(
        e.casos
            .seguimiento(&confirmador(DALIA), consulta(Proceso::Novedad))
            .await,
        Err(ErrorGestion::SinPermiso)
    ));

    // Se anula como cualquier gestión: la de otra, solo un administrador. La auditoría no guarda la nota.
    let id = solucionado.gestion.id;
    assert!(matches!(
        e.casos.anular_gestion(&seguidor(DALIA), id, IP).await,
        Err(ErrorGestion::Ajena)
    ));
    e.casos.anular_gestion(&seguidor(EVA), id, IP).await.unwrap();
    assert_eq!(e.auditoria.acciones(), ["gestion.anulada"]);
    let antes = e.auditoria.entradas()[0].antes.clone().unwrap();
    assert_eq!(antes["proceso"], "novedad");
    assert_eq!(antes["resultado"], "solucionado");
    assert!(antes.get("nota").is_none());
    assert!(matches!(
        e.casos.anular_gestion(&seguidor(EVA), id, IP).await,
        Err(ErrorGestion::GestionNoEncontrada)
    ));
}

#[tokio::test]
async fn la_ficha_trae_el_seguimiento_y_el_whatsapp_de_oficina_lleva_la_oficina_elegida() {
    use crate::dominio::seguimiento::{ResultadoDeSeguimiento as R, Turno};

    let e = entorno();
    en_grupo(&e, 3, "en_oficina", 30);
    {
        let mut d = e.doble.datos();
        d.oficinas = vec![
            OficinaSugerida {
                id: 7,
                direccion: "Carrera 50 # 50-10".into(),
                ciudad: "MEDELLÍN".into(),
                departamento: "ANTIOQUIA".into(),
                transportadora: Some("Coordinadora".into()),
                del_pedido: true,
                nota: None,
            },
            OficinaSugerida {
                id: 8,
                direccion: "Calle 30 # 65-20".into(),
                ciudad: "MEDELLÍN".into(),
                departamento: "ANTIOQUIA".into(),
                transportadora: None,
                del_pedido: false,
                nota: Some("Cierra a las 5".into()),
            },
        ];
        let plantilla = |id, para_aviso, mensaje: &str| Plantilla {
            id,
            nombre: format!("Oficina {id}"),
            para_aviso,
            con_anticipo: None,
            productos: Vec::new(),
            mensaje: mensaje.into(),
            datos: vec!["oficina".into()],
        };
        d.plantillas_de.insert(
            Proceso::Oficina,
            vec![
                plantilla(21, Some(1), "Hola {nombre}, tu pedido te espera en {oficina}"),
                plantilla(22, Some(2), "Último aviso: {oficina}"),
            ],
        );
    }
    e.casos
        .registrar_seguimiento(
            &seguidor(DALIA),
            3,
            seguimiento_escrito(Proceso::Oficina, R::Aviso1),
        )
        .await
        .unwrap();

    let f = e.casos.ficha(&seguidor(DALIA), 3).await.unwrap();
    let seguimiento = f.seguimiento.as_ref().unwrap();
    assert_eq!(seguimiento.proceso, Proceso::Oficina);
    assert_eq!(seguimiento.estado.aviso, 1);
    assert_eq!(seguimiento.turno, Turno::SeguidoHoy);
    assert!(f.se_puede_seguir);
    assert!(!f.se_puede_gestionar, "no está pendiente");
    assert_eq!(f.oficinas.len(), 2);
    assert!(
        f.linea_de_tiempo
            .iter()
            .any(|s| matches!(s, super::ficha::Suceso::Seguimiento(g) if g.resultado == R::Aviso1))
    );
    // Quien solo confirma ve la ficha pero no la sigue.
    assert!(!e.casos.ficha(&confirmador(EVA), 3).await.unwrap().se_puede_seguir);

    let oficina = |aviso, oficina| ConsultaWhatsApp {
        aviso,
        anticipo: None,
        proceso: Some(Proceso::Oficina),
        oficina,
    };
    let w = e
        .casos
        .whatsapp(&seguidor(DALIA), 3, oficina(Some(2), Some(8)))
        .await
        .unwrap();
    assert_eq!(w.sugerida, Some(22), "la del aviso que va a guardar");
    assert_eq!(w.oficina, Some(8));
    assert_eq!(w.oficinas.len(), 2, "para elegir otra");
    assert_eq!(
        w.mensajes[0].texto,
        "Hola Laura, tu pedido te espera en Calle 30 # 65-20"
    );
    let dato = w.datos.iter().find(|d| d.clave == "oficina").unwrap();
    assert_eq!(dato.valor, "Calle 30 # 65-20");
    assert!(
        w.datos.iter().all(|d| d.clave != "novedad"),
        "la novedad no es de oficina"
    );
    // Sin elegir, la primera de la ciudad (la de su transportadora).
    let w = e
        .casos
        .whatsapp(&seguidor(DALIA), 3, oficina(None, None))
        .await
        .unwrap();
    assert!(w.mensajes[1].texto.ends_with("Carrera 50 # 50-10"));
    assert_eq!(w.oficina, Some(w.oficinas[0].id));
    assert_eq!(w.sugerida, Some(21), "va en el aviso 1");
    let Err(ErrorGestion::Datos(errores)) = e
        .casos
        .whatsapp(&seguidor(DALIA), 3, oficina(None, Some(99)))
        .await
    else {
        panic!("una oficina de otra ciudad no sirve");
    };
    assert_eq!(errores[0].campo, "oficina");
    // Las de confirmación siguen pidiendo gestionar pedidos.
    assert!(matches!(
        e.casos
            .whatsapp(&seguidor(DALIA), 3, ConsultaWhatsApp::confirmacion(None, None))
            .await,
        Err(ErrorGestion::SinPermiso)
    ));
}

#[tokio::test]
async fn la_ficha_trae_la_transportadora_recomendada_y_avisa_si_dropi_tiene_otra() {
    let e = entorno();
    // Pendiente en Medellín con 2 cremas (producto 5); en Dropi va con Coordinadora, sin reconocer.
    e.doble.con_pedido(pedido(1, HOY));
    let f = e.casos.ficha(&confirmador(DALIA), 1).await.unwrap();
    assert_eq!(f.recomendada, None, "la empresa no recomienda nada en Medellín");

    let tcc = Recomendada {
        transportadora: TransportadoraRecomendada {
            id: 2,
            nombre: "TCC".into(),
        },
        alterna: None,
        nota: Some("Bodega en Itagüí".into()),
    };
    e.doble.datos().recomendacion = Some(RecomendacionDeLaCiudad {
        ciudad: "Medellín".into(),
        de_la_ciudad: Some(tcc.clone()),
        por_producto: Vec::new(),
    });
    let f = e.casos.ficha(&confirmador(DALIA), 1).await.unwrap();
    let r = f.recomendada.unwrap();
    assert_eq!(r.ciudad, "Medellín");
    assert_eq!(r.lineas, [(None, tcc)]);
    assert!(r.otra_en_dropi, "en Dropi va con Coordinadora");

    // Si Medellín solo tiene la de otros productos, para este pedido no recomienda nada.
    e.doble.datos().recomendacion = Some(RecomendacionDeLaCiudad {
        ciudad: "Medellín".into(),
        de_la_ciudad: None,
        por_producto: Vec::new(),
    });
    let f = e.casos.ficha(&confirmador(DALIA), 1).await.unwrap();
    assert_eq!(f.recomendada, None);
}
