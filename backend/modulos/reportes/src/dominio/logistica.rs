//! LOG-01 a LOG-08 y LOG-10 · La logística (fase 13, lo que se toma de Optimux): los pedidos confirmados de un periodo
//! en un árbol de cuatro niveles (producto, transportadora, departamento y ciudad, en el orden de cada vista), con su
//! volumen, cómo terminaron, sus tiempos, sus dos efectividades y su dinero. Reglas puras: reciben las hojas del árbol
//! (los pedidos ya agrupados por producto, transportadora, departamento y ciudad, de hoy y de lo borrado) y arman lo que
//! se pide.
//!
//! - **La base**: los pedidos creados en el periodo que se confirmaron (ni pendientes ni cancelados: los
//!   «confirmados» del tablero), en la tienda y la moneda de trabajo.
//! - **El producto** de un pedido es el principal: el de más unidades (a igual, el primero). Así cada pedido está en una
//!   sola hoja y cada nivel suma lo mismo que sus hijos, en todas las vistas.
//! - **Efectividad**: entregados ÷ terminados (entregados, devueltos y perdidos), la del tablero, ENV-10 y REP-06.
//!   **Sobre confirmados**: entregados ÷ confirmados. **% de devolución**: devueltos ÷ confirmados.
//! - **Tiempos**: el promedio, ponderado por los pedidos que se midieron (la suma de segundos ÷ cuántos).
//! - **Dinero**: el flete promedio de los confirmados, cuántos van con y sin recaudo, y la ganancia neta: la ganancia
//!   de los entregados menos los fletes de los devueltos (como la rentabilidad por producto, DIN-07).

use std::collections::BTreeMap;

use jiff::ToSpan;
use jiff::civil::Date;

use super::Periodo;

/// Un nivel del árbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Dimension {
    Producto,
    Transportadora,
    Departamento,
    Ciudad,
}

impl Dimension {
    /// Los cuatro niveles de la vista que empieza por esta dimensión (los de Optimux).
    pub(crate) const fn niveles(self) -> [Self; 4] {
        use Dimension::*;
        match self {
            Producto => [Producto, Transportadora, Departamento, Ciudad],
            Transportadora => [Transportadora, Departamento, Ciudad, Producto],
            Departamento => [Departamento, Ciudad, Transportadora, Producto],
            Ciudad => [Ciudad, Transportadora, Producto, Departamento],
        }
    }
}

/// Un tiempo medido en unos pedidos: la suma de segundos y en cuántos se midió.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Tiempo {
    pub(crate) segundos: i64,
    pub(crate) medidos: u32,
}

impl Tiempo {
    fn sumar(&mut self, otro: Self) {
        self.segundos += otro.segundos;
        self.medidos += otro.medidos;
    }

    /// El promedio en días (ponderado por los medidos). `None` si no se midió ninguno.
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn dias(&self) -> Option<f64> {
        (self.medidos > 0).then(|| self.segundos as f64 / f64::from(self.medidos) / 86_400.0)
    }
}

/// Lo que se cuenta de los pedidos de un grupo de hoy en una hoja (como sale de la base).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ConteoDeGrupo {
    pub(crate) grupo: String,
    pub(crate) pedidos: u32,
    pub(crate) con_recaudo: u32,
    pub(crate) sin_recaudo: u32,
    /// La suma de sus totales.
    pub(crate) valor: i64,
    pub(crate) flete: i64,
    pub(crate) ganancia: i64,
    pub(crate) con_ganancia: u32,
    pub(crate) confirmar: Tiempo,
    pub(crate) despachar: Tiempo,
    pub(crate) entregar: Tiempo,
    pub(crate) devolver: Tiempo,
    /// Desde que salió hasta ahora, de los que siguen en camino, en oficina o en novedad.
    pub(crate) en_curso: Tiempo,
}

