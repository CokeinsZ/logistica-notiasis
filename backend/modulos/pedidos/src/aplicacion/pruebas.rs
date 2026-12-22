//! Casos de uso con dobles en memoria: permisos, datos del cliente y valores según permiso, límites de la
//! búsqueda, páginas de las listas, la exportación y su auditoría, grupos de los estados con concurrencia,
//! auditoría y avisos en vivo. Lo que resuelve la base (la búsqueda por partes, los filtros de las listas, la
//! RLS, que los pedidos pasen al grupo nuevo) lo prueba `crates/app/tests/pedidos.rs`.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::Timestamp;
use jiff::civil::date;
use notificaciones::api::NotificacionesEnMemoria;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, SinTransaccion};

use super::puertos::*;
use super::{CasosDeUso, ErrorPedidos, Formato, LIMITE_BUSQUEDA, LIMITE_EXPORTACION, LIMITE_LISTA};
use crate::dominio::Grupo;
use crate::dominio::novedades::MotivoValido;

// ---------------------------------------------------------------------------------------------------
// Dobles
// ---------------------------------------------------------------------------------------------------

/// Pedidos y estados en memoria, por empresa. La búsqueda devuelve todos los pedidos de la empresa (lo que
/// coincide lo decide la base) y recuerda qué se le pidió. Las listas filtran por grupos y días (el texto lo
/// decide la base) y recuerdan su filtro; `contar_como` hace creer que hay esos pedidos.
#[derive(Debug, Default)]
struct Memoria {
    pedidos: Vec<(IdEmpresa, FichaPedido)>,
    estados: Mutex<Vec<(IdEmpresa, EstadoExterno)>>,
    sin_catalogo: Vec<(IdEmpresa, ProductoSinCatalogo)>,
    busquedas: Mutex<Vec<(String, u32)>>,
    /// La tienda que se pidió en cada búsqueda y en cada lista de productos sin catálogo (lo filtra la base).
    tiendas_pedidas: Mutex<Vec<Option<i64>>>,
    listas: Mutex<Vec<(FiltroDeLista, Option<Cursor>, u32)>>,
    conteos: Mutex<u32>,
    contar_como: Mutex<Option<u32>>,
}

impl Memoria {
    /// Los pedidos de la lista, del más nuevo al más viejo.
    fn de_la_lista(&self, empresa: IdEmpresa, filtro: &FiltroDeLista) -> Vec<PedidoResumen> {
        let mut pedidos: Vec<PedidoResumen> = self
            .pedidos
            .iter()
            .filter(|(e, f)| {
                let p = &f.pedido;
                *e == empresa
                    && (filtro.grupos.is_empty() || filtro.grupos.contains(&p.grupo))
                    && filtro.desde.is_none_or(|d| p.fecha >= d)
                    && filtro.hasta.is_none_or(|h| p.fecha <= h)
            })
            .map(|(_, f)| f.pedido.clone())
            .collect();
        pedidos.sort_by_key(|p| std::cmp::Reverse((p.creado_en, p.id)));
        pedidos
    }
}

#[async_trait]
impl RepositorioPedidos<()> for Memoria {
    async fn buscar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        texto: &str,
        tienda: Option<i64>,
        limite: u32,
    ) -> Result<Vec<PedidoResumen>, ErrorPersistencia> {
        self.busquedas.lock().unwrap().push((texto.to_owned(), limite));
        self.tiendas_pedidas.lock().unwrap().push(tienda);
        Ok(self
            .pedidos
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, f)| f.pedido.clone())
            .take(limite as usize)
            .collect())
    }

    async fn listar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        filtro: &FiltroDeLista,
        despues_de: Option<Cursor>,
        limite: u32,
    ) -> Result<Vec<PedidoResumen>, ErrorPersistencia> {
        self.listas
            .lock()
            .unwrap()
            .push((filtro.clone(), despues_de, limite));
        Ok(self
            .de_la_lista(empresa, filtro)
            .into_iter()
            .filter(|p| despues_de.is_none_or(|c| (p.creado_en, p.id) < (c.creado_en, c.id)))
            .take(limite as usize)
            .collect())
    }

    async fn contar(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        filtro: &FiltroDeLista,
    ) -> Result<u32, ErrorPersistencia> {
        *self.conteos.lock().unwrap() += 1;
        let reales = u32::try_from(self.de_la_lista(empresa, filtro).len()).unwrap();
        Ok(self.contar_como.lock().unwrap().unwrap_or(reales))
    }

    async fn tiendas(&self, _: &mut (), empresa: IdEmpresa) -> Result<Vec<Tienda>, ErrorPersistencia> {
        Ok(if empresa == IdEmpresa::nuevo(1) {
            vec![
                Tienda {
                    id: 10,
                    nombre: "Tienda principal".into(),
                    pais: "CO".into(),
                },
                Tienda {
                    id: 11,
                    nombre: "Tienda Guatemala".into(),
                    pais: "GT".into(),
                },
            ]
        } else {
            Vec::new()
        })
    }

    async fn zona(&self, _: &mut (), _: IdEmpresa) -> Result<jiff::tz::TimeZone, ErrorPersistencia> {
        Ok(nucleo::ZONA_HORARIA.clone())
    }

    async fn ficha(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<FichaPedido>, ErrorPersistencia> {
        Ok(self
            .pedidos
            .iter()
            .find(|(e, f)| *e == empresa && f.pedido.id == id)
            .map(|(_, f)| f.clone()))
    }

    async fn historial_del_cliente(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        cliente: i64,
        excepto: i64,
        limite: u32,
    ) -> Result<HistorialDelCliente, ErrorPersistencia> {
        let suyos: Vec<&FichaPedido> = self
            .pedidos
            .iter()
            .filter(|(e, f)| *e == empresa && f.cliente_id == Some(cliente))
            .map(|(_, f)| f)
            .collect();
        Ok(HistorialDelCliente {
            pedidos: u32::try_from(suyos.len()).unwrap(),
            por_grupo: vec![(Grupo::PendienteConfirmacion, u32::try_from(suyos.len()).unwrap())],
            otros: suyos
                .iter()
                .filter(|f| f.pedido.id != excepto)
                .map(|f| f.pedido.clone())
                .take(limite as usize)
                .collect(),
        })
    }

    async fn estados(&self, _: &mut (), empresa: IdEmpresa) -> Result<Vec<EstadoExterno>, ErrorPersistencia> {
        Ok(self
            .estados
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, x)| x.clone())
            .collect())
    }

    async fn estado(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<EstadoExterno>, ErrorPersistencia> {
        Ok(self
            .estados
            .lock()
            .unwrap()
            .iter()
            .find(|(e, x)| *e == empresa && x.id == id)
            .map(|(_, x)| x.clone()))
    }

    async fn asignar_grupo(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        grupo: Option<Grupo>,
        _: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let mut estados = self.estados.lock().unwrap();
        let Some((_, estado)) = estados
            .iter_mut()
            .find(|(e, x)| *e == empresa && x.id == id && x.version == version)
        else {
            return Ok(false);
        };
        estado.grupo_asignado = grupo;
        estado.version += 1;
        Ok(true)
    }

    async fn productos_sin_catalogo(
        &self,
        _: &mut (),
        empresa: IdEmpresa,
        tienda: Option<i64>,
    ) -> Result<Vec<ProductoSinCatalogo>, ErrorPersistencia> {
        self.tiendas_pedidas.lock().unwrap().push(tienda);
        Ok(self
            .sin_catalogo
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, p)| p.clone())
            .collect())
    }
}

