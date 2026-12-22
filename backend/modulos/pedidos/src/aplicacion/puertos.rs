//! Puertos: lo que el módulo necesita del exterior, como traits genéricos en el contexto
//! transaccional `C`. Los implementan `infraestructura` (PostgreSQL) y los dobles de las pruebas.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::Grupo;
use crate::dominio::novedades::MotivoValido;

/// Los datos del cliente de un pedido (personales: solo con `ver_clientes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosDelCliente {
    pub(crate) nombre: String,
    pub(crate) telefono: String,
    pub(crate) direccion: String,
    pub(crate) notas: Option<String>,
}

/// Los montos de un pedido (solo con `ver_valores`), en la unidad menor de su moneda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Valores {
    pub(crate) moneda: String,
    pub(crate) total: i64,
    pub(crate) flete: i64,
}

/// Un pedido en una lista. `cliente` y `valores` vienen completos del repositorio; el caso de uso los
/// quita según los permisos de quien pregunta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PedidoResumen {
    pub(crate) id: i64,
    pub(crate) id_externo: i64,
    pub(crate) fuente: String,
    pub(crate) creado_en: Timestamp,
    pub(crate) fecha: Date,
    pub(crate) estado: String,
    pub(crate) grupo: Grupo,
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) transportadora: String,
    pub(crate) guia: Option<String>,
    pub(crate) productos: String,
    pub(crate) unidades: u32,
    pub(crate) cliente: Option<DatosDelCliente>,
    pub(crate) valores: Option<Valores>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LineaDelPedido {
    pub(crate) nombre: String,
    pub(crate) cantidad: u32,
    pub(crate) producto_id_externo: Option<i64>,
    /// El producto del catálogo, si se reconoció (ID y nombre).
    pub(crate) producto: Option<(i64, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CambioDeGrupo {
    pub(crate) estado: String,
    pub(crate) grupo: Grupo,
    pub(crate) grupo_anterior: Option<Grupo>,
    pub(crate) ocurrido_en: Timestamp,
}

/// CLI-02 · Los pedidos (sin retirar) de un cliente en la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HistorialDelCliente {
    /// Todos, contando el de la ficha.
    pub(crate) pedidos: u32,
    /// Cuántos hay en cada grupo (solo los que tienen), en el orden de los grupos.
    pub(crate) por_grupo: Vec<(Grupo, u32)>,
    /// Los demás, del más nuevo al más viejo.
    pub(crate) otros: Vec<PedidoResumen>,
}

/// La ficha de un pedido: su resumen, sus líneas, su historial de grupos y su última sincronización.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FichaPedido {
    pub(crate) pedido: PedidoResumen,
    /// El cliente reconocido por su celular (CLI-01).
    pub(crate) cliente_id: Option<i64>,
    pub(crate) tienda: Option<String>,
    pub(crate) actualizado_en_origen: Option<Timestamp>,
    pub(crate) sincronizado_en: Timestamp,
    pub(crate) retirado: bool,
    pub(crate) lineas: Vec<LineaDelPedido>,
    pub(crate) historial: Vec<CambioDeGrupo>,
    /// Lo completa el caso de uso, solo con `ver_clientes` y si se reconoció al cliente.
    pub(crate) historial_del_cliente: Option<HistorialDelCliente>,
}

/// Un estado de un origen, con su grupo (PED-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EstadoExterno {
    pub(crate) id: i64,
    pub(crate) pais: String,
    pub(crate) nombre: String,
    pub(crate) grupo_sugerido: Grupo,
    pub(crate) grupo_asignado: Option<Grupo>,
    /// Pedidos (sin retirar) que lo tienen ahora.
    pub(crate) pedidos: u32,
    pub(crate) visto_primera_vez_en: Timestamp,
    pub(crate) version: i32,
}

impl EstadoExterno {
    pub(crate) fn grupo(&self) -> Grupo {
        self.grupo_asignado.unwrap_or(self.grupo_sugerido)
    }
}

/// Productos que llegan en los pedidos sin estar en el catálogo (PED-09), agrupados por ID de Dropi y
/// nombre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProductoSinCatalogo {
    /// El país de la cuenta de Dropi de sus pedidos: un ID es de un país.
    pub(crate) pais: String,
    pub(crate) producto_id_externo: Option<i64>,
    pub(crate) nombre: String,
    pub(crate) pedidos: u32,
    pub(crate) ultimo_pedido_en: Timestamp,
}

/// PED-10 · Qué pedidos van en una lista (y en su exportación): los de unos grupos (vacío: todos), creados entre
/// dos días (el día del pedido en la zona de su cuenta; cada extremo es opcional e incluido) y que coinciden con
/// un texto como en la búsqueda (PED-07).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FiltroDeLista {
    pub(crate) grupos: Vec<Grupo>,
    pub(crate) desde: Option<Date>,
    pub(crate) hasta: Option<Date>,
    /// Ya validado: de 3 a 100 letras o números.
    pub(crate) texto: Option<String>,
    /// La tienda de trabajo (una fuente): solo sus pedidos. La pone el caso de uso con la del actor.
    pub(crate) tienda: Option<i64>,
}

/// Una tienda de la empresa: una fuente de pedidos (una cuenta de Dropi), con su país.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tienda {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    /// ISO 3166-1 alfa-2 (`CO`).
    pub(crate) pais: String,
}

