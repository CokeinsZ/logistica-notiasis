//! Puertos: lo que el módulo necesita del exterior, como traits genéricos en el contexto
//! transaccional `C`. Los implementan `infraestructura` (PostgreSQL) y los dobles de las pruebas.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

pub use crate::dominio::DireccionDePedidos;
use crate::dominio::{
    DatosOficina, DatosRecomendacion, DatosTransportadora, DatosTransportadorasDeEmpresa, IdTransportadora,
    OficinaParaContar, Pais, PropuestaContada, Transportadora,
};

/// Un municipio con su departamento, para mostrarlo y elegirlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MunicipioResumen {
    pub(crate) id: i32,
    /// Código oficial (DANE en Colombia).
    pub(crate) codigo: String,
    pub(crate) nombre: String,
    pub(crate) departamento: String,
}

/// La transportadora elegida en una recomendación u oficina.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransportadoraResumen {
    pub(crate) id: i16,
    pub(crate) nombre: String,
    /// Si está en la lista de la empresa (la pudo quitar después de elegirla).
    pub(crate) de_la_empresa: bool,
}

/// Una transportadora con que trabaja la empresa: los datos del catálogo y la nota de la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransportadoraDeEmpresa {
    pub(crate) id: i16,
    pub(crate) pais: String,
    pub(crate) nombre: String,
    /// La plataforma la puede desactivar: sigue en la lista, pero no se elige en registros nuevos.
    pub(crate) activa: bool,
    pub(crate) nota: Option<String>,
}

/// Un producto del catálogo de la empresa, para elegirlo y nombrarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProductoResumen {
    pub(crate) id: i64,
    pub(crate) pais: String,
    pub(crate) nombre: String,
    /// Uno desactivado se conserva donde ya estaba, pero no se elige.
    pub(crate) activo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recomendacion {
    pub(crate) id: i64,
    pub(crate) ciudad: String,
    pub(crate) municipio: Option<MunicipioResumen>,
    /// La de todos los productos, menos los de `por_producto`. `None`: ninguna, solo la de `por_producto`.
    pub(crate) transportadora: Option<TransportadoraResumen>,
    pub(crate) alterna: Option<TransportadoraResumen>,
    pub(crate) nota: Option<String>,
    /// Los productos que van con otra en esta ciudad, juntos los que van igual. Por el nombre del primero.
    pub(crate) por_producto: Vec<RecomendacionDeProductos>,
    pub(crate) version: i32,
}

/// La transportadora de unos productos en una ciudad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecomendacionDeProductos {
    /// Por nombre.
    pub(crate) productos: Vec<ProductoResumen>,
    pub(crate) transportadora: TransportadoraResumen,
    pub(crate) alterna: Option<TransportadoraResumen>,
    pub(crate) nota: Option<String>,
}

impl RecomendacionDeProductos {
    /// Agrega un producto de la ciudad a `lista`, junto a los que van igual (la misma transportadora, alterna y
    /// nota): se guarda uno por uno, y así se muestran y se editan juntos.
    pub(crate) fn juntar(
        lista: &mut Vec<Self>,
        producto: ProductoResumen,
        transportadora: TransportadoraResumen,
        alterna: Option<TransportadoraResumen>,
        nota: Option<String>,
    ) {
        let igual = lista.iter_mut().find(|r| {
            r.transportadora.id == transportadora.id
                && r.alterna.as_ref().map(|a| a.id) == alterna.as_ref().map(|a| a.id)
                && r.nota == nota
        });
        match igual {
            Some(r) => r.productos.push(producto),
            None => lista.push(Self {
                productos: vec![producto],
                transportadora,
                alterna,
                nota,
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Oficina {
    pub(crate) id: i64,
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) municipio: Option<MunicipioResumen>,
    pub(crate) direccion: String,
    pub(crate) transportadora: Option<TransportadoraResumen>,
    pub(crate) nota: Option<String>,
    /// ENV-09 · Cuántos pedidos guardados (los de los últimos 3 meses) van a esta oficina, según el último conteo.
    pub(crate) usos: u32,
    pub(crate) activa: bool,
    pub(crate) version: i32,
}

/// ENV-09 · Una dirección de reclamo en oficina que se repite en los pedidos y no es de ninguna oficina de la lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PropuestaDeOficina {
    pub(crate) id: i64,
    /// El lugar y la dirección para comparar (una propuesta por cada una).
    pub(crate) clave: String,
    /// Como los escribe Dropi, del pedido más reciente.
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) municipio: Option<MunicipioResumen>,
    /// Como llegó en el pedido más reciente.
    pub(crate) direccion: String,
    /// La que llevó más de esos pedidos.
    pub(crate) transportadora: Option<TransportadoraResumen>,
    pub(crate) pedidos: u32,
    pub(crate) ultimo_pedido_en: Timestamp,
    pub(crate) descartada: bool,
}

/// Lo que se guarda de una recomendación o una oficina: los datos validados, el municipio que se
/// reconoció y quién la guarda.
#[derive(Debug)]
pub(crate) struct Guardado<'a, D> {
    pub(crate) datos: &'a D,
    pub(crate) municipio: Option<i32>,
    pub(crate) por: IdUsuario,
}

/// Otro nombre de una ciudad. `departamento` vacío: vale en cualquier departamento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AliasMunicipio {
    pub(crate) pais: String,
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) municipio: MunicipioResumen,
}