/// Lo que se suma de unos pedidos confirmados (una hoja, una fila o el total). Todo es aditivo: los promedios y los
/// porcentajes se calculan al final, así un nivel da lo mismo que la suma de sus hijos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Medidas {
    pub(crate) pedidos: u32,
    /// Por despachar, en camino, en oficina, en novedad o sin un estado conocido.
    pub(crate) en_curso: u32,
    pub(crate) entregados: u32,
    pub(crate) devueltos: u32,
    /// Indemnizados o perdidos.
    pub(crate) perdidos: u32,
    pub(crate) con_recaudo: u32,
    pub(crate) sin_recaudo: u32,
    /// La suma de los totales de todos, en la unidad menor.
    pub(crate) valor: i64,
    /// Los fletes de todos, en la unidad menor.
    pub(crate) flete: i64,
    /// Los fletes de los devueltos (las devoluciones cobradas).
    pub(crate) flete_devueltos: i64,
    /// La ganancia de los entregados que la tienen (la exacta de Dropi o la estimada).
    pub(crate) ganancia_entregados: i64,
    pub(crate) entregados_con_ganancia: u32,
    /// CAJ-04 · Los fletes de lo que sigue en curso: lo que se pagaría si se devuelve.
    pub(crate) flete_en_curso: i64,
    /// CAJ-04 · La ganancia de lo que sigue en curso (de los que la tienen): lo que dejaría si se entrega.
    pub(crate) ganancia_en_curso: i64,
    pub(crate) confirmar: Tiempo,
    pub(crate) despachar: Tiempo,
    pub(crate) entregar: Tiempo,
    pub(crate) devolver: Tiempo,
    pub(crate) tiempo_en_curso: Tiempo,
}

#[allow(clippy::cast_precision_loss)]
fn por_ciento(parte: u32, total: u32) -> Option<f64> {
    (total > 0).then(|| f64::from(parte) * 100.0 / f64::from(total))
}

impl Medidas {
    /// Las medidas de los pedidos de un grupo de hoy.
    pub(crate) fn de(c: &ConteoDeGrupo) -> Self {
        let mut m = Self {
            pedidos: c.pedidos,
            con_recaudo: c.con_recaudo,
            sin_recaudo: c.sin_recaudo,
            valor: c.valor,
            flete: c.flete,
            confirmar: c.confirmar,
            despachar: c.despachar,
            entregar: c.entregar,
            devolver: c.devolver,
            tiempo_en_curso: c.en_curso,
            ..Self::default()
        };
        match c.grupo.as_str() {
            "entregado" => {
                m.entregados = c.pedidos;
                m.ganancia_entregados = c.ganancia;
                m.entregados_con_ganancia = c.con_ganancia;
            }
            "devolucion" => {
                m.devueltos = c.pedidos;
                m.flete_devueltos = c.flete;
            }
            "indemnizado_perdido" => m.perdidos = c.pedidos,
            _ => {
                m.en_curso = c.pedidos;
                m.flete_en_curso = c.flete;
                m.ganancia_en_curso = c.ganancia;
            }
        }
        m
    }

    pub(crate) fn sumar(&mut self, o: &Self) {
        self.pedidos += o.pedidos;
        self.en_curso += o.en_curso;
        self.entregados += o.entregados;
        self.devueltos += o.devueltos;
        self.perdidos += o.perdidos;
        self.con_recaudo += o.con_recaudo;
        self.sin_recaudo += o.sin_recaudo;
        self.valor += o.valor;
        self.flete += o.flete;
        self.flete_devueltos += o.flete_devueltos;
        self.ganancia_entregados += o.ganancia_entregados;
        self.entregados_con_ganancia += o.entregados_con_ganancia;
        self.flete_en_curso += o.flete_en_curso;
        self.ganancia_en_curso += o.ganancia_en_curso;
        self.confirmar.sumar(o.confirmar);
        self.despachar.sumar(o.despachar);
        self.entregar.sumar(o.entregar);
        self.devolver.sumar(o.devolver);
        self.tiempo_en_curso.sumar(o.tiempo_en_curso);
    }

    /// Entregados, devueltos y perdidos.
    pub(crate) fn terminados(&self) -> u32 {
        self.entregados + self.devueltos + self.perdidos
    }

    /// LOG-03 · Entregados ÷ terminados, en %.
    pub(crate) fn efectividad(&self) -> Option<f64> {
        por_ciento(self.entregados, self.terminados())
    }

    /// LOG-03 · Entregados ÷ confirmados, en %.
    pub(crate) fn efectividad_sobre_confirmados(&self) -> Option<f64> {
        por_ciento(self.entregados, self.pedidos)
    }

    /// Devueltos ÷ confirmados, en %.
    pub(crate) fn devolucion(&self) -> Option<f64> {
        por_ciento(self.devueltos, self.pedidos)
    }

    /// LOG-07 · El flete promedio de los confirmados, en la unidad menor.
    pub(crate) fn flete_promedio(&self) -> Option<i64> {
        (self.pedidos > 0).then(|| (self.flete + i64::from(self.pedidos) / 2) / i64::from(self.pedidos))
    }

