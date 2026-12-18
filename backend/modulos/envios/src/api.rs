//! Fachada del módulo para otros módulos y la raíz de composición: lo único que pueden usar de
//! `envios`: sembrar los ejemplos de una empresa nueva, reconocer municipios y transportadoras (lo
//! usa `pedidos` al registrar los pedidos de Dropi), el nombre y el rastreo de una transportadora (los
//! mensajes de WhatsApp de `gestion`), las oficinas de la ciudad de un pedido (ENV-08, la ficha y el seguimiento
//! de `gestion`) y la revisión de los usos de las oficinas y sus propuestas (ENV-09, el worker cada hora, con las
//! direcciones de los pedidos que entrega `app` por [`DireccionesDePedidos`]).

use notificaciones::api::EventosPg;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::UnidadDeTrabajo;

pub use crate::aplicacion::RevisionDeOficinas;
pub use crate::aplicacion::puertos::{DireccionDePedidos, DireccionesDePedidos};
use crate::infraestructura::envios_pg::EnviosPg;

/// ENV-07 · Siembra en una empresa nueva las recomendaciones y oficinas de ejemplo, con sus
/// transportadoras en la lista de la empresa, dentro de la transacción que la crea. La llama `app` al
/// reaccionar a la creación de la empresa, si quien la crea pidió los ejemplos.
pub async fn sembrar_ejemplos(c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<(), ErrorPersistencia> {
    crate::infraestructura::semilla::sembrar(c, empresa).await
}

/// ENV-06 · El municipio de cada lugar (departamento y ciudad, como los escribe Dropi) de un país, en el
/// mismo orden. `None` si no se reconoce o es ambiguo. Lo usa `pedidos` al registrar cada página.
pub async fn resolver_municipios(
    c: &mut UnidadDeTrabajo,
    pais: &str,
    lugares: &[(&str, &str)],
) -> Result<Vec<Option<i32>>, ErrorPersistencia> {
    crate::infraestructura::catalogo_pg::resolver_municipios(c, pais, lugares).await
}

/// ENV-05 · La transportadora de cada nombre (con los alias de Dropi) de un país, en el mismo orden.
/// `None` si no se reconoce.
pub async fn resolver_transportadoras(
    c: &mut UnidadDeTrabajo,
    pais: &str,
    nombres: &[&str],
) -> Result<Vec<Option<i16>>, ErrorPersistencia> {
    crate::infraestructura::catalogo_pg::resolver_transportadoras(c, pais, nombres).await
}

/// ENV-08 · Una oficina de la empresa donde el cliente puede reclamar su pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OficinaDeLaCiudad {
    pub id: i64,
    /// Como se copia en Dropi.
    pub direccion: String,
    pub ciudad: String,
    pub departamento: String,
    pub transportadora_id: Option<i16>,
    pub transportadora: Option<String>,
    pub nota: Option<String>,
}

/// Lo que se sabe del lugar de un pedido para buscarle oficinas o la transportadora recomendada.
#[derive(Debug, Clone, Copy)]
pub struct LugarDelPedido<'a> {
    /// El municipio reconocido (ENV-06), si lo hay.
    pub municipio: Option<i32>,
    /// Como los escribe Dropi.
    pub departamento: &'a str,
    pub ciudad: &'a str,
    /// La transportadora reconocida del pedido: sus oficinas van primero (no cambia la recomendación).
    pub transportadora: Option<i16>,
}

/// ENV-08 · Hasta 20 oficinas activas de la empresa en la ciudad de un pedido: las de su municipio o las de la
/// ciudad escrita igual (sin tildes ni mayúsculas, y del mismo departamento si los dos lo dicen). Primero las de
/// la transportadora del pedido, luego las más usadas.
pub async fn oficinas_de_la_ciudad(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    lugar: LugarDelPedido<'_>,
) -> Result<Vec<OficinaDeLaCiudad>, ErrorPersistencia> {
    crate::infraestructura::envios_pg::oficinas_de_la_ciudad(c, empresa, lugar).await
}

/// Una transportadora del catálogo, por su id y su nombre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportadoraConNombre {
    pub id: i16,
    pub nombre: String,
}

/// ENV-12 · Lo que la empresa recomienda en la ciudad de un pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecomendacionParaElPedido {
    /// Como la escribió la empresa.
    pub ciudad: String,
    /// La de los demás productos. `None`: la ciudad no tiene una para todos (solo la de algunos productos), así que
    /// los productos que no están en `por_producto` no tienen transportadora recomendada allí.
    pub transportadora: Option<TransportadoraConNombre>,
    /// La alterna de la de la ciudad (sin ella, no hay).
    pub alterna: Option<TransportadoraConNombre>,
    pub nota: Option<String>,
    /// Los productos del pedido que van con otra transportadora en esa ciudad: juntos los que van igual (misma
    /// transportadora, alterna y nota), en el orden en que se pidieron.
    pub por_producto: Vec<ProductosConOtraTransportadora>,
}