/// Una ciudad escrita en recomendaciones u oficinas que no corresponde a ningún municipio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CiudadSinReconocer {
    /// Normalizados (como se guardaría el alias).
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    /// Cómo la escribió alguien (el primero, en orden alfabético).
    pub(crate) ejemplo: String,
    pub(crate) recomendaciones: i64,
    pub(crate) oficinas: i64,
    pub(crate) empresas: i64,
}

/// Catálogos compartidos por todas las empresas: transportadoras, municipios y sus alias.
#[async_trait]
pub(crate) trait CatalogoCompartido<C: Send>: Send + Sync + fmt::Debug {
    /// Ordenadas por país y nombre (sin tildes ni mayúsculas), con sus alias.
    async fn transportadoras(
        &self,
        c: &mut C,
        pais: Option<&Pais>,
        incluir_inactivas: bool,
    ) -> Result<Vec<Transportadora>, ErrorPersistencia>;

    async fn crear_transportadora(
        &self,
        c: &mut C,
        pais: &Pais,
        datos: &DatosTransportadora,
    ) -> Result<IdTransportadora, ErrorPersistencia>;

    /// `false` si no existe.
    async fn editar_transportadora(
        &self,
        c: &mut C,
        id: IdTransportadora,
        datos: &DatosTransportadora,
    ) -> Result<bool, ErrorPersistencia>;

    /// Reemplaza los alias de la transportadora. Devuelve los que ya eran de otra (no se guardan).
    async fn reemplazar_alias(
        &self,
        c: &mut C,
        id: IdTransportadora,
        alias: &[String],
    ) -> Result<Vec<String>, ErrorPersistencia>;

    /// Municipios cuyo nombre (o un alias) contiene el texto, primero los que empiezan por él.
    async fn buscar_municipios(
        &self,
        c: &mut C,
        pais: &Pais,
        texto: &str,
        limite: i64,
    ) -> Result<Vec<MunicipioResumen>, ErrorPersistencia>;

    async fn municipio(
        &self,
        c: &mut C,
        pais: &Pais,
        id: i32,
    ) -> Result<Option<MunicipioResumen>, ErrorPersistencia>;

    /// El municipio de una ciudad escrita por una persona o por Dropi (`envios.resolver_municipio`).
    async fn resolver_municipio(
        &self,
        c: &mut C,
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
    ) -> Result<Option<i32>, ErrorPersistencia>;

    async fn alias_de_municipios(
        &self,
        c: &mut C,
        pais: &Pais,
    ) -> Result<Vec<AliasMunicipio>, ErrorPersistencia>;

    /// Crea o reemplaza el alias (departamento y ciudad se guardan normalizados).
    async fn guardar_alias_municipio(
        &self,
        c: &mut C,
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
        municipio: i32,
        por: IdUsuario,
    ) -> Result<AliasMunicipio, ErrorPersistencia>;

    /// El alias que se borró (`None` si no existía).
    async fn borrar_alias_municipio(
        &self,
        c: &mut C,
        pais: &Pais,
        departamento: &str,
        ciudad: &str,
    ) -> Result<Option<AliasMunicipio>, ErrorPersistencia>;

    /// Vuelve a buscar el municipio de las recomendaciones y oficinas que no lo tienen (de todas las
    /// empresas). Devuelve cuántas se reconocieron.
    async fn reconocer_ciudades(&self, c: &mut C, pais: &Pais) -> Result<u64, ErrorPersistencia>;

    async fn ciudades_sin_reconocer(&self, c: &mut C) -> Result<Vec<CiudadSinReconocer>, ErrorPersistencia>;
}