    /// LOG-07 · La ganancia de los entregados menos los fletes de los devueltos, en la unidad menor.
    pub(crate) fn ganancia_neta(&self) -> i64 {
        self.ganancia_entregados - self.flete_devueltos
    }
}

/// Una hoja del árbol: los pedidos de un producto principal, una transportadora, un departamento y una ciudad, en una
/// moneda (de un grupo de hoy, o ya sumados).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hoja {
    pub(crate) moneda: String,
    pub(crate) producto_id_externo: Option<i64>,
    pub(crate) nombre_producto: String,
    pub(crate) transportadora: String,
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) medidas: Medidas,
}

/// El valor de una hoja en una dimensión: su clave (la que se usa en las rutas y los filtros), su nombre y, de una
/// ciudad, su departamento.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Valor {
    pub(crate) clave: String,
    pub(crate) nombre: String,
    pub(crate) detalle: Option<String>,
}

/// Separa la ciudad de su departamento en su clave (dos ciudades con el mismo nombre son distintas).
const SEPARADOR: char = '\u{1f}';

impl Hoja {
    pub(crate) fn valor(&self, d: Dimension) -> Valor {
        match d {
            Dimension::Producto => Valor {
                clave: clave_de_producto(self.producto_id_externo, &self.nombre_producto),
                nombre: self.nombre_producto.clone(),
                detalle: None,
            },
            Dimension::Transportadora => Valor {
                clave: self.transportadora.clone(),
                nombre: self.transportadora.clone(),
                detalle: None,
            },
            Dimension::Departamento => Valor {
                clave: self.departamento.clone(),
                nombre: self.departamento.clone(),
                detalle: None,
            },
            Dimension::Ciudad => Valor {
                clave: format!("{}{SEPARADOR}{}", self.ciudad, self.departamento),
                nombre: self.ciudad.clone(),
                detalle: Some(self.departamento.clone()),
            },
        }
    }
}

/// La clave de un producto: su ID en el origen o, si no lo tiene, su nombre.
pub(crate) fn clave_de_producto(id: Option<i64>, nombre: &str) -> String {
    id.map_or_else(|| format!("nombre:{nombre}"), |id| id.to_string())
}

/// LOG-06 · Los valores elegidos de cada dimensión (vacío: todos).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Filtros {
    pub(crate) productos: Vec<String>,
    pub(crate) transportadoras: Vec<String>,
    pub(crate) departamentos: Vec<String>,
    pub(crate) ciudades: Vec<String>,
}

impl Filtros {
    fn elegidos(&self, d: Dimension) -> &[String] {
        match d {
            Dimension::Producto => &self.productos,
            Dimension::Transportadora => &self.transportadoras,
            Dimension::Departamento => &self.departamentos,
            Dimension::Ciudad => &self.ciudades,
        }
    }

    fn deja(&self, hoja: &Hoja) -> bool {
        [
            Dimension::Producto,
            Dimension::Transportadora,
            Dimension::Departamento,
            Dimension::Ciudad,
        ]
        .into_iter()
        .all(|d| {
            let elegidos = self.elegidos(d);
            elegidos.is_empty() || elegidos.contains(&hoja.valor(d).clave)
        })
    }
}

/// LOG-10 · Una cifra por la que se filtran las filas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cifra {
    Efectividad,
    Devolucion,
    Confirmados,
    /// En la unidad menor.
    FletePromedio,
    /// En la unidad menor.
    GananciaNeta,
}

/// LOG-10 · Un rango de una cifra, con sus dos extremos incluidos (sin uno: abierto).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rango {
    pub(crate) cifra: Cifra,
    pub(crate) minimo: Option<f64>,
    pub(crate) maximo: Option<f64>,
}

impl Rango {
    #[allow(clippy::cast_precision_loss)]
    fn deja(&self, m: &Medidas) -> bool {
        let valor = match self.cifra {
            Cifra::Efectividad => m.efectividad(),
            Cifra::Devolucion => m.devolucion(),
            Cifra::Confirmados => Some(f64::from(m.pedidos)),
            Cifra::FletePromedio => m.flete_promedio().map(|f| f as f64),
            Cifra::GananciaNeta => Some(m.ganancia_neta() as f64),
        };
        valor
            .is_some_and(|v| self.minimo.is_none_or(|min| v >= min) && self.maximo.is_none_or(|max| v <= max))
    }
}

/// Una fila de un nivel: su valor, sus medidas y, si se compara, las del periodo comparado (cero si no tenía).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fila {
    pub(crate) valor: Valor,
    pub(crate) medidas: Medidas,
    pub(crate) antes: Option<Medidas>,
}

