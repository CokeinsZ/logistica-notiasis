//! Fachada del módulo para otros módulos y la raíz de composición: lo único que pueden usar de `pedidos`.
//!
//! `dropi` registra aquí lo que trae cada página, ya traducido (PED-01 a PED-03 y PED-05), retira los
//! pedidos que desaparecieron de un día (PED-06) y crea una fuente por cada cuenta. `app` vuelve a
//! relacionar las líneas cuando cambia el catálogo (PED-08). `gestion` lee los pendientes y los pedidos que
//! gestiona, y se entera de cada salida de pendiente ([`AlCambiarEstado`]). `app` borra los pedidos de más de 3
//! meses ([`para_borrar`] y [`borrar`]) y le pasa a `envios` las direcciones de reclamo en oficina
//! ([`direcciones_con`], ENV-09). Todo corre en la transacción de quien llama.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use nucleo::{ErrorPersistencia, IdEmpresa, Telefono};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::infraestructura::{dinero, direcciones, novedades, para_gestion, registro, retencion};

/// Un pedido como lo entrega el origen, ya traducido a los conceptos de la plataforma (lo arma `dropi`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoRecibido {
    pub id_externo: i64,
    pub creado_en: Timestamp,
    pub actualizado_en: Option<Timestamp>,
    /// Desde cuándo tiene su estado actual, si el origen lo dice (el historial de un pedido).
    pub estado_desde: Option<Timestamp>,
    /// Tal como lo escribe el origen («PENDIENTE CONFIRMACION»).
    pub estado: String,
    pub nombre_cliente: String,
    /// El texto que llegó.
    pub telefono: String,
    /// El celular con el prefijo del país, si se pudo leer: con él se reconoce al cliente (CLI-01).
    pub celular: Option<Telefono>,
    pub departamento: String,
    pub ciudad: String,
    pub direccion: String,
    pub transportadora: String,
    pub guia: Option<String>,
    /// En la unidad menor de la moneda de la fuente.
    pub total: i64,
    pub flete: i64,
    pub tienda: Option<String>,
    pub notas: Option<String>,
    /// GES-18 · El texto de la última novedad que reportó la transportadora («No contesta Cliente»). Puede
    /// quedar después de solucionada; puede traer el nombre del cliente (dato personal).
    pub novedad: Option<String>,
    /// Si va con recaudo (el cliente paga al recibir). `None` si el origen no lo dice.
    pub con_recaudo: Option<bool>,
    /// DIN-03 · Lo que dice el origen cuando entrega el pedido completo (no desde una lista): `None` desde una lista.
    pub dinero: Option<DineroRecibido>,
    /// NOV-01 · Su estado de ahora soluciona la novedad (en Dropi, «NOVEDAD SOLUCIONADA»).
    pub soluciona_novedad: bool,
    /// NOV-01 y LOG-02 · Cada cambio de estado, del pedido completo (no desde una lista): con él se guardan sus novedades
    /// y sus momentos exactos (cuándo se confirmó, salió, se entregó y se devolvió). `None` desde una lista.
    pub historial: Option<Vec<EntradaDeHistorial>>,
    pub lineas: Vec<LineaRecibida>,
}

/// NOV-01 · Un cambio de estado del historial del pedido en el origen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaDeHistorial {
    /// Tal como lo escribe el origen.
    pub estado: String,
    pub en: Timestamp,
    /// Lo que reportó la transportadora en ese cambio, si lo dice (puede traer el nombre del cliente).
    pub novedad: Option<String>,
    /// El estado soluciona la novedad (en Dropi, «NOVEDAD SOLUCIONADA»).
    pub soluciona_novedad: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineaRecibida {
    pub producto_id_externo: Option<i64>,
    pub nombre: String,
    pub cantidad: u32,
    /// DIN-01 · Lo que cobra el proveedor por cada unidad, en la unidad menor. `None` si el origen no lo dice.
    pub costo: Option<i64>,
    /// El costo es el del día del pedido (llegó con el pedido completo), no el precio de hoy del producto (de una
    /// lista). El del pedido manda; el de hoy solo se guarda si la línea no tenía costo.
    pub costo_del_pedido: bool,
}