/// Unos productos que en una ciudad van con otra transportadora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductosConOtraTransportadora {
    /// IDs del catálogo de la empresa.
    pub productos: Vec<i64>,
    pub transportadora: TransportadoraConNombre,
    pub alterna: Option<TransportadoraConNombre>,
    pub nota: Option<String>,
}

/// ENV-12 · La recomendación de la empresa para la ciudad de un pedido: la de su municipio o, si no, la de la
/// ciudad escrita igual (sin tildes ni mayúsculas) que no sea de otro municipio. Con ella, la de los `productos` del
/// pedido (IDs del catálogo) que van con otra allí. `None` si la empresa no recomienda nada en esa ciudad (o, si la
/// ciudad no tiene una para todos, nada para los productos del pedido).
pub async fn recomendacion_del_pedido(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    lugar: LugarDelPedido<'_>,
    productos: &[i64],
) -> Result<Option<RecomendacionParaElPedido>, ErrorPersistencia> {
    crate::infraestructura::envios_pg::recomendacion_del_pedido(c, empresa, lugar, productos).await
}

/// Una transportadora del catálogo como la necesita un mensaje al cliente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportadoraParaMensajes {
    pub nombre: String,
    /// La página de rastreo, con `{guia}` donde va el número de guía.
    pub url_rastreo: Option<String>,
}

/// NOT-10 · El nombre y la página de rastreo de una transportadora del catálogo (la que se reconoció en un
/// pedido). `None` si no existe.
pub async fn transportadora(
    c: &mut UnidadDeTrabajo,
    id: i16,
) -> Result<Option<TransportadoraParaMensajes>, ErrorPersistencia> {
    Ok(crate::infraestructura::catalogo_pg::nombre_y_rastreo(c, id)
        .await?
        .map(|(nombre, url_rastreo)| TransportadoraParaMensajes { nombre, url_rastreo }))
}

/// ENV-09 · Cuenta los usos de las oficinas de la empresa y renueva sus propuestas con las direcciones de sus
/// pedidos guardados (si algo cambió, las pantallas abiertas recargan). Va en la transacción del llamador, con el
/// alcance de sistema de la empresa: lo llama el worker cada hora y `app` después del borrado mensual.
pub async fn revisar_oficinas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    direcciones: &dyn DireccionesDePedidos<UnidadDeTrabajo>,
) -> Result<RevisionDeOficinas, ErrorPersistencia> {
    crate::aplicacion::revisar(&EnviosPg, direcciones, &EventosPg, c, empresa).await
}

/// EMP-19 · Lo de este módulo para la exportación de la empresa: un CSV por tabla, sin secretos. En la
/// transacción de quien exporta.
pub async fn exportar(
    c: &mut plataforma::base_datos::UnidadDeTrabajo,
    empresa: nucleo::IdEmpresa,
) -> Result<Vec<plataforma::exportacion::ArchivoExportado>, nucleo::ErrorPersistencia> {
    let mut archivos = plataforma::exportacion::tablas(
        c,
        empresa,
        &[
            (
                "envios/transportadoras_de_la_empresa.csv",
                "envios.transportadora_de_empresa",
                &[],
            ),
            ("envios/recomendaciones.csv", "envios.recomendacion", &[]),
            (
                "envios/recomendaciones_por_producto.csv",
                "envios.recomendacion_producto",
                &[],
            ),
            ("envios/oficinas.csv", "envios.oficina", &[]),
            ("envios/oficinas_propuestas.csv", "envios.oficina_propuesta", &[]),
        ],
    )
    .await?;
    // Los catálogos de la plataforma, para leer los `transportadora_id` y `municipio_id` de las demás tablas.
    archivos.push(
        plataforma::exportacion::consulta(
            c,
            None,
            "envios/catalogo_de_transportadoras.csv",
            "SELECT id::text AS id, pais::text AS pais, nombre, url_rastreo, activa::text AS activa \
             FROM envios.transportadora ORDER BY id",
        )
        .await?,
    );
    archivos.push(
        plataforma::exportacion::consulta(
            c,
            None,
            "envios/catalogo_de_municipios.csv",
            "SELECT m.id::text AS id, d.pais::text AS pais, d.codigo::text AS codigo_departamento, \
             d.nombre AS departamento, m.codigo::text AS codigo, m.nombre \
             FROM envios.municipio m JOIN envios.departamento d ON d.id = m.departamento_id ORDER BY m.id",
        )
        .await?,
    );
    Ok(archivos)
}