fn momento(texto: &str) -> Timestamp {
    texto.parse().unwrap()
}

fn pedido(id: i64) -> FichaPedido {
    FichaPedido {
        pedido: PedidoResumen {
            id,
            id_externo: 80_000_000 + id,
            fuente: "Tienda principal".into(),
            creado_en: momento("2026-12-01T15:00:00Z"),
            fecha: date(2026, 12, 1),
            estado: "PENDIENTE CONFIRMACION".into(),
            grupo: Grupo::PendienteConfirmacion,
            departamento: "Antioquia".into(),
            ciudad: "Medellín".into(),
            transportadora: "Coordinadora".into(),
            guia: None,
            productos: "2 x Crema".into(),
            unidades: 2,
            cliente: Some(DatosDelCliente {
                nombre: "Ana Pérez".into(),
                telefono: "3001234567".into(),
                direccion: "Calle 1 # 2-3".into(),
                notas: Some("Llamar en la tarde".into()),
            }),
            valores: Some(Valores {
                moneda: "COP".into(),
                total: 99_000,
                flete: 0,
            }),
        },
        cliente_id: Some(1),
        tienda: Some("Mi tienda".into()),
        actualizado_en_origen: None,
        sincronizado_en: momento("2026-12-01T15:05:00Z"),
        retirado: false,
        lineas: vec![LineaDelPedido {
            nombre: "Crema".into(),
            cantidad: 2,
            producto_id_externo: Some(555),
            producto: None,
        }],
        historial: vec![CambioDeGrupo {
            estado: "PENDIENTE CONFIRMACION".into(),
            grupo: Grupo::PendienteConfirmacion,
            grupo_anterior: None,
            ocurrido_en: momento("2026-12-01T15:00:00Z"),
        }],
        historial_del_cliente: None,
    }
}

fn estado(id: i64, nombre: &str, sugerido: Grupo) -> EstadoExterno {
    EstadoExterno {
        id,
        pais: "CO".into(),
        nombre: nombre.into(),
        grupo_sugerido: sugerido,
        grupo_asignado: None,
        pedidos: 3,
        visto_primera_vez_en: momento("2026-12-01T15:00:00Z"),
        version: 1,
    }
}

/// NOV-01 · Los motivos de novedad en memoria (de la empresa 1). Cuenta cuántas veces se reclasificó; el nombre repetido
/// lo rechaza como la base.
#[derive(Debug, Default)]
struct Motivos {
    motivos: Mutex<Vec<MotivoDeNovedad>>,
    reclasificaciones: Mutex<u32>,
    textos: Vec<TextoSinMotivo>,
}

#[async_trait]
impl RepositorioMotivosDeNovedad<()> for Motivos {
    async fn motivos(&self, _: &mut (), _: IdEmpresa) -> Result<Vec<MotivoDeNovedad>, ErrorPersistencia> {
        let mut m = self.motivos.lock().unwrap().clone();
        m.sort_by_key(|x| (x.orden, x.id));
        Ok(m)
    }

    async fn motivo(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
    ) -> Result<Option<MotivoDeNovedad>, ErrorPersistencia> {
        Ok(self.motivos.lock().unwrap().iter().find(|m| m.id == id).cloned())
    }

    async fn crear(&self, _: &mut (), _: IdEmpresa, motivo: &MotivoValido) -> Result<i64, ErrorPersistencia> {
        let mut motivos = self.motivos.lock().unwrap();
        if motivos
            .iter()
            .any(|m| m.nombre.to_lowercase() == motivo.nombre.to_lowercase())
        {
            return Err(ErrorPersistencia::Duplicado {
                restriccion: "motivo_novedad_nombre_uk".into(),
            });
        }
        let id = motivos.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        let orden = motivos.iter().map(|m| m.orden).max().unwrap_or(0) + 1;
        motivos.push(MotivoDeNovedad {
            id,
            nombre: motivo.nombre.clone(),
            palabras: motivo.palabras.clone(),
            orden,
            version: 1,
            novedades: 0,
        });
        Ok(id)
    }