/// Dónde sigue una lista: el último pedido de la página anterior (las listas van del más nuevo al más viejo, por
/// su creación en el origen y, a igual hora, por ID).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub(crate) creado_en: Timestamp,
    pub(crate) id: i64,
}

impl Cursor {
    pub(crate) fn de(pedido: &PedidoResumen) -> Self {
        Self {
            creado_en: pedido.creado_en,
            id: pedido.id,
        }
    }
}

/// NOV-01 · Un motivo de novedad de la empresa con sus reglas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MotivoDeNovedad {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    /// Las palabras o frases que lo reconocen en el texto de la novedad (sin contar mayúsculas ni tildes).
    pub(crate) palabras: Vec<String>,
    /// El primero, por orden, que coincide decide.
    pub(crate) orden: i16,
    pub(crate) version: i32,
    /// Novedades (de pedidos sin retirar) que tienen este motivo.
    pub(crate) novedades: u32,
}

/// NOV-01 · Un texto de novedad que ninguna regla reconoce y que se repite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextoSinMotivo {
    pub(crate) texto: String,
    pub(crate) novedades: u32,
}

/// NOV-01 · Los motivos de novedad de la empresa. Cada cambio vuelve a clasificar sus novedades ([`Self::reclasificar`]).
#[async_trait]
pub(crate) trait RepositorioMotivosDeNovedad<C: Send>: Send + Sync + fmt::Debug {
    /// Por su orden.
    async fn motivos(&self, c: &mut C, empresa: IdEmpresa)
    -> Result<Vec<MotivoDeNovedad>, ErrorPersistencia>;

    async fn motivo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<MotivoDeNovedad>, ErrorPersistencia>;

    /// Al final. Un nombre repetido es `Duplicado` (`motivo_novedad_nombre_uk`).
    async fn crear(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        motivo: &MotivoValido,
    ) -> Result<i64, ErrorPersistencia>;

    /// `false` si la versión no es la leída (o no existe).
    async fn actualizar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        motivo: &MotivoValido,
    ) -> Result<bool, ErrorPersistencia>;

    /// `false` si no existe.
    async fn borrar(&self, c: &mut C, empresa: IdEmpresa, id: i64) -> Result<bool, ErrorPersistencia>;

    /// `false` si la lista no tiene exactamente los motivos de la empresa.
    async fn ordenar(&self, c: &mut C, empresa: IdEmpresa, ids: &[i64]) -> Result<bool, ErrorPersistencia>;

    /// Vuelve a poner el motivo de cada novedad con las reglas de ahora.
    async fn reclasificar(&self, c: &mut C, empresa: IdEmpresa) -> Result<(), ErrorPersistencia>;

    /// Los textos sin motivo que se repiten, de más a menos.
    async fn textos_sin_motivo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        limite: u32,
    ) -> Result<Vec<TextoSinMotivo>, ErrorPersistencia>;
}

#[async_trait]
pub(crate) trait RepositorioPedidos<C: Send>: Send + Sync + fmt::Debug {
    /// PED-07 · Los pedidos (sin retirar) que coinciden, del más nuevo al más viejo; con una tienda, solo los suyos.
    async fn buscar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        texto: &str,
        tienda: Option<i64>,
        limite: u32,
    ) -> Result<Vec<PedidoResumen>, ErrorPersistencia>;

    /// Las tiendas de la empresa (sus fuentes), por país y nombre.
    async fn tiendas(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<Tienda>, ErrorPersistencia>;

    /// PED-10 · Los pedidos (sin retirar) del filtro, del más nuevo al más viejo: los `limite` que siguen al
    /// cursor.
    async fn listar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        filtro: &FiltroDeLista,
        despues_de: Option<Cursor>,
        limite: u32,
    ) -> Result<Vec<PedidoResumen>, ErrorPersistencia>;

    /// PED-10 · Cuántos pedidos (sin retirar) hay en el filtro.
    async fn contar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        filtro: &FiltroDeLista,
    ) -> Result<u32, ErrorPersistencia>;

    /// La zona horaria de la empresa (la hora de cada pedido en la exportación).
    async fn zona(&self, c: &mut C, empresa: IdEmpresa) -> Result<TimeZone, ErrorPersistencia>;

    async fn ficha(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<FichaPedido>, ErrorPersistencia>;

    /// CLI-02 · Los pedidos (sin retirar) del cliente: cuántos hay por grupo y los `limite` más nuevos sin
    /// contar `excepto` (el de la ficha).
    async fn historial_del_cliente(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        cliente: i64,
        excepto: i64,
        limite: u32,
    ) -> Result<HistorialDelCliente, ErrorPersistencia>;

    async fn estados(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<EstadoExterno>, ErrorPersistencia>;

    async fn estado(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<EstadoExterno>, ErrorPersistencia>;

    /// Asigna un grupo (o vuelve al sugerido con `None`) si la versión es la leída. `false` si no.
    async fn asignar_grupo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        grupo: Option<Grupo>,
        por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia>;

    /// PED-09 · Con una tienda, solo lo que llega en sus pedidos.
    async fn productos_sin_catalogo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        tienda: Option<i64>,
    ) -> Result<Vec<ProductoSinCatalogo>, ErrorPersistencia>;
}