/// Un nivel del árbol: sus filas (de más a menos confirmados) y su total (la suma de las filas: la fila de arriba, o el
/// total general en el primer nivel).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Nivel {
    pub(crate) dimension: Dimension,
    /// Cuántos niveles hay debajo (0 en el último).
    pub(crate) debajo: usize,
    pub(crate) filas: Vec<Fila>,
    pub(crate) total: Medidas,
    pub(crate) total_antes: Option<Medidas>,
}

/// Lo que se pide de un nivel.
#[derive(Debug, Clone, Default)]
pub(crate) struct Pedido<'a> {
    /// Las claves de los niveles de arriba, en orden (vacía: el primer nivel).
    pub(crate) ruta: &'a [String],
    pub(crate) filtros: Filtros,
    /// Solo en el primer nivel: las filas de abajo componen la suya.
    pub(crate) rango: Option<Rango>,
}

/// La ruta tiene más niveles de los que hay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RutaInvalida;

/// Las hojas sumadas por su valor en una dimensión, por su clave. Un mismo producto puede llegar con dos nombres (si lo
/// renombraron en el origen): vale el de su primera hoja.
fn agrupar<'a>(hojas: impl Iterator<Item = &'a Hoja>, d: Dimension) -> BTreeMap<String, (Valor, Medidas)> {
    let mut grupos: BTreeMap<String, (Valor, Medidas)> = BTreeMap::new();
    for h in hojas {
        let valor = h.valor(d);
        grupos
            .entry(valor.clave.clone())
            .or_insert_with(|| (valor, Medidas::default()))
            .1
            .sumar(&h.medidas);
    }
    grupos
}

fn dentro<'a>(
    hojas: &'a [Hoja],
    niveles: [Dimension; 4],
    pedido: &'a Pedido<'_>,
) -> impl Iterator<Item = &'a Hoja> + 'a {
    hojas.iter().filter(move |h| {
        pedido.filtros.deja(h)
            && pedido
                .ruta
                .iter()
                .zip(niveles)
                .all(|(clave, d)| h.valor(d).clave == *clave)
    })
}

/// LOG-01, LOG-04 y LOG-05 · Un nivel de la vista: las filas de la dimensión que sigue a la ruta, con su total y, si se
/// compara (`antes`), lo del periodo comparado. Con un rango (LOG-10), solo las filas del primer nivel que caen en él, y
/// el total es el de esas.
pub(crate) fn nivel(
    hojas: &[Hoja],
    antes: Option<&[Hoja]>,
    vista: Dimension,
    pedido: &Pedido<'_>,
) -> Result<Nivel, RutaInvalida> {
    let niveles = vista.niveles();
    let profundidad = pedido.ruta.len();
    let dimension = *niveles.get(profundidad).ok_or(RutaInvalida)?;
    let mut ahora = agrupar(dentro(hojas, niveles, pedido), dimension);
    let mut entonces = antes.map(|a| agrupar(dentro(a, niveles, pedido), dimension));
    if profundidad == 0
        && let Some(rango) = pedido.rango
    {
        ahora.retain(|_, (_, m)| rango.deja(m));
        if let Some(e) = entonces.as_mut() {
            e.retain(|clave, _| ahora.contains_key(clave));
        }
    }
    let sumar_todo = |grupos: &BTreeMap<String, (Valor, Medidas)>| {
        let mut t = Medidas::default();
        for (_, m) in grupos.values() {
            t.sumar(m);
        }
        t
    };
    let total = sumar_todo(&ahora);
    let total_antes = entonces.as_ref().map(sumar_todo);
    let mut filas: Vec<Fila> = ahora
        .into_iter()
        .map(|(clave, (valor, medidas))| Fila {
            antes: entonces
                .as_ref()
                .map(|e| e.get(&clave).map(|(_, m)| *m).unwrap_or_default()),
            valor,
            medidas,
        })
        .collect();
    filas.sort_by(|a, b| {
        b.medidas
            .pedidos
            .cmp(&a.medidas.pedidos)
            .then_with(|| a.valor.cmp(&b.valor))
    });
    Ok(Nivel {
        dimension,
        debajo: niveles.len() - profundidad - 1,
        filas,
        total,
        total_antes,
    })
}

/// Una fila del árbol completo: su nivel (0 el primero) y las claves de los de arriba.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FilaDelArbol {
    pub(crate) nivel: usize,
    pub(crate) dimension: Dimension,
    pub(crate) fila: Fila,
}