    async fn actualizar(
        &self,
        _: &mut (),
        _: IdEmpresa,
        id: i64,
        version: i32,
        motivo: &MotivoValido,
    ) -> Result<bool, ErrorPersistencia> {
        let mut motivos = self.motivos.lock().unwrap();
        let Some(m) = motivos.iter_mut().find(|m| m.id == id && m.version == version) else {
            return Ok(false);
        };
        m.nombre = motivo.nombre.clone();
        m.palabras = motivo.palabras.clone();
        m.version += 1;
        Ok(true)
    }

    async fn borrar(&self, _: &mut (), _: IdEmpresa, id: i64) -> Result<bool, ErrorPersistencia> {
        let mut motivos = self.motivos.lock().unwrap();
        let antes = motivos.len();
        motivos.retain(|m| m.id != id);
        Ok(motivos.len() < antes)
    }

    async fn ordenar(&self, _: &mut (), _: IdEmpresa, ids: &[i64]) -> Result<bool, ErrorPersistencia> {
        let mut motivos = self.motivos.lock().unwrap();
        let mut actuales: Vec<i64> = motivos.iter().map(|m| m.id).collect();
        let mut nuevos = ids.to_vec();
        actuales.sort_unstable();
        nuevos.sort_unstable();
        if actuales != nuevos {
            return Ok(false);
        }
        for m in motivos.iter_mut() {
            let posicion = ids.iter().position(|id| *id == m.id).unwrap();
            m.orden = i16::try_from(posicion + 1).unwrap();
        }
        Ok(true)
    }

    async fn reclasificar(&self, _: &mut (), _: IdEmpresa) -> Result<(), ErrorPersistencia> {
        *self.reclasificaciones.lock().unwrap() += 1;
        Ok(())
    }

    async fn textos_sin_motivo(
        &self,
        _: &mut (),
        _: IdEmpresa,
        limite: u32,
    ) -> Result<Vec<TextoSinMotivo>, ErrorPersistencia> {
        Ok(self.textos.iter().take(limite as usize).cloned().collect())
    }
}

struct Entorno {
    casos: CasosDeUso<()>,
    memoria: Arc<Memoria>,
    motivos: Arc<Motivos>,
    auditoria: Arc<AuditoriaEnMemoria>,
    notificaciones: Arc<NotificacionesEnMemoria>,
}

/// La empresa 1 tiene los pedidos `1..=pedidos` y dos estados; la empresa 2, el pedido 900 y el estado 90.
fn entorno_con(pedidos: i64) -> Entorno {
    let empresa = IdEmpresa::nuevo(1);
    let otra = IdEmpresa::nuevo(2);
    let mut lista: Vec<(IdEmpresa, FichaPedido)> = (1..=pedidos).map(|id| (empresa, pedido(id))).collect();
    lista.push((otra, pedido(900)));
    let memoria = Arc::new(Memoria {
        pedidos: lista,
        estados: Mutex::new(vec![
            (
                empresa,
                estado(10, "PENDIENTE CONFIRMACION", Grupo::PendienteConfirmacion),
            ),
            (empresa, estado(11, "EN BODEGA DROPI", Grupo::PorDespachar)),
            (otra, estado(90, "ENTREGADO", Grupo::Entregado)),
        ]),
        sin_catalogo: vec![
            (
                empresa,
                ProductoSinCatalogo {
                    pais: "CO".into(),
                    producto_id_externo: Some(555),
                    nombre: "Crema".into(),
                    pedidos: 4,
                    ultimo_pedido_en: momento("2026-12-01T15:00:00Z"),
                },
            ),
            (
                otra,
                ProductoSinCatalogo {
                    pais: "GT".into(),
                    producto_id_externo: None,
                    nombre: "Jabón".into(),
                    pedidos: 1,
                    ultimo_pedido_en: momento("2026-12-01T15:00:00Z"),
                },
            ),
        ],
        busquedas: Mutex::default(),
        tiendas_pedidas: Mutex::default(),
        listas: Mutex::default(),
        conteos: Mutex::default(),
        contar_como: Mutex::default(),
    });
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let notificaciones = Arc::new(NotificacionesEnMemoria::default());
    let motivos = Arc::new(Motivos {
        textos: vec![TextoSinMotivo {
            texto: "Se visita, no se logra entrega".into(),
            novedades: 3,
        }],
        ..Motivos::default()
    });
    let casos = CasosDeUso {
        transacciones: Arc::new(SinTransaccion),
        repositorio: memoria.clone(),
        motivos: motivos.clone(),
        auditoria: auditoria.clone(),
        eventos: notificaciones.clone(),
    };
    Entorno {
        casos,
        memoria,
        motivos,
        auditoria,
        notificaciones,
    }
}

fn entorno() -> Entorno {
    entorno_con(3)
}

fn ip() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

fn administrador() -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(1),
        IdUsuario::nuevo(11),
        Rol::Administrador,
        true,
        [],
    )
}

fn confirmador(permisos: impl IntoIterator<Item = Permiso>) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(
        IdEmpresa::nuevo(1),
        IdUsuario::nuevo(20),
        Rol::Confirmador,
        false,
        permisos,
    )
}

/// Un confirmador con todo lo que se le puede marcar.
fn confirmador_con_todo() -> ActorDeEmpresa {
    confirmador(Permiso::TODOS.iter().copied())
}

fn campos(error: &ErrorPedidos) -> Vec<String> {
    match error {
        ErrorPedidos::Datos(errores) => errores.iter().map(|e| e.campo.clone()).collect(),
        otro => panic!("se esperaban errores de datos: {otro:?}"),
    }
}