/// DIN-03 · El dinero exacto de un pedido completo, en la unidad menor de la moneda de la fuente.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DineroRecibido {
    /// Lo que gana la tienda si se entrega (puede ser negativo). `None` si el origen no lo dice.
    pub ganancia: Option<i64>,
    /// La comisión que cobra el origen. `None` si no lo dice.
    pub comision: Option<i64>,
}

/// La fuente de una página de pedidos y cómo leer sus fechas y montos (los de su cuenta, ADR 0014).
#[derive(Debug, Clone)]
pub struct Fuente {
    pub empresa: IdEmpresa,
    pub id: i64,
    /// ISO 4217 (`COP`).
    pub moneda: String,
    /// La zona horaria de la cuenta: define el día de cada pedido.
    pub zona: TimeZone,
}

/// Lo que cambió al registrar una página.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registro {
    pub nuevos: u32,
    pub actualizados: u32,
    /// Pedidos que cambiaron de grupo (sin contar los nuevos).
    pub cambios_de_grupo: u32,
    /// Estados que llegaron por primera vez (para avisar a los administradores).
    pub estados_nuevos: Vec<String>,
    /// DIN-03 · Ningún pedido cambió, pero sí se guardó dinero (una ganancia exacta, un costo): las pantallas todavía no
    /// lo saben. Los pedidos completos llegan de a uno: quien los registra avisa una vez al terminar, con [`avisar`].
    pub dinero_sin_avisar: bool,
}

/// Un pedido que salió de «pendiente de confirmar»: una fila nueva del historial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SalidaDePendiente {
    /// La fila del historial (`pedidos.historial_estado`).
    pub historial: i64,
    pub pedido: i64,
    /// La clave del grupo al que pasó (`cancelado`, `por_despachar`…).
    pub grupo: String,
    pub ocurrido_en: Timestamp,
}

/// `EstadoPedidoCambiado` (plan §4.4): quien necesita saber, en la misma transacción, qué pedidos salieron de
/// pendiente. Lo implementa `app` con `gestion`, que atribuye cada salida a quien la marcó (GES-08).
#[async_trait]
pub trait AlCambiarEstado: Send + Sync + fmt::Debug {
    async fn salieron_de_pendiente(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        salidas: &[SalidaDePendiente],
    ) -> Result<(), ErrorPersistencia>;
}

/// PED-01, PED-02, PED-03 y PED-05 · Registra una página de pedidos: los nuevos se crean, los que
/// cambiaron se actualizan (y los que no, no se tocan), los estados nuevos quedan con su grupo sugerido,
/// cada cambio de grupo queda en el historial, se reconoce al cliente por su celular y cada línea con su
/// producto del catálogo. Un pedido retirado que vuelve a llegar deja de estar retirado. Las salidas de
/// pendiente se le cuentan a `al_cambiar` antes de terminar.
pub async fn registrar(
    c: &mut UnidadDeTrabajo,
    fuente: &Fuente,
    pedidos: &[PedidoRecibido],
    ahora: Timestamp,
    al_cambiar: &dyn AlCambiarEstado,
) -> Result<Registro, ErrorPersistencia> {
    registro::registrar(c, fuente, pedidos, ahora, al_cambiar).await
}