/// LOG-09 · El árbol completo de la vista, en orden (cada fila seguida de las suyas), para el Excel.
pub(crate) fn arbol(
    hojas: &[Hoja],
    antes: Option<&[Hoja]>,
    vista: Dimension,
    pedido: &Pedido<'_>,
) -> Vec<FilaDelArbol> {
    let mut salida = Vec::new();
    agregar_debajo(hojas, antes, vista, pedido, &mut salida);
    salida
}

fn agregar_debajo(
    hojas: &[Hoja],
    antes: Option<&[Hoja]>,
    vista: Dimension,
    pedido: &Pedido<'_>,
    salida: &mut Vec<FilaDelArbol>,
) {
    let Ok(n) = nivel(hojas, antes, vista, pedido) else {
        return;
    };
    for fila in n.filas {
        let clave = fila.valor.clave.clone();
        salida.push(FilaDelArbol {
            nivel: pedido.ruta.len(),
            dimension: n.dimension,
            fila,
        });
        if n.debajo > 0 {
            let mut ruta = pedido.ruta.to_vec();
            ruta.push(clave);
            let hijo = Pedido {
                ruta: &ruta,
                filtros: pedido.filtros.clone(),
                rango: None,
            };
            agregar_debajo(hojas, antes, vista, &hijo, salida);
        }
    }
}

/// LOG-09 y LOG-11 · Una columna de la tabla (y del Excel), en su orden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Columna {
    Confirmados,
    PorcentajeDelTotal,
    EnCurso,
    Entregados,
    Devueltos,
    Perdidos,
    Efectividad,
    EfectividadSobreConfirmados,
    Devolucion,
    DiasHastaConfirmar,
    DiasHastaDespachar,
    DiasHastaEntregar,
    DiasHastaDevolver,
    DiasEnCurso,
    FletePromedio,
    ConRecaudo,
    SinRecaudo,
    GananciaNeta,
}

/// El valor de una columna en una fila.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ValorDeColumna {
    Pedidos(u32),
    /// En %, sin dato si no hay de qué.
    Porcentaje(Option<f64>),
    Dias(Option<f64>),
    /// En la unidad menor de la moneda.
    Dinero(Option<i64>),
}

impl Columna {
    pub(crate) const TODAS: [Self; 18] = [
        Self::Confirmados,
        Self::PorcentajeDelTotal,
        Self::EnCurso,
        Self::Entregados,
        Self::Devueltos,
        Self::Perdidos,
        Self::Efectividad,
        Self::EfectividadSobreConfirmados,
        Self::Devolucion,
        Self::DiasHastaConfirmar,
        Self::DiasHastaDespachar,
        Self::DiasHastaEntregar,
        Self::DiasHastaDevolver,
        Self::DiasEnCurso,
        Self::FletePromedio,
        Self::ConRecaudo,
        Self::SinRecaudo,
        Self::GananciaNeta,
    ];

    pub(crate) const fn titulo(self) -> &'static str {
        match self {
            Self::Confirmados => "Confirmados",
            Self::PorcentajeDelTotal => "% del total",
            Self::EnCurso => "En curso",
            Self::Entregados => "Entregados",
            Self::Devueltos => "Devueltos",
            Self::Perdidos => "Perdidos",
            Self::Efectividad => "Efectividad",
            Self::EfectividadSobreConfirmados => "Entregados de los confirmados",
            Self::Devolucion => "% de devolución",
            Self::DiasHastaConfirmar => "Días hasta confirmar",
            Self::DiasHastaDespachar => "Días hasta despachar",
            Self::DiasHastaEntregar => "Días hasta entregar",
            Self::DiasHastaDevolver => "Días hasta devolver",
            Self::DiasEnCurso => "Días en curso",
            Self::FletePromedio => "Flete promedio",
            Self::ConRecaudo => "Con recaudo",
            Self::SinRecaudo => "Sin recaudo",
            Self::GananciaNeta => "Ganancia neta",
        }
    }

    /// Las de dinero se ven con `ver_valores`.
    pub(crate) const fn es_dinero(self) -> bool {
        matches!(
            self,
            Self::FletePromedio | Self::ConRecaudo | Self::SinRecaudo | Self::GananciaNeta
        )
    }

    /// El valor de la columna en unas medidas; `del_total`: las de su nivel (para el % del total).
    pub(crate) fn valor(self, m: &Medidas, del_total: &Medidas) -> ValorDeColumna {
        use ValorDeColumna::{Dias, Dinero, Pedidos, Porcentaje};
        match self {
            Self::Confirmados => Pedidos(m.pedidos),
            Self::PorcentajeDelTotal => Porcentaje(por_ciento(m.pedidos, del_total.pedidos)),
            Self::EnCurso => Pedidos(m.en_curso),
            Self::Entregados => Pedidos(m.entregados),
            Self::Devueltos => Pedidos(m.devueltos),
            Self::Perdidos => Pedidos(m.perdidos),
            Self::Efectividad => Porcentaje(m.efectividad()),
            Self::EfectividadSobreConfirmados => Porcentaje(m.efectividad_sobre_confirmados()),
            Self::Devolucion => Porcentaje(m.devolucion()),
            Self::DiasHastaConfirmar => Dias(m.confirmar.dias()),
            Self::DiasHastaDespachar => Dias(m.despachar.dias()),
            Self::DiasHastaEntregar => Dias(m.entregar.dias()),
            Self::DiasHastaDevolver => Dias(m.devolver.dias()),
            Self::DiasEnCurso => Dias(m.tiempo_en_curso.dias()),
            Self::FletePromedio => Dinero(m.flete_promedio()),
            Self::ConRecaudo => Pedidos(m.con_recaudo),
            Self::SinRecaudo => Pedidos(m.sin_recaudo),
            Self::GananciaNeta => Dinero(Some(m.ganancia_neta())),
        }
    }
}

