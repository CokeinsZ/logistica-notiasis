//! Casos de uso de las pantallas de `pedidos`. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//! Lo que registra la sincronización entra por `api.rs`.
//!
//! - Buscar pedidos y ver su ficha (PED-07), con los datos de clientes y los valores según permiso, y en la
//!   ficha los demás pedidos del cliente (CLI-02).
//! - Listar pedidos por grupos y fechas, por páginas (PED-10), y descargarlos en CSV o XLSX (PED-11).
//! - Cambiar el grupo de un estado (PED-04).
//! - Productos que llegan sin estar en el catálogo (PED-09).
//! - Los motivos de novedad y sus reglas (NOV-01, en `motivos`).

pub(crate) mod errores;
pub(crate) mod motivos;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::tz::TimeZone;
use notificaciones::api::{Evento, Eventos};
use nucleo::{ErrorDeCampo, ErrorPersistencia, Transacciones};

pub(crate) use self::errores::ErrorPedidos;
use self::puertos::{
    Cursor, EstadoExterno, FichaPedido, FiltroDeLista, PedidoResumen, ProductoSinCatalogo,
    RepositorioMotivosDeNovedad, RepositorioPedidos, Tienda,
};
use crate::dominio::Grupo;
use crate::dominio::exportacion::{self, Celda};

pub(crate) const MODULO: &str = "pedidos";

/// Cuántos pedidos devuelve una búsqueda.
pub(crate) const LIMITE_BUSQUEDA: u32 = 100;
/// Cuántos de los demás pedidos del cliente salen en la ficha.
pub(crate) const LIMITE_HISTORIAL_CLIENTE: u32 = 20;
/// Cuántos pedidos trae cada página de una lista.
pub(crate) const LIMITE_LISTA: u32 = 100;
/// Cuántos pedidos se pueden descargar a la vez (el sistema anterior mostraba hasta 3.000).
pub(crate) const LIMITE_EXPORTACION: u32 = 20_000;
const LARGO_MINIMO_BUSQUEDA: usize = 3;
const LARGO_MAXIMO_BUSQUEDA: usize = 100;

/// Tema de los cambios en vivo (el mismo que usa el registro de la sincronización).
pub(crate) const TEMA: &str = crate::infraestructura::registro::TEMA;

/// Qué datos de los pedidos puede ver quien pregunta (`ver_clientes` y `ver_valores` aplican a todas las
/// respuestas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Vista {
    clientes: bool,
    valores: bool,
}

impl Vista {
    fn de(actor: &ActorDeEmpresa) -> Self {
        Self {
            clientes: actor.puede(Permiso::VerClientes),
            valores: actor.puede(Permiso::VerValores),
        }
    }

    fn filtrar(self, mut pedido: PedidoResumen) -> PedidoResumen {
        if !self.clientes {
            pedido.cliente = None;
        }
        if !self.valores {
            pedido.valores = None;
        }
        pedido
    }
}

/// Lo que encontró una búsqueda: hasta [`LIMITE_BUSQUEDA`] pedidos, del más nuevo al más viejo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Busqueda {
    pub(crate) pedidos: Vec<PedidoResumen>,
    /// Hay más: conviene escribir algo más preciso.
    pub(crate) hay_mas: bool,
}

/// PED-10 · Una página de una lista, del pedido más nuevo al más viejo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lista {
    /// Hasta [`LIMITE_LISTA`].
    pub(crate) pedidos: Vec<PedidoResumen>,
    /// Cuántos hay en el filtro: solo en la primera página.
    pub(crate) total: Option<u32>,
    /// Dónde sigue la lista, si hay más.
    pub(crate) siguiente: Option<Cursor>,
}

/// PED-11 · El formato de la exportación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Formato {
    Csv,
    Xlsx,
}

impl Formato {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }
}

/// PED-11 · Un archivo con los pedidos de un filtro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Exportacion {
    /// Para guardarlo: `pedidos_2026-12-01_a_2026-12-05.xlsx`.
    pub(crate) nombre: String,
    pub(crate) contenido: Vec<u8>,
}

/// Las columnas de la exportación (las del «Descargar Excel» del sistema anterior).
const COLUMNAS: [&str; 15] = [
    "Pedido",
    "Fecha",
    "Cliente",
    "Teléfono",
    "Departamento",
    "Ciudad",
    "Dirección",
    "Producto",
    "Cantidad",
    "Valor",
    "Moneda",
    "Transportadora",
    "Guía",
    "Estado",
    "Notas",
];

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioPedidos<C>>,
    /// NOV-01 · Los motivos de novedad.
    pub(crate) motivos: Arc<dyn RepositorioMotivosDeNovedad<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