/// NOT-04 · Avisa a las pantallas abiertas de la empresa que sus pedidos cambiaron. [`registrar`] ya lo hace cuando
/// cambia un pedido; hace falta después de registrar solo dinero ([`Registro::dinero_sin_avisar`]).
pub async fn avisar(c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<(), ErrorPersistencia> {
    registro::avisar(c, empresa).await
}

/// NOV-01 · Los motivos de novedad con que empieza una empresa (lo llama `app` al crearla). Si ya tiene uno con el mismo
/// nombre, lo deja como está.
pub async fn sembrar_motivos_de_novedad(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<(), ErrorPersistencia> {
    novedades::sembrar(c, empresa).await
}

/// DIN-03 · Hasta `limite` pedidos de la fuente que necesitan que se pida su detalle al origen (su ganancia exacta y el
/// costo del día del pedido), por su número en el origen: los que avanzaron (ni pendientes ni cancelados) y nunca se
/// pidieron, y los que terminaron (entregados, devueltos o perdidos) en otro grupo que el que tenían cuando se pidieron.
/// También (LOG-02), una vez, los que se pidieron antes de que se guardaran los momentos de su historial. Primero los que
/// no tienen su dinero, luego los terminados y, entre iguales, los más nuevos.
pub async fn sin_detalle(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    limite: u32,
) -> Result<Vec<i64>, ErrorPersistencia> {
    dinero::sin_detalle(c, empresa, fuente, limite).await
}

/// DIN-03 · Cuántos pedidos de la fuente necesitan su detalle (ver [`sin_detalle`]).
pub async fn cuantos_sin_detalle(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
) -> Result<u32, ErrorPersistencia> {
    dinero::cuantos_sin_detalle(c, empresa, fuente).await
}

/// DIN-03 · El origen no pudo dar el detalle de un pedido (ya no lo tiene, o respondió algo que no se entiende): queda
/// sin dinero exacto y no se vuelve a pedir hasta que termine en otro grupo.
pub async fn detalle_no_disponible(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    id_externo: i64,
    ahora: Timestamp,
) -> Result<(), ErrorPersistencia> {
    dinero::detalle_no_disponible(c, empresa, fuente, id_externo, ahora).await
}

/// Cómo quedó un día al retirar los ausentes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Retiro {
    /// Los que había guardados ese día (antes de retirar).
    pub guardados: u32,
    pub retirados: u32,
}

/// PED-06 · Con todos los pedidos que el origen trajo de un día (por fecha de creación), retira los
/// guardados de ese día que ya no están, si se trajo al menos el 70 % de lo guardado.
pub async fn retirar_ausentes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    dia: Date,
    presentes: &[i64],
) -> Result<Retiro, ErrorPersistencia> {
    registro::retirar_ausentes(c, empresa, fuente, dia, presentes).await
}

/// Los pedidos guardados (sin retirar) de la fuente, creados entre dos días (incluidos), que el origen no trajo
/// (`presentes`); con `estado`, solo los que tienen ese estado del origen. En orden de número.
pub async fn ausentes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    (desde, hasta): (Date, Date),
    estado: Option<&str>,
    presentes: &[i64],
) -> Result<Vec<i64>, ErrorPersistencia> {
    registro::ausentes(c, empresa, fuente, (desde, hasta), estado, presentes).await
}

/// PED-06 · Retira los pedidos que el origen, preguntado uno por uno, dijo que ya no tiene (sin la regla del
/// 70 %: no se deduce de una lista). Devuelve cuántos retiró. Si alguno vuelve a llegar, deja de estar retirado.
pub async fn retirar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    ids_externos: &[i64],
) -> Result<u32, ErrorPersistencia> {
    registro::retirar(c, empresa, fuente, ids_externos).await
}

/// Cuántos pedidos (sin retirar) hay guardados por día de creación, entre dos días (incluidos). Para la
/// conciliación con el origen (DRO-08).
pub async fn guardados_por_dia(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    desde: Date,
    hasta: Date,
) -> Result<BTreeMap<Date, u32>, ErrorPersistencia> {
    registro::guardados_por_dia(c, empresa, fuente, desde, hasta).await
}

/// Una fuente nueva de pedidos de Dropi (una por cuenta). Devuelve su ID.
pub async fn crear_fuente(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    nombre: &str,
    pais: &str,
) -> Result<i64, ErrorPersistencia> {
    registro::crear_fuente(c, empresa, nombre, pais).await
}