// ---------------------------------------------------------------------------------------------------
// Búsqueda y ficha
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn ver_pedidos_pide_ver_pedidos_o_gestionar_pedidos() {
    let e = entorno();
    let sin_permiso = confirmador([
        Permiso::VerClientes,
        Permiso::VerValores,
        Permiso::GestionarProductos,
    ]);
    assert!(matches!(
        e.casos.buscar(&sin_permiso, "crema").await,
        Err(ErrorPedidos::SinPermiso)
    ));
    assert!(matches!(
        e.casos.ficha(&sin_permiso, 1).await,
        Err(ErrorPedidos::SinPermiso)
    ));
    assert!(
        e.memoria.busquedas.lock().unwrap().is_empty(),
        "sin permiso no se consulta"
    );

    for permiso in [Permiso::VerPedidos, Permiso::GestionarPedidos] {
        let actor = confirmador([permiso]);
        assert_eq!(e.casos.buscar(&actor, "crema").await.unwrap().pedidos.len(), 3);
        assert_eq!(e.casos.ficha(&actor, 1).await.unwrap().pedido.id, 1);
    }
}

#[tokio::test]
async fn los_datos_del_cliente_y_los_valores_salen_solo_con_su_permiso() {
    let e = entorno();
    let casos = [
        (confirmador([Permiso::VerPedidos]), false, false),
        (
            confirmador([Permiso::VerPedidos, Permiso::VerClientes]),
            true,
            false,
        ),
        (
            confirmador([Permiso::GestionarPedidos, Permiso::VerValores]),
            false,
            true,
        ),
        (administrador(), true, true),
    ];
    for (actor, clientes, valores) in casos {
        let busqueda = e.casos.buscar(&actor, "crema").await.unwrap();
        let ficha = e.casos.ficha(&actor, 2).await.unwrap();
        for pedido in busqueda.pedidos.iter().chain([&ficha.pedido]) {
            assert_eq!(pedido.cliente.is_some(), clientes, "{actor:?}");
            assert_eq!(pedido.valores.is_some(), valores, "{actor:?}");
        }
        assert_eq!(
            ficha.lineas.len(),
            1,
            "las líneas y el historial no son datos del cliente"
        );
        assert_eq!(ficha.historial.len(), 1);
    }
}

#[tokio::test]
async fn los_demas_pedidos_del_cliente_salen_solo_con_ver_clientes() {
    let e = entorno();
    let ficha = e
        .casos
        .ficha(&confirmador([Permiso::VerPedidos, Permiso::VerClientes]), 2)
        .await
        .unwrap();
    let historial = ficha.historial_del_cliente.unwrap();
    assert_eq!(historial.pedidos, 3, "cuenta también el de la ficha");
    let otros: Vec<i64> = historial.otros.iter().map(|p| p.id).collect();
    assert_eq!(otros, [1, 3], "sin el de la ficha");
    assert!(
        historial.otros.iter().all(|p| p.valores.is_none()),
        "sin `ver_valores`, tampoco los montos de los demás"
    );

    let ficha = e
        .casos
        .ficha(&confirmador([Permiso::VerPedidos]), 2)
        .await
        .unwrap();
    assert_eq!(ficha.historial_del_cliente, None);
}

#[tokio::test]
async fn se_busca_con_3_a_100_letras_sin_los_espacios_de_los_lados() {
    let e = entorno();
    let actor = confirmador([Permiso::VerPedidos]);
    for texto in ["", "ab", "  ab   ", &"x".repeat(101)] {
        let error = e.casos.buscar(&actor, texto).await.unwrap_err();
        assert_eq!(campos(&error), ["q"], "{texto:?}");
    }
    assert!(e.memoria.busquedas.lock().unwrap().is_empty());

    e.casos.buscar(&actor, "  300 12  ").await.unwrap();
    e.casos.buscar(&actor, "ñañ").await.unwrap();
    e.casos.buscar(&actor, &"x".repeat(100)).await.unwrap();
    let busquedas = e.memoria.busquedas.lock().unwrap().clone();
    assert_eq!(busquedas[0], ("300 12".to_owned(), LIMITE_BUSQUEDA + 1));
    assert_eq!(busquedas[1].0, "ñañ", "se cuentan letras, no bytes");
}

#[tokio::test]
async fn la_busqueda_devuelve_hasta_100_y_dice_si_hay_mas() {
    let actor = confirmador([Permiso::VerPedidos]);

    let justos = entorno_con(100).casos.buscar(&actor, "crema").await.unwrap();
    assert_eq!(justos.pedidos.len(), 100);
    assert!(!justos.hay_mas);

    let de_mas = entorno_con(150).casos.buscar(&actor, "crema").await.unwrap();
    assert_eq!(de_mas.pedidos.len(), 100);
    assert!(de_mas.hay_mas);
}

#[tokio::test]
async fn un_pedido_de_otra_empresa_no_existe() {
    let e = entorno();
    let busqueda = e.casos.buscar(&administrador(), "crema").await.unwrap();
    assert!(busqueda.pedidos.iter().all(|p| p.id != 900));
    assert!(matches!(
        e.casos.ficha(&administrador(), 900).await,
        Err(ErrorPedidos::PedidoNoEncontrado)
    ));
}