/// Las transportadoras, recomendaciones y oficinas de cada empresa.
#[async_trait]
pub(crate) trait EnviosDeEmpresa<C: Send>: Send + Sync + fmt::Debug {
    /// Las transportadoras con que trabaja la empresa, por país y nombre (sin tildes ni mayúsculas).
    async fn transportadoras_de_la_empresa(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<TransportadoraDeEmpresa>, ErrorPersistencia>;

    /// Reemplaza la lista de la empresa: quita las que no vienen y guarda la nota de las demás.
    async fn guardar_transportadoras(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        datos: &DatosTransportadorasDeEmpresa,
    ) -> Result<(), ErrorPersistencia>;

    /// Ordenadas por ciudad (sin tildes ni mayúsculas).
    async fn recomendaciones(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<Recomendacion>, ErrorPersistencia>;

    async fn recomendacion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Recomendacion>, ErrorPersistencia>;

    /// Con las transportadoras de sus productos.
    async fn crear_recomendacion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        guardado: Guardado<'_, DatosRecomendacion>,
    ) -> Result<i64, ErrorPersistencia>;

    /// Reemplaza también las transportadoras de sus productos. `false` si la versión ya no es `version` (otra
    /// persona la cambió).
    async fn editar_recomendacion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        guardado: Guardado<'_, DatosRecomendacion>,
    ) -> Result<bool, ErrorPersistencia>;

    /// `false` si no existía.
    async fn borrar_recomendacion(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<bool, ErrorPersistencia>;

    /// Ordenadas por departamento, ciudad y dirección.
    async fn oficinas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        incluir_inactivas: bool,
    ) -> Result<Vec<Oficina>, ErrorPersistencia>;

    async fn oficina(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Oficina>, ErrorPersistencia>;

    async fn crear_oficina(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        guardado: Guardado<'_, DatosOficina>,
    ) -> Result<i64, ErrorPersistencia>;

    /// `false` si la versión ya no es `version` (otra persona la cambió).
    async fn editar_oficina(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        guardado: Guardado<'_, DatosOficina>,
    ) -> Result<bool, ErrorPersistencia>;
}

/// ENV-02 · El catálogo de productos de la empresa: de ahí se eligen los que van con otra transportadora en una ciudad.
#[async_trait]
pub(crate) trait CatalogoDeProductos<C: Send>: Send + Sync + fmt::Debug {
    /// Todos, por nombre: también los desactivados y los de otros países.
    async fn productos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<ProductoResumen>, ErrorPersistencia>;
}

/// ENV-09 · Lo que el módulo necesita de los pedidos para contar los usos de las oficinas y proponer otras. Lo
/// implementa `app` con `pedidos` (que depende de `envios`: así no hay ciclo).
#[async_trait]
pub trait DireccionesDePedidos<C: Send>: Send + Sync + fmt::Debug {
    /// Las direcciones de los pedidos guardados (sin retirar) de la empresa que contienen alguna de las frases
    /// (comparadas sin tildes ni mayúsculas), agrupadas por dirección, lugar y transportadora.
    async fn direcciones(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        frases: &[String],
    ) -> Result<Vec<DireccionDePedidos>, ErrorPersistencia>;
}

/// ENV-09 · Los usos de las oficinas y las oficinas propuestas de cada empresa.
#[async_trait]
pub(crate) trait UsosDeOficinas<C: Send>: Send + Sync + fmt::Debug {
    /// Todas las oficinas de la empresa, también las desactivadas.
    async fn oficinas_para_contar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<OficinaParaContar>, ErrorPersistencia>;

    /// Guarda los usos que cambiaron (sin cambiar la versión de las oficinas). Devuelve cuántas cambiaron.
    async fn guardar_usos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        usos: &[(i64, u32)],
    ) -> Result<u64, ErrorPersistencia>;

    /// Suma pedidos a los usos de una oficina (los de las propuestas que se convirtieron en ella).
    async fn sumar_usos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        oficina: i64,
        pedidos: u32,
    ) -> Result<(), ErrorPersistencia>;

    /// Las propuestas de la empresa, también las descartadas: de la de más pedidos a la de menos.
    async fn propuestas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Vec<PropuestaDeOficina>, ErrorPersistencia>;

    async fn propuesta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<PropuestaDeOficina>, ErrorPersistencia>;

    /// Crea o actualiza las propuestas por su clave (una descartada sigue descartada). Devuelve cuántas cambiaron.
    async fn guardar_propuestas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        propuestas: &[PropuestaContada],
    ) -> Result<u64, ErrorPersistencia>;

    /// Devuelve cuántas se borraron.
    async fn borrar_propuestas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        ids: &[i64],
    ) -> Result<u64, ErrorPersistencia>;

    /// `false` si no existe o ya estaba descartada.
    async fn descartar_propuesta(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia>;
}