/// GES-14 · Un pedido de un cliente, para las alertas de otro pedido activo y de su historial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoDeCliente {
    pub cliente_id: i64,
    pub id: i64,
    /// El número en el origen.
    pub id_externo: i64,
    /// La clave de su grupo (`en_camino`, `devolucion`…).
    pub grupo: String,
}

/// Una fuente de pedidos de la empresa: una por cuenta de Dropi, con el nombre de la cuenta y su país.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuenteDeLaEmpresa {
    pub id: i64,
    pub nombre: String,
    /// ISO 3166-1 alfa-2 (`CO`).
    pub pais: String,
}

/// Las fuentes de la empresa, por país y nombre (las cuentas que atiende cada persona, en `gestion`).
pub async fn fuentes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<FuenteDeLaEmpresa>, ErrorPersistencia> {
    para_gestion::fuentes(c, empresa).await
}

/// De unos pedidos de la empresa, los de una fuente (la tienda de trabajo), por id.
pub async fn de_la_fuente(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    ids: &[i64],
) -> Result<Vec<i64>, ErrorPersistencia> {
    para_gestion::de_la_fuente(c, empresa, fuente, ids).await
}

pub async fn renombrar_fuente(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    nombre: &str,
) -> Result<(), ErrorPersistencia> {
    registro::renombrar_fuente(c, empresa, fuente, nombre).await
}

/// La fuente y el número en el origen de un pedido de la empresa (para pedir solo ese pedido al
/// origen, DRO-07). `None` si no es de la empresa.
pub async fn ubicar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedido: i64,
) -> Result<Option<(i64, i64)>, ErrorPersistencia> {
    registro::ubicar(c, empresa, pedido).await
}

/// PED-08 · Vuelve a relacionar las líneas con un producto del catálogo que se creó o cambió: toma las
/// de los pedidos de su país que traen uno de sus IDs de Dropi, y las que no tienen producto y se llaman
/// como él; suelta las que ya no le corresponden. Devuelve cuántas líneas cambiaron.
pub async fn relacionar_producto(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    producto: i64,
    pais: &str,
    nombre: &str,
    ids_dropi: &[i64],
) -> Result<u64, ErrorPersistencia> {
    registro::relacionar_producto(c, empresa, producto, pais, nombre, ids_dropi).await
}

/// Un pedido como lo necesita la gestión (Mi día, la ficha de gestión y el mensaje de WhatsApp). Trae los
/// datos del cliente y los montos: `gestion` los muestra según los permisos de quien pregunta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoParaGestion {
    pub id: i64,
    /// Su fuente: la cuenta de Dropi de la que llegó.
    pub fuente: i64,
    /// El número en el origen.
    pub id_externo: i64,
    pub creado_en: Timestamp,
    /// El día del pedido en la zona de su cuenta.
    pub fecha_creacion: Date,
    /// Tal como lo escribe el origen.
    pub estado: String,
    pub estado_externo_id: i64,
    /// La clave de su grupo (`pendiente_confirmacion`, `cancelado`…).
    pub grupo: String,
    pub retirado: bool,
    pub cliente_id: Option<i64>,
    pub nombre_cliente: String,
    pub telefono: String,
    pub departamento: String,
    pub ciudad: String,
    /// El municipio reconocido (ENV-06), si lo hay.
    pub municipio_id: Option<i32>,
    pub direccion: String,
    /// Como la escribe el origen.
    pub transportadora: String,
    /// La del catálogo de `envios`, si se reconoció.
    pub transportadora_id: Option<i16>,
    pub guia: Option<String>,
    /// ISO 4217; los montos van en la unidad menor de esa moneda.
    pub moneda: String,
    pub total: i64,
    /// El nombre de la tienda en el origen (en Dropi, la de la integración que trajo el pedido).
    pub tienda: Option<String>,
    pub notas_origen: Option<String>,
    /// GES-18 · La última novedad de la transportadora (dato personal: puede traer el nombre del cliente). Dropi
    /// la deja después de solucionada: solo dice algo mientras el pedido está en novedad.
    pub novedad: Option<String>,
    pub lineas: Vec<LineaParaGestion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineaParaGestion {
    /// El producto del catálogo de la empresa, si se reconoció.
    pub producto: Option<i64>,
    pub nombre: String,
    pub cantidad: u32,
}