// ---------------------------------------------------------------------------------------------------
// Estados y su grupo
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn los_estados_y_su_grupo_son_solo_de_los_administradores() {
    let e = entorno();
    let confirmador = confirmador_con_todo();
    assert!(matches!(
        e.casos.estados(&confirmador).await,
        Err(ErrorPedidos::SinPermiso)
    ));
    assert!(matches!(
        e.casos
            .asignar_grupo(&confirmador, 10, 1, Some(Grupo::Cancelado), ip())
            .await,
        Err(ErrorPedidos::SinPermiso)
    ));
    let nombres: Vec<String> = e
        .casos
        .estados(&administrador())
        .await
        .unwrap()
        .into_iter()
        .map(|x| x.nombre)
        .collect();
    assert_eq!(
        nombres,
        ["PENDIENTE CONFIRMACION", "EN BODEGA DROPI"],
        "solo los de la empresa"
    );
}

#[tokio::test]
async fn asignar_un_grupo_queda_en_la_auditoria_y_avisa_a_las_pantallas() {
    let e = entorno();
    let estado = e
        .casos
        .asignar_grupo(&administrador(), 11, 1, Some(Grupo::EnCamino), ip())
        .await
        .unwrap();
    assert_eq!(estado.grupo_asignado, Some(Grupo::EnCamino));
    assert_eq!(estado.grupo(), Grupo::EnCamino);
    assert_eq!(
        estado.grupo_sugerido,
        Grupo::PorDespachar,
        "el sugerido no cambia"
    );
    assert_eq!(estado.version, 2);

    let entradas = e.auditoria.entradas();
    assert_eq!(entradas.len(), 1);
    let entrada = &entradas[0];
    assert_eq!(entrada.accion, "estado.grupo_cambiado");
    assert_eq!(
        (entrada.entidad, entrada.entidad_id.as_str()),
        ("estado_externo", "11")
    );
    assert_eq!(entrada.empresa, Some(IdEmpresa::nuevo(1)));
    assert_eq!(entrada.usuario, Some(IdUsuario::nuevo(11)));
    assert_eq!(entrada.ip, Some(ip()));
    let antes = entrada.antes.as_ref().unwrap();
    let despues = entrada.despues.as_ref().unwrap();
    assert_eq!(antes["grupo_asignado"], serde_json::Value::Null);
    assert_eq!(despues["grupo_asignado"], "en_camino");
    assert_eq!(despues["grupo_sugerido"], "por_despachar");
    assert_eq!(despues["nombre"], "EN BODEGA DROPI");
    assert_eq!(e.notificaciones.temas(), ["pedidos"]);

    let de_vuelta = e
        .casos
        .asignar_grupo(&administrador(), 11, 2, None, ip())
        .await
        .unwrap();
    assert_eq!(de_vuelta.grupo_asignado, None, "vuelve al sugerido");
    assert_eq!(de_vuelta.grupo(), Grupo::PorDespachar);
    assert_eq!(e.auditoria.acciones().len(), 2);
}

#[tokio::test]
async fn asignar_con_una_version_vieja_no_cambia_nada() {
    let e = entorno();
    e.casos
        .asignar_grupo(&administrador(), 10, 1, Some(Grupo::Novedad), ip())
        .await
        .unwrap();
    let error = e
        .casos
        .asignar_grupo(&administrador(), 10, 1, Some(Grupo::Cancelado), ip())
        .await
        .unwrap_err();
    assert!(matches!(error, ErrorPedidos::Cambiado));
    let estados = e.casos.estados(&administrador()).await.unwrap();
    assert_eq!(estados[0].grupo_asignado, Some(Grupo::Novedad));
    assert_eq!(e.auditoria.acciones().len(), 1, "el intento fallido no se audita");
    assert_eq!(e.notificaciones.temas().len(), 1);
}

#[tokio::test]
async fn un_estado_de_otra_empresa_no_existe() {
    let e = entorno();
    for id in [90, 12_345] {
        assert!(matches!(
            e.casos
                .asignar_grupo(&administrador(), id, 1, Some(Grupo::Cancelado), ip())
                .await,
            Err(ErrorPedidos::EstadoNoEncontrado)
        ));
    }
    let otra = e.memoria.estados.lock().unwrap()[2].1.clone();
    assert_eq!(
        (otra.grupo_asignado, otra.version),
        (None, 1),
        "el de la otra empresa no cambió"
    );
    assert!(e.auditoria.acciones().is_empty());
}

// ---------------------------------------------------------------------------------------------------
// Productos sin catálogo
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn los_productos_sin_catalogo_son_para_quien_gestiona_productos() {
    let e = entorno();
    let sin_permiso = confirmador([Permiso::VerPedidos, Permiso::GestionarPedidos]);
    assert!(matches!(
        e.casos.productos_sin_catalogo(&sin_permiso).await,
        Err(ErrorPedidos::SinPermiso)
    ));
    let productos = e
        .casos
        .productos_sin_catalogo(&confirmador([Permiso::GestionarProductos]))
        .await
        .unwrap();
    assert_eq!(productos.len(), 1, "solo los de la empresa");
    assert_eq!(productos[0].nombre, "Crema");
}