/// LOG-06 · Lo que se puede elegir en los filtros: los valores de cada dimensión en las hojas, por nombre.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Opciones {
    pub(crate) productos: Vec<Valor>,
    pub(crate) transportadoras: Vec<Valor>,
    pub(crate) departamentos: Vec<Valor>,
    pub(crate) ciudades: Vec<Valor>,
}

pub(crate) fn opciones(hojas: &[Hoja]) -> Opciones {
    let valores = |d: Dimension| {
        let mut v: Vec<Valor> = agrupar(hojas.iter(), d)
            .into_values()
            .map(|(valor, _)| valor)
            .collect();
        v.sort_by(|a, b| a.nombre.cmp(&b.nombre).then_with(|| a.detalle.cmp(&b.detalle)));
        v
    };
    Opciones {
        productos: valores(Dimension::Producto),
        transportadoras: valores(Dimension::Transportadora),
        departamentos: valores(Dimension::Departamento),
        ciudades: valores(Dimension::Ciudad),
    }
}

/// Las monedas de las hojas, por su código.
pub(crate) fn monedas(hojas: &[Hoja]) -> Vec<String> {
    let mut m: Vec<String> = hojas.iter().map(|h| h.moneda.clone()).collect();
    m.sort();
    m.dedup();
    m
}

/// El mes elegido para comparar no es anterior al periodo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MesInvalido;