/// GES-01 · Los pedidos pendientes de confirmar (sin retirar) de la empresa, del más viejo al más nuevo.
pub async fn pendientes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<PedidoParaGestion>, ErrorPersistencia> {
    para_gestion::pendientes(c, empresa).await
}

/// Unos pedidos de la empresa, en cualquier grupo y también si se retiraron. Los que no son de la empresa no
/// aparecen.
pub async fn para_gestion(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<Vec<PedidoParaGestion>, ErrorPersistencia> {
    para_gestion::por_id(c, empresa, ids).await
}

/// GES-14 · Los pedidos (sin retirar) de unos clientes de la empresa: los de cada cliente, del más nuevo al más
/// viejo.
pub async fn de_los_clientes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    clientes: &[i64],
) -> Result<Vec<PedidoDeCliente>, ErrorPersistencia> {
    para_gestion::de_los_clientes(c, empresa, clientes).await
}

/// Un pedido de la empresa para registrarle una gestión, bloqueado (`FOR SHARE`) hasta el final de la
/// transacción: la sincronización, que bloquea los pedidos que actualiza, espera a que la gestión termine (y la
/// ve al atribuir la salida), o la gestión espera a la sincronización (y ve el pedido ya cambiado).
pub async fn para_gestionar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedido: i64,
) -> Result<Option<PedidoParaGestion>, ErrorPersistencia> {
    para_gestion::para_gestionar(c, empresa, pedido).await
}

/// GES-18 y GES-19 · Un pedido en novedad o en oficina, con desde cuándo está en ese grupo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoEnSeguimiento {
    pub pedido: PedidoParaGestion,
    /// La última vez que entró a su grupo (el historial); sin historial, su última actualización en el origen.
    pub desde: Timestamp,
}

/// GES-18 y GES-19 · Los pedidos (sin retirar) de la empresa que están en novedad o en oficina, del que entró
/// primero al último.
pub async fn en_seguimiento(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<PedidoEnSeguimiento>, ErrorPersistencia> {
    para_gestion::en_seguimiento(c, empresa).await
}

/// Un cambio de grupo del historial de un pedido (para la línea de tiempo, GES-11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CambioDeEstado {
    /// La fila del historial.
    pub historial: i64,
    pub estado_externo_id: i64,
    pub estado: String,
    pub grupo: String,
    pub grupo_anterior: Option<String>,
    pub ocurrido_en: Timestamp,
}

/// El historial de grupos de un pedido de la empresa, del más viejo al más nuevo.
pub async fn historial(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedido: i64,
) -> Result<Vec<CambioDeEstado>, ErrorPersistencia> {
    para_gestion::historial(c, empresa, pedido).await
}

/// La última salida de pendiente de un pedido (para atribuir una marca que llegó tarde, GES-08). `None` si
/// nunca salió.
pub async fn ultima_salida_de_pendiente(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedido: i64,
) -> Result<Option<SalidaDePendiente>, ErrorPersistencia> {
    para_gestion::ultima_salida(c, empresa, pedido).await
}

/// Cuántos pedidos (sin los retirados) se crearon desde `desde`, por empresa: la actividad del panel de operación
/// (OPS-03, alcance `Plataforma`). Las empresas sin pedidos no aparecen.
pub async fn creados_por_empresa(
    c: &mut UnidadDeTrabajo,
    desde: Date,
) -> Result<HashMap<IdEmpresa, i64>, ErrorPersistencia> {
    let filas: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT empresa_id, count(*) FROM pedidos.pedido \
         WHERE fecha_creacion >= $1 AND retirado_en IS NULL GROUP BY empresa_id",
    )
    .bind(jiff_sqlx::ToSqlx::to_sqlx(desde))
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().map(|(e, n)| (IdEmpresa::nuevo(e), n)).collect())
}

