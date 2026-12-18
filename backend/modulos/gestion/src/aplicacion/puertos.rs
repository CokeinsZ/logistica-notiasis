//! Puertos: lo que el módulo necesita del exterior, como traits genéricos en el contexto transaccional `C`.
//! Los implementan `infraestructura` (PostgreSQL y las API de otros módulos), `app` ([`Equipo`]) y los dobles
//! de las pruebas.

use std::collections::HashMap;
use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

pub(crate) use crate::api::Equipo;
use crate::dominio::alertas::{MarcaDelCliente, PedidoDelCliente, ReglasDeAlertas};
use crate::dominio::anticipo::DatosAnticipo;
use crate::dominio::asignacion::{Asignacion, Cartera, Carteras, Cuenta, Origen};
use crate::dominio::motivo::DatosMotivo;
use crate::dominio::nota::{DatosEtiqueta, DatosNota};
use crate::dominio::recomendada::RecomendacionDeLaCiudad;
use crate::dominio::seguimiento::{DatosSeguimiento, GestionDeSeguimiento, Proceso};
use crate::dominio::whatsapp::{Plantilla, Transportadora};
use crate::dominio::{DatosGestion, Gestion, Pedido, Resultado};

// ---------------------------------------------------------------------------------------------------
// Lo que se lee de otros módulos
// ---------------------------------------------------------------------------------------------------

/// Los ajustes de la empresa que usa la gestión (`configuracion`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ajustes {
    pub(crate) zona: TimeZone,
    pub(crate) horario_dia_inicio: Time,
    pub(crate) monto_anticipo: i64,
    pub(crate) minutos_espera_reflejo: u16,
    pub(crate) alerta_precio: bool,
    /// GES-14 · Las demás alertas encendidas.
    pub(crate) alertas: ReglasDeAlertas,
}

/// Un cambio de grupo del historial de un pedido (`pedidos`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CambioDeEstado {
    pub(crate) historial: i64,
    pub(crate) estado_externo_id: i64,
    pub(crate) estado: String,
    pub(crate) grupo: String,
    pub(crate) grupo_anterior: Option<String>,
    pub(crate) ocurrido_en: Timestamp,
}

/// Una salida de pendiente: la fila del historial que la registró (`pedidos`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Salida {
    pub(crate) historial: i64,
    pub(crate) pedido: i64,
    /// La clave del grupo al que pasó.
    pub(crate) grupo: String,
    pub(crate) ocurrido_en: Timestamp,
}

/// Un producto del catálogo, como lo ve quien confirma (`productos`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProductoDelPedido {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    pub(crate) especificaciones: Option<String>,
    pub(crate) activo: bool,
    pub(crate) proveedor: Option<String>,
    pub(crate) ciudad_bodega: Option<String>,
    /// (cantidad, precio) vigentes hoy.
    pub(crate) precios: Vec<(u32, i64)>,
}

/// Lo que la gestión lee de `configuracion`, `pedidos`, `productos`, `clientes` y `notificaciones`, por sus
/// API y en la misma transacción.
#[async_trait]
pub(crate) trait OtrosModulos<C: Send>: Send + Sync + fmt::Debug {
    async fn ajustes(&self, c: &mut C, empresa: IdEmpresa) -> Result<Ajustes, ErrorPersistencia>;

    /// Los pedidos pendientes de confirmar, del más viejo al más nuevo.
    async fn pendientes(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<Pedido>, ErrorPersistencia>;

    /// Unos pedidos de la empresa (en cualquier grupo, también retirados).
    async fn pedidos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        ids: &[i64],
    ) -> Result<Vec<Pedido>, ErrorPersistencia>;

    /// Un pedido para registrarle una gestión, bloqueado hasta el final de la transacción: la sincronización
    /// espera a que la gestión termine (y la ve al atribuir), o la gestión espera a la sincronización (y ve
    /// el pedido ya cambiado).
    async fn pedido_para_gestionar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Pedido>, ErrorPersistencia>;