// ---------------------------------------------------------------------------------------------------
// La tienda de trabajo
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn las_tiendas_las_ve_cualquier_miembro_y_las_consultas_llevan_la_de_trabajo() {
    let e = entorno();
    let sin_permisos = confirmador([]);
    let tiendas = e.casos.tiendas(&sin_permisos).await.unwrap();
    let nombres: Vec<&str> = tiendas.iter().map(|t| t.nombre.as_str()).collect();
    assert_eq!(nombres, ["Tienda principal", "Tienda Guatemala"]);

    // Con una tienda elegida, la búsqueda, la lista, la exportación y los productos sin catálogo la piden (la base
    // filtra); sin ella, todas.
    let en_una = confirmador_con_todo().con_tienda(Some(11));
    e.casos.buscar(&en_una, "ana").await.unwrap();
    e.casos.buscar(&confirmador_con_todo(), "ana").await.unwrap();
    e.casos.productos_sin_catalogo(&en_una).await.unwrap();
    assert_eq!(
        *e.memoria.tiendas_pedidas.lock().unwrap(),
        [Some(11), None, Some(11)]
    );

    // El filtro que llega del HTTP no trae tienda: la pone el caso de uso con la del actor.
    let mut con_otra = filtro(&[], None, None, "");
    con_otra.tienda = Some(99);
    e.casos.listar(&en_una, con_otra.clone(), None).await.unwrap();
    e.casos
        .listar(&confirmador_con_todo(), con_otra, None)
        .await
        .unwrap();
    let tiendas: Vec<Option<i64>> = e
        .memoria
        .listas
        .lock()
        .unwrap()
        .iter()
        .map(|(f, _, _)| f.tienda)
        .collect();
    assert_eq!(tiendas, [Some(11), None]);

    e.casos
        .exportar(&en_una, filtro(&[], None, None, ""), Formato::Csv, ip())
        .await
        .unwrap();
    let despues = e.auditoria.entradas()[0].despues.clone().unwrap();
    assert_eq!(
        despues["tienda"], 11,
        "la auditoría dice de qué tienda se descargó"
    );
}

// ---------------------------------------------------------------------------------------------------
// Listas (PED-10) y exportación (PED-11)
// ---------------------------------------------------------------------------------------------------

fn filtro(grupos: &[Grupo], desde: Option<&str>, hasta: Option<&str>, texto: &str) -> FiltroDeLista {
    FiltroDeLista {
        grupos: grupos.to_vec(),
        desde: desde.map(|d| d.parse().unwrap()),
        hasta: hasta.map(|h| h.parse().unwrap()),
        texto: Some(texto.to_owned()),
        tienda: None,
    }
}

#[tokio::test]
async fn la_lista_va_por_paginas_de_100_con_el_total_en_la_primera() {
    let e = entorno_con(250);
    let actor = confirmador([Permiso::VerPedidos]);
    let todos = filtro(&[], None, None, "");

    let primera = e.casos.listar(&actor, todos.clone(), None).await.unwrap();
    assert_eq!(primera.pedidos.len(), LIMITE_LISTA as usize);
    assert_eq!(primera.total, Some(250));
    // Todos se crearon a la misma hora: a igual hora, el de ID mayor primero.
    assert_eq!(primera.pedidos[0].id, 250);
    let cursor = primera.siguiente.unwrap();
    assert_eq!(cursor.id, 151, "sigue después del último de la página");

    let segunda = e.casos.listar(&actor, todos.clone(), Some(cursor)).await.unwrap();
    assert_eq!(segunda.total, None, "el total va solo en la primera");
    assert_eq!(segunda.pedidos.first().unwrap().id, 150);
    let tercera = e
        .casos
        .listar(&actor, todos.clone(), segunda.siguiente)
        .await
        .unwrap();
    let ids: Vec<i64> = tercera.pedidos.iter().map(|p| p.id).collect();
    assert_eq!(ids, (1..=50).rev().collect::<Vec<_>>());
    assert_eq!(tercera.siguiente, None, "era la última");
    assert_eq!(*e.memoria.conteos.lock().unwrap(), 1);
    assert!(
        e.memoria
            .listas
            .lock()
            .unwrap()
            .iter()
            .all(|(_, _, limite)| *limite == LIMITE_LISTA + 1),
        "pide uno más para saber si hay otra página"
    );

    // Sin permiso para los datos de los clientes ni los valores, no salen.
    assert!(
        primera
            .pedidos
            .iter()
            .all(|p| p.cliente.is_none() && p.valores.is_none())
    );
    let sin_permiso = confirmador([Permiso::VerClientes, Permiso::Exportar]);
    assert!(matches!(
        e.casos.listar(&sin_permiso, todos, None).await,
        Err(ErrorPedidos::SinPermiso)
    ));
}

#[tokio::test]
async fn si_la_lista_cabe_en_una_pagina_no_se_cuenta_aparte() {
    let e = entorno();
    let lista = e
        .casos
        .listar(
            &confirmador([Permiso::GestionarPedidos]),
            filtro(&[], None, None, ""),
            None,
        )
        .await
        .unwrap();
    assert_eq!(lista.total, Some(3));
    assert_eq!(lista.siguiente, None);
    assert_eq!(*e.memoria.conteos.lock().unwrap(), 0);
}

#[tokio::test]
async fn el_filtro_de_la_lista_se_revisa_antes_de_consultar() {
    let e = entorno();
    let actor = confirmador([Permiso::VerPedidos, Permiso::Exportar]);
    let casos = [
        (filtro(&[], None, None, "ab"), vec!["q"]),
        (
            filtro(&[], Some("2026-12-05"), Some("2026-12-01"), ""),
            vec!["desde"],
        ),
        (
            filtro(&[], Some("2026-12-05"), Some("2026-12-01"), &"x".repeat(101)),
            vec!["q", "desde"],
        ),
    ];
    for (f, esperados) in casos {
        let error = e.casos.listar(&actor, f.clone(), None).await.unwrap_err();
        assert_eq!(campos(&error), esperados, "{f:?}");
        let error = e.casos.exportar(&actor, f, Formato::Csv, ip()).await.unwrap_err();
        assert_eq!(campos(&error), esperados);
    }
    assert!(e.memoria.listas.lock().unwrap().is_empty());
    assert!(e.auditoria.acciones().is_empty());

    // El texto en blanco no filtra; el de la búsqueda va sin espacios a los lados; cada grupo una vez y en su
    // orden; un solo día vale.
    let f = filtro(
        &[Grupo::Entregado, Grupo::Cancelado, Grupo::Entregado],
        Some("2026-12-01"),
        Some("2026-12-01"),
        "   ",
    );
    e.casos.listar(&actor, f, None).await.unwrap();
    e.casos
        .listar(&actor, filtro(&[], None, None, "  ana  "), None)
        .await
        .unwrap();
    let listas = e.memoria.listas.lock().unwrap();
    assert_eq!(listas[0].0.texto, None);
    assert_eq!(listas[0].0.grupos, [Grupo::Cancelado, Grupo::Entregado]);
    assert_eq!(listas[1].0.texto.as_deref(), Some("ana"));
}