/// Los pedidos que se van a borrar por la retención de 3 meses (docs/politica-de-datos.md).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParaBorrar {
    /// Todos, también los retirados.
    pub ids: Vec<i64>,
    /// El día de creación del más viejo.
    pub desde: Option<Date>,
    pub retirados: u32,
    /// Los que no habían terminado (pendientes, por despachar, en camino, en oficina o con novedad).
    pub en_curso: u32,
}

/// Retención · Toma el candado de la retención de la empresa (la sincronización espera a que termine la transacción)
/// y bloquea sus pedidos creados hasta `hasta`, incluidos los retirados.
pub async fn para_borrar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    hasta: Date,
) -> Result<ParaBorrar, ErrorPersistencia> {
    retencion::para_borrar(c, empresa, hasta).await
}

/// Retención · Borra esos pedidos con sus líneas y su historial (después de que `gestion` borre lo suyo) y anota que
/// los creados hasta `hasta` ya se borraron: la sincronización no los vuelve a registrar. Devuelve los clientes que se
/// quedaron sin pedidos, para que `clientes` los borre.
pub async fn borrar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    hasta: Date,
    ids: &[i64],
) -> Result<Vec<i64>, ErrorPersistencia> {
    retencion::borrar(c, empresa, hasta, ids).await
}

/// Retención · Hasta qué día de creación se borraron los pedidos de la empresa, si alguna vez se borraron.
pub async fn borrados_hasta(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Option<Date>, ErrorPersistencia> {
    retencion::borrados_hasta(c, empresa).await
}

/// ENV-09 · Una dirección de los pedidos guardados, con su lugar y su transportadora, y cuántos pedidos la tienen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DireccionAgrupada {
    /// Como llegó (la del pedido más reciente del grupo).
    pub direccion: String,
    pub departamento: String,
    pub ciudad: String,
    pub municipio: Option<i32>,
    pub transportadora: Option<i16>,
    pub pedidos: u32,
    /// Cuándo se creó el más reciente.
    pub ultimo: Timestamp,
}

/// ENV-09 · Las direcciones de los pedidos guardados (sin retirar) de la empresa que contienen alguna de las frases
/// (comparadas sin tildes ni mayúsculas), agrupadas por dirección (igual sin tildes ni mayúsculas), lugar y
/// transportadora. Las pide `envios` para contar los usos de sus oficinas y proponer otras.
pub async fn direcciones_con(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    frases: &[String],
) -> Result<Vec<DireccionAgrupada>, ErrorPersistencia> {
    direcciones::direcciones_con(c, empresa, frases).await
}

/// EMP-19 · Lo de este módulo para la exportación de la empresa: un CSV por tabla, sin secretos. En la
/// transacción de quien exporta.
pub async fn exportar(
    c: &mut plataforma::base_datos::UnidadDeTrabajo,
    empresa: nucleo::IdEmpresa,
) -> Result<Vec<plataforma::exportacion::ArchivoExportado>, nucleo::ErrorPersistencia> {
    plataforma::exportacion::tablas(
        c,
        empresa,
        &[
            ("pedidos/fuentes.csv", "pedidos.fuente", &[]),
            ("pedidos/estados.csv", "pedidos.estado_externo", &[]),
            ("pedidos/pedidos.csv", "pedidos.pedido", &[]),
            ("pedidos/lineas.csv", "pedidos.linea", &[]),
            ("pedidos/dinero.csv", "pedidos.dinero", &[]),
            ("pedidos/momentos.csv", "pedidos.momentos", &[]),
            ("pedidos/novedades.csv", "pedidos.novedad", &[]),
            ("pedidos/motivos_de_novedad.csv", "pedidos.motivo_novedad", &[]),
            (
                "pedidos/historial_de_estados.csv",
                "pedidos.historial_estado",
                &[],
            ),
            ("pedidos/retencion.csv", "pedidos.retencion", &[]),
        ],
    )
    .await
}