    async fn historial(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<CambioDeEstado>, ErrorPersistencia>;

    async fn ultima_salida(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Option<Salida>, ErrorPersistencia>;

    /// El precio de cada (producto, cantidad) vigente un día, en el mismo orden.
    async fn precios(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        consultas: &[(i64, u32, Date)],
    ) -> Result<Vec<Option<i64>>, ErrorPersistencia>;

    async fn productos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        ids: &[i64],
        hoy: Date,
    ) -> Result<Vec<ProductoDelPedido>, ErrorPersistencia>;

    /// El celular del cliente con el prefijo de su país (solo dígitos).
    async fn celular(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        cliente: i64,
    ) -> Result<Option<String>, ErrorPersistencia>;

    /// Las plantillas de WhatsApp activas del proceso (`None`: las de confirmación), en el orden de la empresa.
    async fn plantillas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        proceso: Option<Proceso>,
    ) -> Result<Vec<Plantilla>, ErrorPersistencia>;

    /// GES-18 y GES-19 · Los pedidos (sin retirar) en novedad o en oficina, con desde cuándo están en ese grupo,
    /// del que entró primero al último.
    async fn en_seguimiento(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<(Pedido, Timestamp)>, ErrorPersistencia>;

    /// ENV-08 · Las oficinas activas de la empresa en la ciudad de un pedido (`envios`): primero las de su
    /// transportadora y las más usadas.
    async fn oficinas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: &Pedido,
    ) -> Result<Vec<OficinaSugerida>, ErrorPersistencia>;

    /// ENV-12 · Lo que la empresa recomienda en la ciudad de un pedido (`envios`): la transportadora de la
    /// ciudad y la de los productos del pedido que van con otra allí. `None` si no recomienda nada en esa ciudad.
    async fn recomendacion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: &Pedido,
    ) -> Result<Option<RecomendacionDeLaCiudad>, ErrorPersistencia>;

    /// Una transportadora del catálogo compartido (la que se reconoció en un pedido): su nombre y su página de
    /// rastreo.
    async fn transportadora(&self, c: &mut C, id: i16) -> Result<Option<Transportadora>, ErrorPersistencia>;

    /// Las cuentas de pedidos de la empresa (las fuentes de `pedidos`), por país y nombre.
    async fn cuentas(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<Cuenta>, ErrorPersistencia>;

    /// De unos pedidos, los de una cuenta (la tienda de trabajo).
    async fn de_la_cuenta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        cuenta: i64,
        ids: &[i64],
    ) -> Result<Vec<i64>, ErrorPersistencia>;

    /// GES-14 · Los pedidos (sin retirar) de unos clientes: los de cada uno, del más nuevo al más viejo.
    async fn pedidos_de_clientes(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        clientes: &[i64],
    ) -> Result<Vec<PedidoDelCliente>, ErrorPersistencia>;

    /// CLI-04 · Las marcas vigentes de unos clientes (`clientes`), en el orden de los tipos.
    async fn marcas_de_clientes(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        clientes: &[i64],
    ) -> Result<HashMap<i64, Vec<MarcaDelCliente>>, ErrorPersistencia>;
}

/// ENV-08 · Una oficina de la ciudad del cliente donde puede reclamar el pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OficinaSugerida {
    pub(crate) id: i64,
    pub(crate) direccion: String,
    pub(crate) ciudad: String,
    pub(crate) departamento: String,
    /// El nombre de su transportadora, si la tiene.
    pub(crate) transportadora: Option<String>,
    /// Es de la transportadora del pedido.
    pub(crate) del_pedido: bool,
    pub(crate) nota: Option<String>,
}

/// El comprobante de un anticipo (`archivos`): su tipo, su nombre y un enlace firmado que vence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Comprobante {
    /// `image/jpeg`, `image/png`, `image/webp` o `application/pdf`.
    pub(crate) tipo: String,
    pub(crate) nombre: Option<String>,
    pub(crate) url: String,
}

#[async_trait]
pub(crate) trait Comprobantes<C: Send>: Send + Sync + fmt::Debug {
    /// `None` si no existe en la empresa.
    async fn ver(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        archivo: i64,
        ahora: Timestamp,
    ) -> Result<Option<Comprobante>, ErrorPersistencia>;
}

// ---------------------------------------------------------------------------------------------------
// Lo del módulo
// ---------------------------------------------------------------------------------------------------

/// Una gestión por guardar, con su momento en la zona de la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NuevaGestion {
    pub(crate) pedido: i64,
    pub(crate) datos: DatosGestion,
    pub(crate) usuario: IdUsuario,
    pub(crate) registrada_en: Timestamp,
    pub(crate) fecha: Date,
    pub(crate) hora: Time,
}