#[tokio::test]
async fn exportar_pide_exportar_y_ver_pedidos() {
    let e = entorno();
    let todos = filtro(&[], None, None, "");
    for actor in [
        confirmador([Permiso::VerPedidos, Permiso::VerClientes, Permiso::VerValores]),
        confirmador([Permiso::Exportar, Permiso::VerClientes]),
    ] {
        assert!(matches!(
            e.casos.exportar(&actor, todos.clone(), Formato::Xlsx, ip()).await,
            Err(ErrorPedidos::SinPermiso)
        ));
    }
    assert!(e.memoria.listas.lock().unwrap().is_empty());
    assert!(e.auditoria.acciones().is_empty());

    for actor in [
        confirmador([Permiso::VerPedidos, Permiso::Exportar]),
        confirmador([Permiso::GestionarPedidos, Permiso::Exportar]),
        administrador(),
    ] {
        let archivo = e
            .casos
            .exportar(&actor, todos.clone(), Formato::Xlsx, ip())
            .await
            .unwrap();
        assert_eq!(archivo.nombre, "pedidos.xlsx");
        assert_eq!(&archivo.contenido[..2], b"PK");
    }
}

#[tokio::test]
async fn la_exportacion_sale_segun_permiso_y_queda_en_la_auditoria_sin_datos_personales() {
    let e = entorno();
    let f = filtro(
        &[Grupo::PendienteConfirmacion],
        Some("2026-12-01"),
        Some("2026-12-05"),
        "ana pérez",
    );

    let archivo = e
        .casos
        .exportar(&administrador(), f.clone(), Formato::Csv, ip())
        .await
        .unwrap();
    assert_eq!(archivo.nombre, "pedidos_2026-12-01_a_2026-12-05.csv");
    let csv = String::from_utf8(archivo.contenido).unwrap();
    let lineas: Vec<&str> = csv.split("\r\n").collect();
    assert_eq!(
        lineas[0],
        "\u{feff}\"Pedido\";\"Fecha\";\"Cliente\";\"Teléfono\";\"Departamento\";\"Ciudad\";\"Dirección\";\"Producto\";\"Cantidad\";\"Valor\";\"Moneda\";\"Transportadora\";\"Guía\";\"Estado\";\"Notas\""
    );
    // 15:00 UTC son las 10:00 en Bogotá; del más nuevo al más viejo (a igual hora, por ID).
    assert_eq!(
        lineas[1],
        "\"80000003\";\"2026-12-01 10:00\";\"Ana Pérez\";\"3001234567\";\"Antioquia\";\"Medellín\";\"Calle 1 # 2-3\";\"2 x Crema\";\"2\";\"99000\";\"COP\";\"Coordinadora\";\"\";\"PENDIENTE CONFIRMACION\";\"Llamar en la tarde\""
    );
    assert_eq!(
        lineas.len(),
        5,
        "encabezados, 3 pedidos y el final de la última línea"
    );

    let entradas = e.auditoria.entradas();
    assert_eq!(entradas.len(), 1);
    let entrada = &entradas[0];
    assert_eq!(entrada.accion, "pedidos.exportados");
    assert_eq!(entrada.empresa, Some(IdEmpresa::nuevo(1)));
    assert_eq!(entrada.usuario, Some(IdUsuario::nuevo(11)));
    assert_eq!(entrada.ip, Some(ip()));
    assert_eq!(
        entrada.despues,
        Some(serde_json::json!({
            "formato": "csv",
            "grupos": ["pendiente_confirmacion"],
            "desde": "2026-12-01",
            "hasta": "2026-12-05",
            "con_texto": true,
            "tienda": null,
            "pedidos": 3,
            "con_datos_de_clientes": true,
            "con_valores": true,
        }))
    );
    assert!(
        !entrada.despues.as_ref().unwrap().to_string().contains("ana"),
        "el texto de la búsqueda puede ser un nombre o un celular: no va a la auditoría"
    );

    // Sin `ver_clientes` ni `ver_valores`, esas columnas van vacías.
    let archivo = e
        .casos
        .exportar(
            &confirmador([Permiso::VerPedidos, Permiso::Exportar]),
            f,
            Formato::Csv,
            ip(),
        )
        .await
        .unwrap();
    let csv = String::from_utf8(archivo.contenido).unwrap();
    assert_eq!(
        csv.split("\r\n").nth(1).unwrap(),
        "\"80000003\";\"2026-12-01 10:00\";\"\";\"\";\"Antioquia\";\"Medellín\";\"\";\"2 x Crema\";\"2\";\"\";\"\";\"Coordinadora\";\"\";\"PENDIENTE CONFIRMACION\";\"\""
    );
    let despues = e.auditoria.entradas()[1].despues.clone().unwrap();
    assert_eq!(despues["con_datos_de_clientes"], false);
    assert_eq!(despues["con_valores"], false);
}