/// LOG-05 · El mismo rango de días en el mes elegido: el periodo corrido tantos meses como haya del mes elegido al del
/// primer día del periodo (un día que ese mes no tiene queda en su último día: 31 de marzo → 28 de febrero).
pub(crate) fn periodo_comparado(periodo: Periodo, ano: i16, mes: i8) -> Result<Periodo, MesInvalido> {
    let meses = (i32::from(periodo.desde.year()) * 12 + i32::from(periodo.desde.month()))
        - (i32::from(ano) * 12 + i32::from(mes));
    if meses <= 0 || !(1..=12).contains(&mes) {
        return Err(MesInvalido);
    }
    let correr = |d: Date| d.checked_sub(meses.months()).map_err(|_| MesInvalido);
    Ok(Periodo {
        desde: correr(periodo.desde)?,
        hasta: correr(periodo.hasta)?,
    })
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;

    fn conteo(grupo: &str, pedidos: u32) -> ConteoDeGrupo {
        ConteoDeGrupo {
            grupo: grupo.into(),
            pedidos,
            flete: i64::from(pedidos) * 10_000,
            ..ConteoDeGrupo::default()
        }
    }

    fn hoja(producto: i64, transportadora: &str, ciudad: &str, m: Medidas) -> Hoja {
        Hoja {
            moneda: "COP".into(),
            producto_id_externo: Some(producto),
            nombre_producto: format!("Producto {producto}"),
            transportadora: transportadora.into(),
            departamento: "ANTIOQUIA".into(),
            ciudad: ciudad.into(),
            medidas: m,
        }
    }

    fn medidas(grupos: &[(&str, u32)]) -> Medidas {
        let mut m = Medidas::default();
        for (g, n) in grupos {
            m.sumar(&Medidas::de(&conteo(g, *n)));
        }
        m
    }

    /// Producto 1: 6 entregados y 2 devueltos con Envía en Medellín, 1 en camino con Servientrega en Bello.
    /// Producto 2: 1 perdido con Envía en Medellín.
    fn hojas() -> Vec<Hoja> {
        vec![
            hoja(
                1,
                "ENVIA",
                "MEDELLIN",
                medidas(&[("entregado", 6), ("devolucion", 2)]),
            ),
            hoja(1, "SERVIENTREGA", "BELLO", medidas(&[("en_camino", 1)])),
            hoja(2, "ENVIA", "MEDELLIN", medidas(&[("indemnizado_perdido", 1)])),
        ]
    }

    #[test]
    fn las_medidas_se_suman_y_las_cifras_salen_al_final() {
        let mut m = Medidas::de(&ConteoDeGrupo {
            grupo: "entregado".into(),
            pedidos: 3,
            flete: 30_000,
            ganancia: 90_000,
            con_ganancia: 3,
            entregar: Tiempo {
                segundos: 3 * 86_400,
                medidos: 3,
            },
            ..ConteoDeGrupo::default()
        });
        m.sumar(&Medidas::de(&ConteoDeGrupo {
            grupo: "devolucion".into(),
            pedidos: 1,
            flete: 12_000,
            entregar: Tiempo::default(),
            ..ConteoDeGrupo::default()
        }));
        assert_eq!(
            (m.pedidos, m.entregados, m.devueltos, m.terminados()),
            (4, 3, 1, 4)
        );
        assert_eq!(m.efectividad(), Some(75.0));
        assert_eq!(m.devolucion(), Some(25.0));
        assert_eq!(m.flete_promedio(), Some(10_500));
        assert_eq!(
            m.ganancia_neta(),
            90_000 - 12_000,
            "la ganancia de los entregados menos lo cobrado"
        );
        assert_eq!(m.entregar.dias(), Some(1.0), "ponderado por los medidos");
        assert_eq!(Medidas::default().efectividad(), None);
    }

    #[test]
    fn cada_nivel_suma_lo_mismo_que_sus_hijos_en_todas_las_vistas() {
        let h = hojas();
        for vista in [
            Dimension::Producto,
            Dimension::Transportadora,
            Dimension::Departamento,
            Dimension::Ciudad,
        ] {
            let arriba = nivel(&h, None, vista, &Pedido::default()).unwrap();
            assert_eq!(arriba.total.pedidos, 10, "{vista:?}");
            for f in &arriba.filas {
                let ruta = vec![f.valor.clave.clone()];
                let abajo = nivel(
                    &h,
                    None,
                    vista,
                    &Pedido {
                        ruta: &ruta,
                        ..Pedido::default()
                    },
                )
                .unwrap();
                assert_eq!(abajo.total, f.medidas, "{vista:?} {}", f.valor.nombre);
            }
        }
    }

    #[test]
    fn la_vista_de_producto_va_de_producto_a_ciudad_de_mas_a_menos() {
        let h = hojas();
        let productos = nivel(&h, None, Dimension::Producto, &Pedido::default()).unwrap();
        assert_eq!(productos.dimension, Dimension::Producto);
        assert_eq!(productos.debajo, 3);
        assert_eq!(
            productos
                .filas
                .iter()
                .map(|f| (f.valor.nombre.as_str(), f.medidas.pedidos))
                .collect::<Vec<_>>(),
            [("Producto 1", 9), ("Producto 2", 1)]
        );
        let ruta = vec!["1".to_owned(), "ENVIA".to_owned(), "ANTIOQUIA".to_owned()];
        let ciudades = nivel(
            &h,
            None,
            Dimension::Producto,
            &Pedido {
                ruta: &ruta,
                ..Pedido::default()
            },
        )
        .unwrap();
        assert_eq!((ciudades.dimension, ciudades.debajo), (Dimension::Ciudad, 0));
        assert_eq!(ciudades.filas[0].valor.detalle.as_deref(), Some("ANTIOQUIA"));
        let mas = vec![
            "1".to_owned(),
            "ENVIA".to_owned(),
            "ANTIOQUIA".to_owned(),
            "x".to_owned(),
        ];
        assert_eq!(
            nivel(
                &h,
                None,
                Dimension::Producto,
                &Pedido {
                    ruta: &mas,
                    ..Pedido::default()
                }
            ),
            Err(RutaInvalida)
        );
    }

    #[test]
    fn los_filtros_y_el_rango_dejan_solo_lo_elegido() {
        let h = hojas();
        let solo_envia = Pedido {
            filtros: Filtros {
                transportadoras: vec!["ENVIA".into()],
                ..Filtros::default()
            },
            ..Pedido::default()
        };
        let n = nivel(&h, None, Dimension::Producto, &solo_envia).unwrap();
        assert_eq!(n.total.pedidos, 9);
        assert_eq!(n.filas[0].medidas.pedidos, 8);
        // Efectividad de 0 % a 50 %: el producto 2 (0 %) sí; el 1 (75 %) no. El total es el de las filas que quedan.
        let rango = Pedido {
            rango: Some(Rango {
                cifra: Cifra::Efectividad,
                minimo: Some(0.0),
                maximo: Some(50.0),
            }),
            ..Pedido::default()
        };
        let n = nivel(&h, None, Dimension::Producto, &rango).unwrap();
        assert_eq!(n.filas.len(), 1);
        assert_eq!((n.filas[0].valor.clave.as_str(), n.total.pedidos), ("2", 1));
    }

    #[test]
    fn la_comparacion_trae_lo_de_entonces_y_cero_si_no_estaba() {
        let h = hojas();
        let antes = vec![hoja(1, "ENVIA", "MEDELLIN", medidas(&[("entregado", 4)]))];
        let n = nivel(&h, Some(&antes), Dimension::Producto, &Pedido::default()).unwrap();
        assert_eq!(n.filas[0].antes.unwrap().entregados, 4);
        assert_eq!(
            n.filas[1].antes,
            Some(Medidas::default()),
            "el producto 2 no tenía pedidos"
        );
        assert_eq!(n.total_antes.unwrap().pedidos, 4);
        let sin = nivel(&h, None, Dimension::Producto, &Pedido::default()).unwrap();
        assert!(sin.filas[0].antes.is_none() && sin.total_antes.is_none());
    }

    #[test]
    fn el_arbol_trae_cada_fila_seguida_de_las_suyas() {
        let a = arbol(&hojas(), None, Dimension::Transportadora, &Pedido::default());
        let resumen: Vec<(usize, &str)> = a
            .iter()
            .map(|f| (f.nivel, f.fila.valor.nombre.as_str()))
            .collect();
        assert_eq!(
            resumen,
            [
                (0, "ENVIA"),
                (1, "ANTIOQUIA"),
                (2, "MEDELLIN"),
                (3, "Producto 1"),
                (3, "Producto 2"),
                (0, "SERVIENTREGA"),
                (1, "ANTIOQUIA"),
                (2, "BELLO"),
                (3, "Producto 1"),
            ]
        );
    }

    #[test]
    fn las_opciones_salen_por_nombre_y_una_ciudad_con_su_departamento() {
        let o = opciones(&hojas());
        assert_eq!(o.productos.len(), 2);
        assert_eq!(
            o.transportadoras
                .iter()
                .map(|v| v.nombre.as_str())
                .collect::<Vec<_>>(),
            ["ENVIA", "SERVIENTREGA"]
        );
        assert_eq!(o.ciudades[0].nombre, "BELLO");
        assert_eq!(o.ciudades[0].detalle.as_deref(), Some("ANTIOQUIA"));
        assert_eq!(monedas(&hojas()), ["COP"]);
        assert_eq!(clave_de_producto(None, "Crema"), "nombre:Crema");
    }

    #[test]
    fn la_comparacion_es_el_mismo_rango_de_dias_en_el_mes_elegido() {
        let periodo = |d: Date, h: Date| Periodo { desde: d, hasta: h };
        assert_eq!(
            periodo_comparado(periodo(date(2026, 12, 1), date(2026, 12, 22)), 2026, 11),
            Ok(periodo(date(2026, 11, 1), date(2026, 11, 22)))
        );
        assert_eq!(
            periodo_comparado(periodo(date(2026, 3, 1), date(2026, 3, 31)), 2026, 2),
            Ok(periodo(date(2026, 2, 1), date(2026, 2, 28))),
            "febrero no tiene 31"
        );
        assert_eq!(
            periodo_comparado(periodo(date(2026, 12, 15), date(2027, 1, 10)), 2026, 10),
            Ok(periodo(date(2026, 10, 15), date(2026, 11, 10)))
        );
        assert_eq!(
            periodo_comparado(periodo(date(2026, 12, 1), date(2026, 12, 22)), 2026, 12),
            Err(MesInvalido),
            "tiene que ser un mes anterior"
        );
    }
}