/// Una salida de pendiente atribuida (GES-08): a quien marcó o, sin marca, a nadie («sin marcar»).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Atribucion {
    pub(crate) historial: i64,
    pub(crate) pedido: i64,
    /// Confirmado o cancelado: lo que hizo Dropi.
    pub(crate) resultado: Resultado,
    /// Quien marcó y su marca; `None`: sin marcar.
    pub(crate) marca: Option<(IdUsuario, i64)>,
    pub(crate) ocurrido_en: Timestamp,
    /// El día de la salida en la zona de la empresa.
    pub(crate) fecha: Date,
}

/// El resultado de un pedido en un día: confirmado gana a cancelado y este a gestionado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResultadoDelDia {
    Confirmado,
    Cancelado,
    /// Con un aviso o un programado, sin marca ese día.
    Gestionado,
}

/// Cuántos pedidos tuvieron cada resultado en un día (uno por pedido).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Resultados {
    pub(crate) confirmados: u32,
    pub(crate) cancelados: u32,
    /// Con un aviso o un programado, sin marca ese día.
    pub(crate) gestionados: u32,
}

impl Resultados {
    pub(crate) fn total(self) -> u32 {
        self.confirmados + self.cancelados + self.gestionados
    }

    pub(crate) fn de(resultados: impl IntoIterator<Item = ResultadoDelDia>) -> Self {
        let mut r = Self::default();
        for resultado in resultados {
            match resultado {
                ResultadoDelDia::Confirmado => r.confirmados += 1,
                ResultadoDelDia::Cancelado => r.cancelados += 1,
                ResultadoDelDia::Gestionado => r.gestionados += 1,
            }
        }
        r
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Nota {
    pub(crate) id: i64,
    pub(crate) pedido: i64,
    pub(crate) usuario: IdUsuario,
    pub(crate) texto: Option<String>,
    /// (ID, nombre), por el orden de las etiquetas.
    pub(crate) etiquetas: Vec<(i64, String)>,
    /// El estado del pedido en el origen cuando se escribió.
    pub(crate) estado_externo_id: i64,
    pub(crate) creada_en: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NuevaNota {
    pub(crate) pedido: i64,
    pub(crate) datos: DatosNota,
    pub(crate) usuario: IdUsuario,
    pub(crate) estado_externo_id: i64,
    pub(crate) creada_en: Timestamp,
}

/// Las notas de un pedido para su tarjeta: cuántas hay y la última.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotasDelPedido {
    pub(crate) cuantas: u32,
    pub(crate) ultima: Nota,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Etiqueta {
    pub(crate) id: i64,
    pub(crate) datos: DatosEtiqueta,
    pub(crate) version: i32,
    /// En cuántas notas está (también las borradas: por ellas ya no se puede borrar).
    pub(crate) notas: u32,
}

/// CFG-04 · Un motivo de cancelación (del proceso de confirmación).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Motivo {
    pub(crate) id: i64,
    pub(crate) datos: DatosMotivo,
    pub(crate) version: i32,
    /// En cuántas gestiones está (también las anuladas: por ellas ya no se puede borrar).
    pub(crate) gestiones: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Anticipo {
    pub(crate) id: i64,
    pub(crate) pedido: i64,
    pub(crate) datos: DatosAnticipo,
    pub(crate) registrado_por: IdUsuario,
    pub(crate) registrado_en: Timestamp,
    pub(crate) anulado: Option<(IdUsuario, Timestamp)>,
}

#[async_trait]
pub(crate) trait RepositorioGestion<C: Send>: Send + Sync + fmt::Debug {
    // --- Gestiones ---------------------------------------------------------------------------------

    /// Las gestiones vigentes (sin anular) de unos pedidos, de la más vieja a la más nueva.
    async fn gestiones(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<Gestion>, ErrorPersistencia>;

    async fn registrar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        nueva: &NuevaGestion,
    ) -> Result<Gestion, ErrorPersistencia>;

    /// Una gestión vigente.
    async fn gestion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Gestion>, ErrorPersistencia>;

    /// `false` si no existe o ya estaba anulada.
    async fn anular(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia>;

    /// Los pedidos cuya última gestión vigente es una marca (confirmado o cancelado).
    async fn marcados(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<i64>, ErrorPersistencia>;

    /// Los pedidos cuya última gestión vigente es un programado para ese día, con quien lo programó.
    async fn programados_para(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<(i64, IdUsuario)>, ErrorPersistencia>;

    /// Los resultados de un día, de una persona o del equipo (`None`): uno por pedido, por id.
    async fn resultados(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        fecha: Date,
        usuario: Option<IdUsuario>,
    ) -> Result<Vec<(i64, ResultadoDelDia)>, ErrorPersistencia>;

    /// Los pedidos con una marca vigente registrada ese día (de cualquier persona).
    async fn marcados_el_dia(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<i64>, ErrorPersistencia>;

    /// Quiénes registraron gestiones ese día.
    async fn quienes_gestionaron(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<IdUsuario>, ErrorPersistencia>;

    // --- Atribución (GES-08) -----------------------------------------------------------------------

    async fn atribuir(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        atribuciones: &[Atribucion],
    ) -> Result<(), ErrorPersistencia>;

    async fn atribucion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        historial: i64,
    ) -> Result<Option<Atribucion>, ErrorPersistencia>;

    /// Las salidas atribuidas a una marca.
    async fn atribuciones_de(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        gestion: i64,
    ) -> Result<Vec<Atribucion>, ErrorPersistencia>;

    async fn atribuciones_del_pedido(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<Atribucion>, ErrorPersistencia>;

    /// Cambia a quién se atribuye una salida. Con `solo_sin_marcar`, solo si estaba sin marcar (una marca
    /// tardía no le quita la salida a otra persona). `false` si no cambió.
    async fn reatribuir(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        historial: i64,
        marca: Option<(IdUsuario, i64)>,
        solo_sin_marcar: bool,
    ) -> Result<bool, ErrorPersistencia>;

    // --- Notas y etiquetas (GES-10, CFG-03) ---------------------------------------------------------

    /// Las notas (sin borrar) de un pedido, de la más vieja a la más nueva.
    async fn notas(&self, c: &mut C, empresa: IdEmpresa, pedido: i64)
    -> Result<Vec<Nota>, ErrorPersistencia>;

    async fn notas_de(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<HashMap<i64, NotasDelPedido>, ErrorPersistencia>;

    async fn nota(&self, c: &mut C, empresa: IdEmpresa, id: i64) -> Result<Option<Nota>, ErrorPersistencia>;

    async fn agregar_nota(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        nueva: &NuevaNota,
    ) -> Result<Nota, ErrorPersistencia>;

    /// Borrado lógico. `false` si no existe o ya estaba borrada.
    async fn borrar_nota(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia>;

    /// Por orden y nombre; con `solo_activas`, sin las desactivadas.
    async fn etiquetas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        solo_activas: bool,
    ) -> Result<Vec<Etiqueta>, ErrorPersistencia>;

    async fn etiqueta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Etiqueta>, ErrorPersistencia>;

    async fn crear_etiqueta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        datos: &DatosEtiqueta,
    ) -> Result<Etiqueta, ErrorPersistencia>;

    /// Si la versión es la leída; `None` si no.
    async fn editar_etiqueta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosEtiqueta,
    ) -> Result<Option<Etiqueta>, ErrorPersistencia>;

    /// `false` si no existe. Una etiqueta que ya está en notas no se borra (la base lo impide).
    async fn borrar_etiqueta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<bool, ErrorPersistencia>;

    // --- Motivos de cancelación (CFG-04) ------------------------------------------------------------

    /// Los de confirmación, por orden y nombre; con `solo_activos`, sin los desactivados.
    async fn motivos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        solo_activos: bool,
    ) -> Result<Vec<Motivo>, ErrorPersistencia>;

    async fn motivo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Motivo>, ErrorPersistencia>;

    /// Los ID de los motivos activos de confirmación (sin contar sus usos: va en cada cancelado).
    async fn motivos_activos(&self, c: &mut C, empresa: IdEmpresa) -> Result<Vec<i64>, ErrorPersistencia>;

    async fn crear_motivo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        datos: &DatosMotivo,
    ) -> Result<Motivo, ErrorPersistencia>;

    /// Si la versión es la leída; `None` si no.
    async fn editar_motivo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosMotivo,
    ) -> Result<Option<Motivo>, ErrorPersistencia>;

    /// `false` si no existe. Un motivo que ya está en gestiones no se borra (la base lo impide).
    async fn borrar_motivo(&self, c: &mut C, empresa: IdEmpresa, id: i64) -> Result<bool, ErrorPersistencia>;

    // --- Anticipos (GES-17) -------------------------------------------------------------------------

    /// Los anticipos de un pedido, también los anulados, del más viejo al más nuevo.
    async fn anticipos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
    ) -> Result<Vec<Anticipo>, ErrorPersistencia>;

    async fn anticipo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Anticipo>, ErrorPersistencia>;

    async fn registrar_anticipo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
        datos: &DatosAnticipo,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<Anticipo, ErrorPersistencia>;

    /// `false` si no existe o ya estaba anulado.
    async fn anular_anticipo(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia>;
}

// ---------------------------------------------------------------------------------------------------
// Quién trabaja cada pedido (fase 8)
// ---------------------------------------------------------------------------------------------------

/// Las carteras (qué cuentas o países atiende cada persona) y las asignaciones de los pedidos (toma, reparto y a
/// mano). Ver `dominio::asignacion`.
/// GES-18 y GES-19 · Una gestión de seguimiento por guardar, con su momento en la zona de la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NuevoSeguimiento {
    pub(crate) pedido: i64,
    pub(crate) datos: DatosSeguimiento,
    pub(crate) usuario: IdUsuario,
    pub(crate) registrada_en: Timestamp,
    pub(crate) fecha: Date,
    pub(crate) hora: Time,
}

/// GES-18 y GES-19 · Las gestiones de novedades y oficina (`gestion.gestion` con su proceso). Se anulan con
/// [`RepositorioGestion::anular`].
#[async_trait]
pub(crate) trait RepositorioSeguimiento<C: Send>: Send + Sync + fmt::Debug {
    /// Las vigentes de unos pedidos (de los dos procesos), de la más vieja a la más nueva.
    async fn seguimientos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<GestionDeSeguimiento>, ErrorPersistencia>;

    async fn registrar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        nuevo: &NuevoSeguimiento,
    ) -> Result<GestionDeSeguimiento, ErrorPersistencia>;

    /// Una vigente.
    async fn seguimiento(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<GestionDeSeguimiento>, ErrorPersistencia>;
}

#[async_trait]
pub(crate) trait RepositorioAsignacion<C: Send>: Send + Sync + fmt::Debug {
    /// Todas las carteras de la empresa, también las de quienes ya no confirman.
    async fn carteras(&self, c: &mut C, empresa: IdEmpresa) -> Result<Carteras, ErrorPersistencia>;

    /// Cambia la cartera entera de una persona (vacía: ninguna).
    async fn guardar_cartera(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        persona: IdUsuario,
        cartera: &Cartera,
    ) -> Result<(), ErrorPersistencia>;

    /// Las asignaciones de unos pedidos (también las tomas vencidas).
    async fn asignaciones(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<Asignacion>, ErrorPersistencia>;

    /// GES-15 · Toma el pedido para `persona` hasta `vence_en`, si está libre, con una toma vencida o tomado por ella
    /// misma. `false` si otra persona lo tiene: lo decide la base, así dos que lo toman a la vez no se pisan.
    async fn tomar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
        ahora: Timestamp,
        vence_en: Timestamp,
    ) -> Result<bool, ErrorPersistencia>;

    /// Suelta la toma de `persona`, si la tiene. `false` si no la tenía.
    async fn soltar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
    ) -> Result<bool, ErrorPersistencia>;

    /// Asigna cada pedido a su persona (reparto o a mano), encima de lo que tuviera; el reparto no pisa una toma
    /// vigente. Devuelve cuántos asignó.
    async fn asignar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        asignaciones: &[(i64, IdUsuario)],
        origen: Origen,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<u64, ErrorPersistencia>;

    /// Quita lo repartido o asignado a mano a `persona` en un pedido (no su toma). `false` si no lo tenía.
    async fn quitar_de(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
    ) -> Result<bool, ErrorPersistencia>;

    /// Quita las asignaciones de unos pedidos, de cualquier origen. Devuelve cuántas quitó.
    async fn quitar(&self, c: &mut C, empresa: IdEmpresa, pedidos: &[i64]) -> Result<u64, ErrorPersistencia>;

    /// Quita lo repartido (no lo asignado a mano ni las tomas): todo, o solo lo de unos pedidos. Devuelve cuántas
    /// quitó.
    async fn quitar_reparto(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pedidos: Option<&[i64]>,
    ) -> Result<u64, ErrorPersistencia>;
}