#[tokio::test]
async fn no_se_exportan_mas_de_20000_pedidos() {
    let e = entorno();
    *e.memoria.contar_como.lock().unwrap() = Some(LIMITE_EXPORTACION + 1);
    let error = e
        .casos
        .exportar(&administrador(), filtro(&[], None, None, ""), Formato::Csv, ip())
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ErrorPedidos::DemasiadosPedidos {
            pedidos: 20_001,
            limite: 20_000
        }
    ));
    assert!(e.memoria.listas.lock().unwrap().is_empty(), "ni los lee");
    assert!(e.auditoria.acciones().is_empty());

    *e.memoria.contar_como.lock().unwrap() = Some(LIMITE_EXPORTACION);
    e.casos
        .exportar(&administrador(), filtro(&[], None, None, ""), Formato::Csv, ip())
        .await
        .unwrap();
    assert_eq!(e.memoria.listas.lock().unwrap()[0].2, LIMITE_EXPORTACION);
}

// ---------------------------------------------------------------------------------------------------
// Motivos de novedad (NOV-01)
// ---------------------------------------------------------------------------------------------------

fn palabras(lista: &[&str]) -> Vec<String> {
    lista.iter().map(|p| (*p).to_owned()).collect()
}

#[tokio::test]
async fn los_motivos_de_novedad_son_solo_del_administrador() {
    let e = entorno();
    let otro = confirmador_con_todo();
    assert!(matches!(
        e.casos.motivos_de_novedad(&otro).await,
        Err(ErrorPedidos::SinPermiso)
    ));
    assert!(matches!(
        e.casos.textos_sin_motivo(&otro).await,
        Err(ErrorPedidos::SinPermiso)
    ));
    assert!(matches!(
        e.casos
            .crear_motivo_de_novedad(&otro, "No contesta", &palabras(&["no contesta"]), ip())
            .await,
        Err(ErrorPedidos::SinPermiso)
    ));
    assert!(matches!(
        e.casos.ordenar_motivos_de_novedad(&otro, &[], ip()).await,
        Err(ErrorPedidos::SinPermiso)
    ));
    let textos = e.casos.textos_sin_motivo(&administrador()).await.unwrap();
    assert_eq!(textos[0].texto, "Se visita, no se logra entrega");
    assert!(e.auditoria.acciones().is_empty());
}

#[tokio::test]
async fn crear_editar_ordenar_y_borrar_un_motivo_reclasifica_audita_y_avisa() {
    let e = entorno();
    let a = administrador();
    let creado = e
        .casos
        .crear_motivo_de_novedad(
            &a,
            "  No   contesta ",
            &palabras(&["no contesta", "NO CONTESTA", ""]),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(
        (creado.nombre.as_str(), creado.palabras.clone()),
        ("No contesta", palabras(&["no contesta"]))
    );
    let segundo = e
        .casos
        .crear_motivo_de_novedad(&a, "Dirección", &palabras(&["direccion"]), ip())
        .await
        .unwrap();
    let editado = e
        .casos
        .editar_motivo_de_novedad(
            &a,
            creado.id,
            creado.version,
            "No contesta",
            &palabras(&["apagado"]),
            ip(),
        )
        .await
        .unwrap();
    assert_eq!(editado.palabras, ["apagado"]);
    // Con la versión vieja, otra persona ya lo cambió.
    assert!(matches!(
        e.casos
            .editar_motivo_de_novedad(&a, creado.id, creado.version, "X y", &palabras(&["zz"]), ip())
            .await,
        Err(ErrorPedidos::Cambiado)
    ));
    let ordenados = e
        .casos
        .ordenar_motivos_de_novedad(&a, &[segundo.id, creado.id], ip())
        .await
        .unwrap();
    assert_eq!(
        ordenados.iter().map(|m| m.nombre.as_str()).collect::<Vec<_>>(),
        ["Dirección", "No contesta"]
    );
    assert!(matches!(
        e.casos.ordenar_motivos_de_novedad(&a, &[segundo.id], ip()).await,
        Err(ErrorPedidos::Cambiado)
    ));
    e.casos
        .borrar_motivo_de_novedad(&a, segundo.id, ip())
        .await
        .unwrap();
    assert!(matches!(
        e.casos.borrar_motivo_de_novedad(&a, segundo.id, ip()).await,
        Err(ErrorPedidos::MotivoNoEncontrado)
    ));
    assert_eq!(
        *e.motivos.reclasificaciones.lock().unwrap(),
        5,
        "cada cambio vuelve a clasificar"
    );
    assert_eq!(
        e.auditoria.acciones(),
        [
            "motivo_novedad.creado",
            "motivo_novedad.creado",
            "motivo_novedad.editado",
            "motivo_novedad.ordenados",
            "motivo_novedad.borrado"
        ]
    );
    assert_eq!(e.notificaciones.temas().len(), 5);
}

#[tokio::test]
async fn un_motivo_sin_palabras_o_repetido_no_se_guarda() {
    let e = entorno();
    let a = administrador();
    let error = e
        .casos
        .crear_motivo_de_novedad(&a, "Sin palabras", &palabras(&[" "]), ip())
        .await
        .unwrap_err();
    assert_eq!(campos(&error), ["palabras"]);
    e.casos
        .crear_motivo_de_novedad(&a, "No contesta", &palabras(&["no contesta"]), ip())
        .await
        .unwrap();
    assert!(matches!(
        e.casos
            .crear_motivo_de_novedad(&a, "no contesta", &palabras(&["apagado"]), ip())
            .await,
        Err(ErrorPedidos::MotivoRepetido)
    ));
    assert!(matches!(
        e.casos
            .editar_motivo_de_novedad(&a, 99, 1, "Otro", &palabras(&["ab"]), ip())
            .await,
        Err(ErrorPedidos::MotivoNoEncontrado)
    ));
    assert_eq!(e.auditoria.acciones(), ["motivo_novedad.creado"]);
}