impl<C: Send> CasosDeUso<C> {
    /// Ver pedidos pide `ver_pedidos` (tablero y listas) o `gestionar_pedidos` (quien confirma).
    fn exigir_ver(actor: &ActorDeEmpresa) -> Result<Vista, ErrorPedidos> {
        if actor.puede(Permiso::VerPedidos) || actor.puede(Permiso::GestionarPedidos) {
            Ok(Vista::de(actor))
        } else {
            Err(ErrorPedidos::SinPermiso)
        }
    }

    /// Los grupos de los estados los decide un administrador (antes, la pestaña Estados del Sheets).
    fn exigir_administrador(actor: &ActorDeEmpresa) -> Result<(), ErrorPedidos> {
        if actor.es_administrador() {
            Ok(())
        } else {
            Err(ErrorPedidos::SinPermiso)
        }
    }

    /// PED-07 · Busca por número, celular, nombre, producto, ciudad o guía (desde 3 letras o dígitos).
    pub(crate) async fn buscar(&self, actor: &ActorDeEmpresa, texto: &str) -> Result<Busqueda, ErrorPedidos> {
        let vista = Self::exigir_ver(actor)?;
        let texto = texto_de_busqueda(texto)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut pedidos = self
            .repositorio
            .buscar(&mut c, actor.empresa, texto, actor.tienda(), LIMITE_BUSQUEDA + 1)
            .await?;
        self.transacciones.confirmar(c).await?;
        let hay_mas = pedidos.len() > LIMITE_BUSQUEDA as usize;
        pedidos.truncate(LIMITE_BUSQUEDA as usize);
        Ok(Busqueda {
            pedidos: pedidos.into_iter().map(|p| vista.filtrar(p)).collect(),
            hay_mas,
        })
    }

    /// PED-10 · Los pedidos de unos grupos, unos días y un texto (todo opcional), por páginas de
    /// [`LIMITE_LISTA`]. La primera página trae además cuántos son.
    pub(crate) async fn listar(
        &self,
        actor: &ActorDeEmpresa,
        filtro: FiltroDeLista,
        despues_de: Option<Cursor>,
    ) -> Result<Lista, ErrorPedidos> {
        let vista = Self::exigir_ver(actor)?;
        let filtro = FiltroDeLista {
            tienda: actor.tienda(),
            ..filtro_valido(filtro)?
        };
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut pedidos = self
            .repositorio
            .listar(&mut c, actor.empresa, &filtro, despues_de, LIMITE_LISTA + 1)
            .await?;
        let hay_mas = pedidos.len() > LIMITE_LISTA as usize;
        let total = match despues_de {
            Some(_) => None,
            // Si cupieron en una página, ya se sabe cuántos son.
            None if !hay_mas => Some(u32::try_from(pedidos.len()).unwrap_or(u32::MAX)),
            None => Some(self.repositorio.contar(&mut c, actor.empresa, &filtro).await?),
        };
        self.transacciones.confirmar(c).await?;
        pedidos.truncate(LIMITE_LISTA as usize);
        let siguiente = if hay_mas {
            pedidos.last().map(Cursor::de)
        } else {
            None
        };
        Ok(Lista {
            pedidos: pedidos.into_iter().map(|p| vista.filtrar(p)).collect(),
            total,
            siguiente,
        })
    }

    /// PED-11 · Los pedidos de un filtro (como la lista) en un archivo, hasta [`LIMITE_EXPORTACION`]. Pide
    /// además `exportar`; los datos de los clientes y los valores salen según permiso, como en pantalla. Queda en
    /// la auditoría (sin datos personales: si hubo texto de búsqueda, no cuál).
    pub(crate) async fn exportar(
        &self,
        actor: &ActorDeEmpresa,
        filtro: FiltroDeLista,
        formato: Formato,
        ip: IpAddr,
    ) -> Result<Exportacion, ErrorPedidos> {
        let vista = Self::exigir_ver(actor)?;
        if !actor.puede(Permiso::Exportar) {
            return Err(ErrorPedidos::SinPermiso);
        }
        let filtro = FiltroDeLista {
            tienda: actor.tienda(),
            ..filtro_valido(filtro)?
        };
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let total = self.repositorio.contar(&mut c, actor.empresa, &filtro).await?;
        if total > LIMITE_EXPORTACION {
            return Err(ErrorPedidos::DemasiadosPedidos {
                pedidos: total,
                limite: LIMITE_EXPORTACION,
            });
        }
        let pedidos = self
            .repositorio
            .listar(&mut c, actor.empresa, &filtro, None, LIMITE_EXPORTACION)
            .await?;
        let zona = self.repositorio.zona(&mut c, actor.empresa).await?;
        let entrada = EntradaAuditoria::nueva(MODULO, "pedidos.exportados", "pedidos", actor.empresa)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .despues(serde_json::json!({
                "formato": formato.extension(),
                "grupos": filtro.grupos.iter().map(|g| g.clave()).collect::<Vec<_>>(),
                "desde": filtro.desde.map(|d| d.to_string()),
                "hasta": filtro.hasta.map(|d| d.to_string()),
                "con_texto": filtro.texto.is_some(),
                "tienda": filtro.tienda,
                "pedidos": pedidos.len(),
                "con_datos_de_clientes": vista.clientes,
                "con_valores": vista.valores,
            }));
        self.auditoria.registrar(&mut c, entrada).await?;
        self.transacciones.confirmar(c).await?;
        let filas: Vec<Vec<Celda>> = pedidos
            .into_iter()
            .map(|p| fila_exportada(vista.filtrar(p), &zona))
            .collect();
        let contenido = match formato {
            Formato::Csv => exportacion::csv(&COLUMNAS, &filas),
            Formato::Xlsx => exportacion::xlsx("Pedidos", &COLUMNAS, &filas)
                .map_err(|e| ErrorPersistencia::Otro(e.to_string()))?,
        };
        Ok(Exportacion {
            nombre: nombre_de_archivo(&filtro, formato),
            contenido,
        })
    }

    /// La ficha de un pedido de la empresa (también si se retiró). Con `ver_clientes`, trae además los demás
    /// pedidos del cliente (CLI-02).
    pub(crate) async fn ficha(&self, actor: &ActorDeEmpresa, id: i64) -> Result<FichaPedido, ErrorPedidos> {
        let vista = Self::exigir_ver(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let mut ficha = self
            .repositorio
            .ficha(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::PedidoNoEncontrado)?;
        ficha.historial_del_cliente = match ficha.cliente_id {
            Some(cliente) if vista.clientes => {
                let mut historial = self
                    .repositorio
                    .historial_del_cliente(&mut c, actor.empresa, cliente, id, LIMITE_HISTORIAL_CLIENTE)
                    .await?;
                historial.otros = historial.otros.into_iter().map(|p| vista.filtrar(p)).collect();
                Some(historial)
            }
            _ => None,
        };
        self.transacciones.confirmar(c).await?;
        ficha.pedido = vista.filtrar(ficha.pedido);
        Ok(ficha)
    }

    /// PED-04 · Los estados que han llegado, con su grupo y cuántos pedidos tienen.
    pub(crate) async fn estados(&self, actor: &ActorDeEmpresa) -> Result<Vec<EstadoExterno>, ErrorPedidos> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let estados = self.repositorio.estados(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(estados)
    }

    /// PED-04 · Asigna otro grupo a un estado (o vuelve al sugerido con `None`). Sus pedidos pasan al
    /// grupo nuevo; el historial no cambia, porque no es un cambio del pedido en el origen.
    pub(crate) async fn asignar_grupo(
        &self,
        actor: &ActorDeEmpresa,
        id: i64,
        version: i32,
        grupo: Option<Grupo>,
        ip: IpAddr,
    ) -> Result<EstadoExterno, ErrorPedidos> {
        Self::exigir_administrador(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self
            .repositorio
            .estado(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::EstadoNoEncontrado)?;
        if !self
            .repositorio
            .asignar_grupo(&mut c, actor.empresa, id, version, grupo, actor.usuario)
            .await?
        {
            return Err(ErrorPedidos::Cambiado);
        }
        let despues = self
            .repositorio
            .estado(&mut c, actor.empresa, id)
            .await?
            .ok_or(ErrorPedidos::EstadoNoEncontrado)?;
        let entrada = EntradaAuditoria::nueva(MODULO, "estado.grupo_cambiado", "estado_externo", id)
            .en_empresa(actor.empresa)
            .por(actor.usuario)
            .desde(ip)
            .antes(para_auditoria(&antes))
            .despues(para_auditoria(&despues));
        self.auditoria.registrar(&mut c, entrada).await?;
        let evento = Evento {
            empresa: Some(actor.empresa.valor()),
            tema: TEMA,
        };
        self.eventos.publicar(&mut c, evento).await?;
        self.transacciones.confirmar(c).await?;
        Ok(despues)
    }

    /// PED-09 · Lo que llega en los pedidos sin estar en el catálogo, para registrarlo.
    pub(crate) async fn productos_sin_catalogo(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<ProductoSinCatalogo>, ErrorPedidos> {
        if !actor.puede(Permiso::GestionarProductos) {
            return Err(ErrorPedidos::SinPermiso);
        }
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let productos = self
            .repositorio
            .productos_sin_catalogo(&mut c, actor.empresa, actor.tienda())
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(productos)
    }

    /// Las tiendas de la empresa (una por cuenta de Dropi), para elegir con cuál se trabaja. Las ve cualquier
    /// miembro: sin ellas no puede elegir.
    pub(crate) async fn tiendas(&self, actor: &ActorDeEmpresa) -> Result<Vec<Tienda>, ErrorPedidos> {
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let tiendas = self.repositorio.tiendas(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(tiendas)
    }
}

/// El texto de una búsqueda, sin espacios a los lados: de 3 a 100 letras o números.
fn texto_de_busqueda(texto: &str) -> Result<&str, ErrorPedidos> {
    let texto = texto.trim();
    let largo = texto.chars().count();
    if (LARGO_MINIMO_BUSQUEDA..=LARGO_MAXIMO_BUSQUEDA).contains(&largo) {
        Ok(texto)
    } else {
        Err(ErrorPedidos::Datos(vec![ErrorDeCampo::nuevo(
            "q",
            "Escribe de 3 a 100 letras o números.",
        )]))
    }
}

/// El filtro de una lista, revisado: el texto (si no está vacío) como en la búsqueda, los días en orden y cada
/// grupo una vez.
fn filtro_valido(mut filtro: FiltroDeLista) -> Result<FiltroDeLista, ErrorPedidos> {
    let mut errores = Vec::new();
    filtro.texto = match filtro.texto.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(texto) => match texto_de_busqueda(texto) {
            Ok(texto) => Some(texto.to_owned()),
            Err(ErrorPedidos::Datos(e)) => {
                errores.extend(e);
                None
            }
            Err(e) => return Err(e),
        },
    };
    if let (Some(desde), Some(hasta)) = (filtro.desde, filtro.hasta)
        && desde > hasta
    {
        errores.push(ErrorDeCampo::nuevo(
            "desde",
            "La fecha inicial va antes de la final.",
        ));
    }
    if !errores.is_empty() {
        return Err(ErrorPedidos::Datos(errores));
    }
    let mut grupos = Vec::with_capacity(filtro.grupos.len());
    for grupo in Grupo::TODOS {
        if filtro.grupos.contains(&grupo) {
            grupos.push(grupo);
        }
    }
    filtro.grupos = grupos;
    Ok(filtro)
}

/// Una fila de la exportación: sin `ver_clientes`, las columnas del cliente van vacías; sin `ver_valores`, el
/// valor y la moneda también.
fn fila_exportada(p: PedidoResumen, zona: &TimeZone) -> Vec<Celda> {
    let fecha = zona
        .to_datetime(p.creado_en)
        .strftime("%Y-%m-%d %H:%M")
        .to_string();
    let cliente = p.cliente.unwrap_or(puertos::DatosDelCliente {
        nombre: String::new(),
        telefono: String::new(),
        direccion: String::new(),
        notas: None,
    });
    let (valor, moneda) = match p.valores {
        Some(v) => (
            Celda::Numero(exportacion::monto(v.total, &v.moneda)),
            Celda::Texto(v.moneda),
        ),
        None => (Celda::texto(""), Celda::texto("")),
    };
    vec![
        Celda::Numero(p.id_externo.to_string()),
        Celda::Texto(fecha),
        Celda::Texto(cliente.nombre),
        Celda::Texto(cliente.telefono),
        Celda::Texto(p.departamento),
        Celda::Texto(p.ciudad),
        Celda::Texto(cliente.direccion),
        Celda::Texto(p.productos),
        Celda::Numero(p.unidades.to_string()),
        valor,
        moneda,
        Celda::Texto(p.transportadora),
        Celda::Texto(p.guia.unwrap_or_default()),
        Celda::Texto(p.estado),
        Celda::Texto(cliente.notas.unwrap_or_default()),
    ]
}

/// `pedidos_2026-12-01_a_2026-12-05.csv`, `pedidos_2026-12-05.csv` (un día), `pedidos_desde_…`,
/// `pedidos_hasta_…` o `pedidos.csv`.
fn nombre_de_archivo(filtro: &FiltroDeLista, formato: Formato) -> String {
    let dias = match (filtro.desde, filtro.hasta) {
        (Some(d), Some(h)) if d == h => format!("_{d}"),
        (Some(d), Some(h)) => format!("_{d}_a_{h}"),
        (Some(d), None) => format!("_desde_{d}"),
        (None, Some(h)) => format!("_hasta_{h}"),
        (None, None) => String::new(),
    };
    format!("pedidos{dias}.{}", formato.extension())
}

fn para_auditoria(estado: &EstadoExterno) -> serde_json::Value {
    serde_json::json!({
        "nombre": estado.nombre,
        "pais": estado.pais,
        "grupo_sugerido": estado.grupo_sugerido.clave(),
        "grupo_asignado": estado.grupo_asignado.map(Grupo::clave),
    })
}
